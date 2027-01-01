//! The start screen in front of the player: a resource with the state, the thread that asks the hub and the clipboard, and the
//! system that draws the page over the window, or in VR on a panel, and hands on what the pointer presses.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

use bevy_ecs::prelude::*;
use bevy_tasks::Task;
use civbb_protocol::{AccountId, AvatarId};
use civbb_ui::form::Form;
use civbb_ui::radial::Pointer;
use civbb_ui::text::Text;

use super::work::{Ready, Worker};
use super::{Order, Start, files};
use crate::hands::Headset;
use crate::menu::{ExpressionMenu, HOVER_PULSE, Overlay, PANEL, PRESS_PULSE, Panel};
use crate::net::{Link, Network, fetch, names, names::Names, ticket};
use crate::package::{self, Handle};
use crate::safety::{self, People};
use crate::settings::Kept;
use crate::view::Config;
use crate::vr::{CURLED, Haptics, Vr};

/// Where the player goes next.
pub(crate) enum Way {
    /// Into this instance.
    In(Box<Ready>),
    /// Out of the one there is.
    Out,
}

/// Makes a world of the settings.
type Place = dyn Fn(Option<&mut Kept>) -> Config + Send + Sync;

/// An avatar wished and not worn yet.
#[derive(Clone, Copy)]
pub(crate) struct Wear {
    /// Which one; `None`: the plain one.
    pub what: Option<AvatarId>,
    /// Since when.
    pub since: Instant,
    /// It is here, and where its postures have the eyes is being measured.
    pub measured: bool,
}

impl Wear {
    pub(crate) fn new(what: Option<AvatarId>) -> Wear {
        Wear {
            what,
            since: Instant::now(),
            measured: false,
        }
    }
}

/// The plain avatar of the instance there is.
enum Plain {
    Loading(Task<Result<Handle, String>>),
    There(Handle),
}

/// The start screen. It outlives the worlds that the player goes into.
#[derive(Resource)]
pub struct Screen {
    /// What it shows, and what the player did.
    pub start: Start,
    worker: Worker,
    folder: PathBuf,
    /// Makes what the player goes into, but for the connection and others' avatars.
    place: Box<Place>,
    /// What the player set, on its way from one world to the next.
    pub(crate) kept: Option<Kept>,
    form: Form,
    text: Option<Text>,
    fonts: Option<JoinHandle<Text>>,
    /// The mouse button went down since the last frame.
    pub(crate) press: bool,
    /// The control key is down, and not as a part of AltGr.
    pub(crate) control: bool,
    /// Kept open: on Linux what was copied is gone with it. In a lock only as it cannot be shared, which a resource has to be.
    clipboard: Mutex<Option<arboard::Clipboard>>,
    pub(crate) way: Option<Way>,
    pub(crate) wear: Option<Wear>,
    plain: Option<Plain>,
    panel: Option<Panel>,
    /// The pointing hand's trigger was down at the last frame.
    trigger: bool,
    last: Instant,
}

impl Screen {
    /// The start screen of who keeps the device's key, the hub's address and the settings in `folder` ([`crate::data::folder`]).
    /// `place` says what the player goes into, as whom, and with which of the settings.
    pub fn new(
        folder: &Path,
        place: impl Fn(Option<&mut Kept>) -> Config + Send + Sync + 'static,
    ) -> std::io::Result<Screen> {
        let kept = Kept::open(folder.into());
        let mut start = Start::new(files::hub(folder).as_deref());
        start.wears(kept.chosen());
        Ok(Screen {
            start,
            worker: Worker::new(folder.into())?,
            folder: folder.into(),
            place: Box::new(place),
            kept: Some(kept),
            form: Form::default(),
            text: None,
            // Over a second (ADR 0116).
            fonts: Some(std::thread::spawn(Text::new)),
            press: false,
            control: false,
            clipboard: Mutex::new(None),
            way: None,
            wear: None,
            plain: None,
            panel: None,
            trigger: true,
            last: Instant::now(),
        })
    }

    /// The world behind the start screen: none.
    pub(crate) fn nowhere(&mut self) -> Config {
        Config {
            packages: Vec::new(),
            world: None,
            mirror: None,
            connect: None,
            sounds: None,
            find: None,
            people: None,
            items: None,
            ..(self.place)(self.kept.as_mut())
        }
    }

    /// The world of an instance, and the connection to it.
    pub(crate) fn instance(&mut self, ready: Ready) -> (Config, std::io::Result<Link>) {
        let Ready { instance, connect, hub } = ready;
        let link = Link::renewing(connect, ticket::renewal(Arc::clone(&hub), instance.id));
        let people = People {
            me: self.start.account.as_ref().map(|a| a.name.clone()),
            names: names::from_hub(Arc::clone(&hub), instance.id),
            friends: safety::from_hub(Arc::clone(&hub)),
            block: safety::blocker(Arc::clone(&hub)),
        };
        let find = fetch::loader(files::avatars(&self.folder), fetch::LIMIT, Vec::new(), hub);
        let mut config = Config {
            find: Some(find),
            people: Some(people),
            ..(self.place)(self.kept.as_mut())
        };
        // Worn only if nothing else was chosen, so the viewer puts it on.
        if let Some(Plain::There(old)) = self.plain.take() {
            package::free(old);
        }
        self.plain = config.packages.pop().map(Plain::Loading);
        config.packages.clear();
        self.wear = Some(Wear::new(self.start.chosen()));
        (config, link)
    }

    /// The plain avatar of the instance, once it is loaded.
    pub(crate) fn plain(&mut self) -> Option<Result<Handle, String>> {
        if matches!(&self.plain, Some(Plain::Loading(task)) if !task.is_finished()) {
            return None;
        }
        let done = match self.plain.take()? {
            Plain::Loading(task) => bevy_tasks::block_on(task),
            Plain::There(handle) => Ok(handle),
        };
        if let Ok(handle) = &done {
            self.plain = Some(Plain::There(Handle::clone(handle)));
        }
        Some(done)
    }

    /// Does everything the start screen wants done that needs no frame.
    fn work(&mut self, mut kept: Option<&mut Kept>) {
        while let Some(answer) = self.worker.answer() {
            self.start.answer(answer);
        }
        while let Some(order) = self.start.order() {
            match order {
                Order::Ask(job) => self.worker.ask(job),
                Order::Enter(ready) => self.way = Some(Way::In(ready)),
                Order::Leave => self.way = Some(Way::Out),
                Order::Copy(text) => _ = self.clip(|c| c.set_text(text)),
                Order::Paste(field) => {
                    if let Some(text) = self.clip(arboard::Clipboard::get_text) {
                        self.start.paste(field, &text);
                    }
                }
                Order::Wear(what) => {
                    self.wear = Some(Wear::new(what));
                    if let Some(kept) = kept.as_deref_mut() {
                        kept.choose(what);
                    }
                }
            }
        }
    }

    /// Writes what is in the clipboard at the caret.
    pub(crate) fn paste(&mut self) {
        if let Some(text) = self.clip(arboard::Clipboard::get_text) {
            self.start.write(text.trim());
        }
    }

    /// Does `with` the clipboard; `None` if it is of no use now, as when there is no text in it.
    fn clip<T>(&mut self, with: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>) -> Option<T> {
        let clipboard = self.clipboard.get_mut().unwrap_or_else(PoisonError::into_inner);
        if clipboard.is_none() {
            *clipboard = arboard::Clipboard::new().ok();
        }
        let done = clipboard.as_mut().and_then(|c| with(c).ok());
        if done.is_none() {
            self.start
                .say("The clipboard has no text, or another program has it. Try again.");
        }
        done
    }

    /// The pointer on the panel, which opens before the head and again there with the menu button (or goes, in an instance).
    fn headset(&mut self, poses: &civbb_xr::Poses, one: Option<usize>) -> (Pointer, usize) {
        let hand = one.unwrap_or(usize::from(poses.aims[1].is_some()));
        let down = poses.fingers[hand].is_some_and(|f| f.trigger >= CURLED);
        let was = std::mem::replace(&mut self.trigger, down);
        if self.start.shows() && poses.menu {
            self.panel = None;
            self.start.open(false);
        }
        if self.start.shows() && self.panel.is_none() {
            self.panel = poses.head.as_ref().map(Panel::facing);
        }
        let hit = (self.panel.zip(poses.aims[hand])).and_then(|(panel, aim)| panel.hit(&aim));
        let pointer = Pointer {
            pos: hit.unwrap_or([-1.0; 2]),
            press: down && !was && hit.is_some(),
            ..Pointer::default()
        };
        (pointer, hand)
    }
}

/// The system of [`civbb_core::schedule::Step::PosesIn`] after the menu's, which keeps still while the start screen shows.
pub(crate) fn screen_system(
    mut screen: ResMut<Screen>,
    (mut menu, mut overlay): (ResMut<ExpressionMenu>, ResMut<Overlay>),
    (net, names): (Option<Res<Network>>, Option<Res<Names>>),
    (headset, vr): (Headset, Option<Res<Vr>>),
    haptics: Option<ResMut<Haptics>>,
    mut kept: Option<ResMut<Kept>>,
) {
    let s = &mut *screen;
    let headset = headset.felt();
    let now = Instant::now();
    s.start
        .wait(now.duration_since(std::mem::replace(&mut s.last, now)).as_secs_f32());
    if let Some(net) = &net {
        s.start.connected(&net.status);
    }
    let players = net.iter().flat_map(|n| &n.players);
    s.start.there(players.map(|(number, r)| {
        let name = names.as_ref().and_then(|n| n.of(r.who));
        (*number, AccountId(r.who.0), name)
    }));
    s.work(kept.as_deref_mut());
    if menu.instance == Some(true) {
        s.start.open(true);
    }
    menu.instance = Some(false);
    let mouse = Pointer {
        pos: menu.pointer.pos,
        press: std::mem::take(&mut s.press),
        ..Pointer::default()
    };
    let (pointer, hand) = match &headset {
        Some(h) => s.headset(&h.0, vr.and_then(|v| v.one_handed)),
        None => (mouse, 0),
    };
    menu.covered = s.start.shows();
    if s.fonts.as_ref().is_some_and(JoinHandle::is_finished) {
        s.text = s.fonts.take().and_then(|f| f.join().ok());
    }
    if !menu.covered {
        s.panel = None;
        return;
    }
    // Not before the head is tracked.
    if headset.is_some() && s.panel.is_none() {
        return;
    }
    let size = if headset.is_some() { [PANEL; 2] } else { menu.screen };
    let Some(text) = s.text.as_mut().filter(|_| size[0] > 0.0 && size[1] > 0.0) else {
        return;
    };
    overlay.list.clear();
    text.begin();
    let felt = s.form.hover();
    let pressed = (s.form).show(&s.start.items(), &pointer, &mut overlay.list, text, size);
    if let Some(mut haptics) = haptics {
        if pressed.is_some() {
            haptics.pulse(hand, PRESS_PULSE);
        } else if s.form.hover().is_some() && s.form.hover() != felt {
            haptics.pulse(hand, HOVER_PULSE);
        }
    }
    (overlay.atlas, overlay.panel) = (Some(Arc::clone(text.atlas())), s.panel);
    overlay.ray = (s.panel.zip(headset.as_ref()))
        .and_then(|(panel, h)| Some(panel.ray(h.0.aims[hand].as_ref()?, h.0.head.as_ref()?)));
    if let Some(act) = pressed {
        s.start.act(act);
        // At once, so that nothing is pressed twice.
        s.work(kept.as_deref_mut());
    }
}

#[cfg(test)]
mod tests {
    use civbb_hub_client::{Account, DeviceCode, Hub, Instance, Role, device_key};
    use civbb_protocol::{InstanceId, PlayerId, hex};
    use civbb_render::{Error, Renderer};

    use super::super::work::{Answer, Ruled};
    use super::super::{Act, Field};
    use super::*;
    use crate::extract::Snapshot;
    use crate::frame::Runtime;
    use crate::gpu::{Gpu, Scratch, draw};
    use crate::net::{Connect, Status};
    use crate::package::Package;
    use crate::voice::Talk;
    use crate::vr::HeadsetPoses;

    fn place(_: Option<&mut Kept>) -> Config {
        Config {
            packages: Vec::new(),
            copies: 1,
            frames: None,
            warmup: 0,
            world: None,
            mirror: None,
            trackers: None,
            walk: None,
            turning: Default::default(),
            steer: Default::default(),
            vignette: 0.0,
            seated: false,
            one_handed: None,
            msaa: 1,
            keys: false,
            connect: None,
            talk: Talk::Off,
            sounds: None,
            find: None,
            people: None,
            items: None,
            kept: None,
        }
    }

    /// A runtime with the start screen in front, its fonts loaded, and the folder it keeps its files in.
    fn runtime(name: &str) -> (Runtime, PathBuf) {
        let folder = std::env::temp_dir().join(format!("civbb-screen-{name}-{}", std::process::id()));
        let mut runtime = Runtime::default();
        runtime.add_player();
        runtime.add_menu();
        runtime.extract_to_snapshot();
        let mut screen = Screen::new(&folder, place).unwrap();
        screen.text = screen.fonts.take().and_then(|f| f.join().ok());
        runtime.add_start(screen);
        (runtime, folder)
    }

    fn instance(id: u64, owner: u8, name: &str, kind: &str) -> Instance {
        let json = serde_json::json!({
            "id": hex::encode(&id.to_be_bytes()),
            "owner": { "id": hex::encode(&[owner; 16]), "name": name },
            "node": "Living room",
            "type": kind,
            "locked": id == 3,
        });
        serde_json::from_value(json).unwrap()
    }

    fn start(runtime: &mut Runtime) -> &mut Start {
        &mut runtime.world.resource_mut::<Screen>().into_inner().start
    }

    /// In VR the page is on a panel before the head, the trigger presses what the ray meets, once for each pull, and the menu button
    /// closes the page in an instance.
    #[test]
    fn in_the_headset_the_ray_presses_on_the_panel() {
        presses_on_the_panel("vr", false);
    }

    #[test]
    fn in_the_headset_a_bare_hands_pinch_presses_on_the_panel() {
        presses_on_the_panel("vr-bare", true);
    }

    /// Presses with the right controller's trigger or, `bare`, with the right hand's pinch.
    fn presses_on_the_panel(name: &str, bare: bool) {
        use civbb_xr::xr::{Posef, Quaternionf, Vector3f};
        let (mut runtime, _) = runtime(name);
        runtime.add_headset(Vr::default());
        let at = |x: f32, y: f32, z: f32| Posef {
            orientation: Quaternionf::IDENTITY,
            position: Vector3f { x, y, z },
        };
        let mut poses = civbb_xr::Poses::default();
        runtime.world.insert_resource(HeadsetPoses(poses));
        runtime.step(0.01);
        assert!(
            runtime.world.resource::<Overlay>().list.vertices.is_empty(),
            "no head yet"
        );
        poses.head = Some(at(0.0, 1.6, 0.0));
        let panel = Panel::facing(&at(0.0, 1.6, 0.0));
        // The button of the first page is somewhere below the panel's middle.
        let mut asked = false;
        for row in 512..1024 {
            let [x, y, _] = panel.point([512.0, row as f32]);
            poses.aims[1] = Some(at(x, y, 0.0));
            for trigger in [0.0, 1.0] {
                if bare {
                    // Open fingers, the tips of thumb and index finger apart or together.
                    let mut joints = [at(0.0, 1.0, 0.0); 26];
                    joints[10].position.x = if trigger > 0.0 { 0.01 } else { 0.1 };
                    poses.hands[1] = Some(joints);
                } else {
                    poses.fingers[1] = Some(civbb_xr::Fingers {
                        trigger,
                        ..Default::default()
                    });
                }
                runtime.world.insert_resource(HeadsetPoses(poses));
                runtime.step(0.01);
            }
            let overlay = runtime.world.resource::<Overlay>();
            assert!(overlay.panel == Some(panel) && overlay.ray.is_some_and(|r| r.hit));
            asked = start(&mut runtime).busy();
            if asked {
                break;
            }
        }
        assert!(asked, "nothing was pressed");
    }

    /// Draws the pages as they are in a window and on the panel, for people to look at:
    /// `CIVBB_PICTURES=<dir> cargo test -p civbb-client --lib start::screen -- --ignored`. Skips without a device.
    #[test]
    #[ignore = "makes pictures"]
    fn pictures_of_the_pages() {
        let folder = std::env::var("CIVBB_PICTURES").expect("where to");
        let (hub, link) = (
            "https://hub.example.org",
            "https://hub.example.org/join#ABCD-EFGH-JKMN-PQRS",
        );
        let anna = Account {
            id: AccountId([1; 16]),
            name: "Anna".into(),
        };
        for (name, size) in [("window", [1280, 720]), ("panel", [1024, 1024])] {
            let mut renderer = match Renderer::headless(cfg!(debug_assertions), size[0], size[1]) {
                Ok(r) => r,
                Err(e @ (Error::Load(_) | Error::NoDevice)) => return eprintln!("skipped: {e}"),
                Err(e) => panic!("{e}"),
            };
            let mut gpu = Gpu::new(&renderer, 4, 1);
            let (mut runtime, kept) = runtime(name);
            runtime.spawn_package(
                &Package::new(civbb_corpus::world(), Vec::new()),
                0,
                false,
                civbb_core::math::Pose::IDENTITY,
            );
            runtime.world.resource_mut::<ExpressionMenu>().screen = size.map(|s| s as f32);
            *runtime.world.resource_mut::<crate::extract::Camera>() = crate::extract::Camera {
                eye: [0.0, 1.6, 4.0],
                target: [0.0, 1.0, 0.0],
                fov_y: 0.9,
                clear: crate::view::BACKGROUND,
                stage: None,
            };
            let mut picture = |page: &str, act: &dyn Fn(&mut Start)| {
                act(start(&mut runtime));
                // What it asks is answered here.
                while start(&mut runtime).order().is_some() {}
                runtime.step(0.01);
                let snapshot = runtime.world.resource::<Snapshot>();
                draw(&mut renderer, &mut gpu, snapshot, &mut Scratch::default()).unwrap();
                let mut texels = renderer.read_last().unwrap();
                texels.as_chunks_mut::<4>().0.iter_mut().for_each(|t| t.swap(0, 2));
                let path = Path::new(&folder).join(format!("start-{name}-{page}.png"));
                image::save_buffer(path, &texels, size[0], size[1], image::ColorType::Rgba8).unwrap();
            };
            picture("1-hub", &|s| s.paste(Field::Address, link));
            picture("2-new", &|s| {
                s.answer(Answer::SignedIn(hub.into(), None));
                s.write("Anna");
            });
            picture("3-refused", &|s| {
                s.paste(Field::Invite, "ABCD-EFGH-JKMN-PQRS");
                s.act(Act::Register);
                s.answer(Answer::Failed {
                    why: "the invite code is wrong, used, or too old".into(),
                    no_account: false,
                });
            });
            picture("4-waiting", &|s| {
                s.answer(Answer::Code(DeviceCode {
                    code: "WXYZ-2345".into(),
                    expires_in: 900,
                }))
            });
            picture("5-asking", &|s| {
                s.answer(Answer::SignedIn(hub.into(), Some(anna.clone())))
            });
            picture("6-home", &|s| {
                let kinds = ["invite_only", "friends_only", "public", "friends_plus"];
                let owners = [(1, "Anna"), (2, "Ben"), (3, "Clara_with_a_long_nm"), (4, "Dan")];
                let all = (0..7).map(|i| (i, owners[i as usize % 4], kinds[i as usize % 4]));
                let all = all.map(|(i, (o, name), kind)| instance(i, o, name, kind));
                s.answer(Answer::Instances(all.collect()));
            });
            picture("7-add", &|s| s.act(Act::AddDevice));
            let key = files::key(&kept).and_then(|path| device_key(&path)).unwrap();
            let hub = Arc::new(Hub::new(hub, key).unwrap());
            picture("8-going-in", &|s| {
                s.act(Act::Back);
                s.act(Act::Open);
                s.answer(Answer::Ready(Box::new(Ready {
                    instance: instance(1, 1, "Anna", "friends_only"),
                    connect: Connect {
                        addr: ([127, 0, 0, 1], 1).into(),
                        certificate: Vec::new(),
                        place: InstanceId(1).into(),
                    },
                    hub: hub.clone(),
                })))
            });
            picture("9-inside", &|s| {
                s.connected(&Status::Joined(PlayerId(1)));
                s.open(true);
                s.answer(Answer::Link(InstanceId(1), link.parse().unwrap()));
                s.act(Act::Copy);
            });
            // A full list, with every state and the longest name a hub lets in.
            let friends = || {
                let names = ["Clara_with_a_long_nm", "Ben", "Dan", "Eve", "Fay", "Gus", "Hal"];
                let states = ["friends", "asking", "friends", "friends", "asked", "friends", "friends"];
                let presences = ["online", "unknown", "online", "offline", "unknown", "online", "unknown"];
                let all = (0..7).map(|i| {
                    let instance = (i != 5).then(|| instance(i as u64 + 2, 2, names[i], "friends_only"));
                    let instance = instance.map(|x| {
                        serde_json::json!({
                            "id": hex::encode(&x.id.0.to_be_bytes()),
                            "owner": { "id": hex::encode(&x.owner.id.0), "name": x.owner.name },
                            "node": x.node,
                            "type": "friends_only",
                            "locked": x.locked,
                        })
                    });
                    let json = serde_json::json!({
                        "account": { "id": hex::encode(&[i as u8 + 2; 16]), "name": names[i] },
                        "state": states[i],
                        "presence": presences[i],
                        "instance": instance,
                    });
                    serde_json::from_value(json).unwrap()
                });
                Answer::Friends {
                    all: all.collect(),
                    hidden: Some(false),
                }
            };
            picture("10-friends-inside", &|s| {
                s.act(Act::Friends);
                s.answer(friends());
            });
            picture("11-friend-inside", &|s| {
                s.act(Act::Friend(AccountId([2; 16])));
            });
            // As the owner of it.
            let ruled = || {
                let mut own = instance(1, 1, "Anna", "friends_only");
                own.role = Role::Owner;
                Answer::Ruled(Box::new(Ruled {
                    inside: Vec::new(),
                    instance: own,
                    moderators: Vec::new(),
                    banned: Vec::new(),
                    // Who is here comes from the network, which there is none of.
                    muted: vec![Account {
                        id: AccountId([2; 16]),
                        name: "Ben".into(),
                    }],
                    friends: None,
                }))
            };
            picture("11a-people", &|s| {
                s.act(Act::Back);
                s.act(Act::Back);
                s.act(Act::People);
                s.answer(ruled());
            });
            picture("11b-person", &|s| s.act(Act::Person(AccountId([2; 16]))));
            picture("12-friends-outside", &|s| {
                s.act(Act::Leave);
                s.answer(Answer::Nothing);
                s.act(Act::Friends);
                s.answer(friends());
                s.paste(Field::Friend, "Clara_with_a_long_nm");
            });
            picture("13-friend-outside", &|s| {
                s.act(Act::Friend(AccountId([2; 16])));
            });
            picture("14-friend-asking", &|s| {
                s.act(Act::Back);
                s.act(Act::Friend(AccountId([3; 16])));
            });
            let avatars = || {
                let names = [
                    "Fox",
                    "Owl",
                    "An avatar with a rather long name of 40",
                    "",
                    "Cat",
                    "Dog",
                ];
                let all = (0..6).map(|i| {
                    let json = serde_json::json!({
                        "id": hex::encode(&[i as u8 + 1; 32]),
                        "name": names[i],
                        "platform": "desktop",
                        "bytes": 4_000_000 * (i as u64 + 1),
                        "cost": null,
                        "created": 0,
                    });
                    serde_json::from_value(json).unwrap()
                });
                Answer::Avatars(all.collect())
            };
            picture("15-avatars-outside", &|s| {
                s.act(Act::Back);
                s.act(Act::Back);
                s.act(Act::Avatars);
                s.answer(avatars());
                s.act(Act::Wear(Some(civbb_protocol::AvatarId([1; 32]))));
            });
            picture("15a-avatars-uploading", &|s| {
                s.upload("a/An avatar with a rather long name.civpkg".into())
            });
            picture("15c-avatars-refused", &|s| {
                s.answer(Answer::Uploaded(Box::new(Err(
                    "An avatar with a rather long name.civpkg was not uploaded: the account has as many packages as it may: remove one first".into(),
                ))));
            });
            picture("15a-avatars-uploading", &|s| {
                s.upload("a/An avatar with a rather long name.civpkg".into())
            });
            picture("15b-avatars-removing", &|s| {
                s.answer(Answer::Uploaded(Box::new(Err(
                    "Fox.civpkg was not uploaded: the account has as many packages as it may: remove one first".into(),
                ))));
                s.act(Act::RemoveAvatars(true));
                s.act(Act::MarkAvatar(civbb_protocol::AvatarId([3; 32])));
            });
            let hub = Arc::new(
                Hub::new(
                    "https://hub.example.org",
                    device_key(&files::key(&kept).unwrap()).unwrap(),
                )
                .unwrap(),
            );
            picture("16-avatars-inside", &|s| {
                s.act(Act::Back);
                s.act(Act::Open);
                s.answer(Answer::Ready(Box::new(Ready {
                    instance: instance(1, 1, "Anna", "friends_only"),
                    connect: Connect {
                        addr: ([127, 0, 0, 1], 1).into(),
                        certificate: Vec::new(),
                        place: InstanceId(1).into(),
                    },
                    hub: hub.clone(),
                })));
                s.connected(&Status::Joined(PlayerId(1)));
                s.open(true);
                s.act(Act::Avatars);
                s.answer(avatars());
                s.undressed(civbb_protocol::AvatarId([1; 32]), "the hub does not have it");
            });
            std::fs::remove_dir_all(&kept).unwrap();
        }
    }
}
