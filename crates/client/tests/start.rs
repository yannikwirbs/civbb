//! The start screen with a real hub and node (#307, ADR 0229): from an invite code and a link into the instance by what a player
//! reads, types and presses, without a window; back in after what ends a connection, or told why not; and the viewer that goes into
//! an instance and out again. The last skips without a graphics device.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use civbb_client::comfort::Comfort;
use civbb_client::frame::Runtime;
use civbb_client::island::Island;
use civbb_client::net::names::{self as naming, Names};
use civbb_client::net::{Link, Network, Status, ticket};
use civbb_client::package::{self, Package};
use civbb_client::player as client;
use civbb_client::settings::{Flags, Kept, Settings};
use civbb_client::start::screen::Screen;
use civbb_client::start::work::Worker;
use civbb_client::start::{Act, Field, Order, Page, Start, files};
use civbb_client::view::{self, Config};
use civbb_client::voice::Talk;
use civbb_format::state::{Entry, EntryKind};
use civbb_hub_client::{Hub, device_key};
use civbb_ui::form::Item;

use crate::hub::server::Server;
use crate::hub::{Home, start_with};

mod avatars;
mod blocks;
mod names;
mod rule;

const WAIT: Duration = Duration::from_secs(40);

/// A hub that goes by the address it has, so that clients take it for what it is, and its node.
fn hub(test: &str) -> (Server, Vec<Home>) {
    start_with(test, &[4], |c| c.host.clear())
}

/// A folder of its own for each device, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("civbb-start-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Somebody at the start screen, with a connection but no world.
struct Player {
    start: Start,
    worker: Worker,
    network: Option<Network>,
    names: Option<Names>,
    copied: String,
}

/// What `start` shows to read.
fn read(start: &Start) -> String {
    let text = |item: Item<Act>| match item {
        Item::Title(t) | Item::Text(t) | Item::Problem(t) => t,
        Item::Line { label, .. } => label.into(),
        Item::Buttons(buttons) => buttons.into_iter().map(|(t, _)| t).collect::<Vec<_>>().join(" | "),
        Item::Entry { title, detail, .. } => format!("{title}: {detail}"),
    };
    start.items().into_iter().map(text).collect::<Vec<_>>().join("\n")
}

/// What pressing the button or entry called `label` means.
fn find(start: &Start, label: &str) -> Act {
    let found = start.items().into_iter().find_map(|item| match item {
        Item::Buttons(buttons) => buttons.into_iter().find(|(t, _)| t == label)?.1,
        Item::Entry { title, press, .. } if title == label => press,
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no {label:?} to press on:\n{}", read(start)))
}

impl Player {
    fn new(folder: &Path) -> Player {
        Player {
            start: Start::new(files::hub(folder).as_deref()),
            worker: Worker::new(folder.into()).expect("a thread"),
            network: None,
            names: None,
            copied: String::new(),
        }
    }

    /// Types `text` into `field`.
    fn write(&mut self, field: Field, text: &str) {
        self.start.act(Act::Focus(field));
        self.start.write(text);
    }

    /// Presses the button or entry `label` and waits for what the hub has to say.
    fn press(&mut self, label: &str) {
        let act = find(&self.start, label);
        self.start.act(act);
        self.settle();
    }

    fn settle(&mut self) {
        self.wait("an answer", |p| !p.start.busy());
    }

    /// Does what the viewer does between frames.
    fn step(&mut self) {
        // In the order of the viewer: a new instance is never told of the old one's connection.
        if let Some(network) = &mut self.network {
            network.receive();
            self.start.connected(&network.status);
            if let Some(names) = &mut self.names {
                names.look(network.players.values().map(|r| r.who));
            }
        }
        if let Some(network) = &self.network {
            let names = self.names.as_ref();
            self.start.there(network.players.iter().map(|(number, r)| {
                let name = names.and_then(|n| n.of(r.who));
                (*number, civbb_protocol::AccountId(r.who.0), name)
            }));
        }
        while let Some(answer) = self.worker.answer() {
            self.start.answer(answer);
        }
        while let Some(order) = self.start.order() {
            match order {
                Order::Ask(job) => self.worker.ask(job),
                Order::Enter(ready) => {
                    let renew = ticket::renewal(ready.hub.clone(), ready.instance.id);
                    let ask = naming::from_hub(ready.hub.clone(), ready.instance.id);
                    self.names = Some(Names::new(ask));
                    let link = Link::renewing(ready.connect, renew).expect("a network thread");
                    self.network = Some(Network::new(link));
                }
                Order::Leave => (self.network, self.names) = (None, None),
                Order::Copy(text) => self.copied = text,
                Order::Paste(_) => panic!("nobody pressed it"),
                // Nothing is worn here.
                Order::Wear(_) => {}
            }
        }
    }

    fn wait(&mut self, what: &str, until: impl Fn(&Player) -> bool) {
        let start = Instant::now();
        self.step();
        while !until(self) {
            assert!(start.elapsed() < WAIT, "not {what} in time:\n{}", read(&self.start));
            std::thread::sleep(Duration::from_millis(1));
            self.step();
        }
    }

    fn joined(&self) -> bool {
        (self.network.as_ref()).is_some_and(|n| matches!(n.status, Status::Joined(_)))
    }

    /// Standing in the instance, with so many others, and nothing in front.
    fn wait_inside(&mut self, others: usize) {
        self.wait("inside", |p| {
            p.joined() && !p.start.shows() && p.network.as_ref().is_some_and(|n| n.players.len() == others)
        });
    }

    /// Makes an account at the hub that is at `address`, which may be a link.
    fn register(&mut self, address: &str, name: &str, invite: &str) {
        self.write(Field::Address, address);
        self.press("Go on");
        assert_eq!(self.start.page(), Page::New, "{}", read(&self.start));
        self.write(Field::Name, name);
        self.write(Field::Invite, invite);
        self.press("Make an account");
    }

    /// Asserts that the page says `what`.
    #[track_caller]
    fn says(&self, what: &str) {
        let text = read(&self.start);
        assert!(text.contains(what), "no {what:?} in:\n{text}");
    }
}

#[test]
fn from_an_invite_code_and_a_link_into_the_instance() {
    let (hub, _homes) = hub("start");
    let address = format!("http://{}", hub.address);
    let folders = ["anna", "ben", "ben-2"].map(Folder::new);
    let mut anna = Player::new(&folders[0].0);
    anna.register(&address, "Anna", "0000-0000-0000-0000");
    anna.says("The invite code is wrong");
    anna.start.paste(Field::Invite, &hub.invite());
    anna.press("Make an account");
    anna.says("Hello, Anna");
    anna.press("Open an instance");
    anna.wait_inside(0);

    // The page of the instance, over it, when asked for.
    anna.start.open(true);
    anna.press("Make an invite link");
    anna.press("Copy the link");
    let link = anna.copied.clone();
    assert!(link.starts_with(&format!("{address}/join#")), "{link}");
    anna.says(&link);
    anna.press("Close this page");
    assert!(!anna.start.shows());

    // All that Ben has is the link and a code.
    let mut ben = Player::new(&folders[1].0);
    ben.register(&link, "Ben", &hub.invite());
    ben.wait_inside(1);
    anna.wait_inside(1);
    ben.start.open(true);
    ben.says("Anna's instance");
    ben.press("Leave the instance");
    anna.wait_inside(0);

    // The next day: signed in without a word, and the instance is in the list.
    let mut ben = Player::new(&folders[1].0);
    ben.settle();
    ben.press("Anna's instance");
    ben.wait_inside(1);
    ben.start.act(Act::Leave);
    ben.settle();

    // Ben's other PC.
    let mut other = Player::new(&folders[2].0);
    other.write(Field::Address, &address);
    other.press("Go on");
    other.write(Field::Name, "ben");
    other.press("Add this PC");
    let code = match other.start.items().into_iter().next() {
        Some(Item::Title(code)) => code,
        _ => panic!("no code"),
    };
    ben.press("Add a device");
    ben.says("can take the account from you");
    ben.write(Field::Code, &code);
    ben.press("It is mine: add it");
    ben.says("has your account now");
    assert_eq!(other.start.page(), Page::Waiting);
    // It looks every ten seconds. All sign in from one address here, so the hub may want it to wait.
    let start = Instant::now();
    while other.start.page() != Page::Home {
        assert!(start.elapsed() < WAIT, "not signed in in time");
        other.start.wait(11.0);
        other.step();
        std::thread::sleep(Duration::from_millis(500));
        other.step();
    }
    other.says("Hello, Ben");
}

#[test]
fn a_new_token_leads_back_in_and_who_is_kept_out_hears_why() {
    let (hub, mut homes) = hub("start-back");
    let address = format!("http://{}", hub.address);
    let folders = ["owner", "guest"].map(Folder::new);
    let [mut anna, mut ben] = folders.each_ref().map(|f| Player::new(&f.0));
    anna.register(&address, "Anna", &hub.invite());
    anna.press("Open an instance");
    anna.wait_inside(0);
    anna.start.open(true);
    anna.press("Make an invite link");
    anna.press("Copy the link");
    anna.start.open(false);
    ben.register(&anna.copied, "Ben", &hub.invite());
    ben.wait_inside(1);
    anna.wait_inside(1);
    let who = anna
        .network
        .as_ref()
        .and_then(|n| n.players.values().next())
        .map(|r| r.who);

    // The node starts anew: the seats and the used tokens are gone, the instance is not.
    homes[0].stop();
    let lost = |p: &Player| p.network.as_ref().is_some_and(|n| matches!(n.status, Status::Lost(_)));
    ben.wait("lost", lost);
    ben.start.wait(5.0);
    ben.says("The connection is lost");
    homes[0].start(4);
    ben.wait("back", |p| p.joined() && !p.start.shows());
    anna.wait_inside(1);
    let again = anna
        .network
        .as_ref()
        .and_then(|n| n.players.values().next())
        .map(|r| r.who);
    assert_eq!(who, again, "the same Ben");

    // Ben joins from somewhere else: the first does not take the player back by itself.
    let mut second = Player::new(&folders[1].0);
    second.settle();
    second.press("Anna's instance");
    second.wait_inside(1);
    ben.wait("out", |p| p.start.page() == Page::Home);
    ben.says("somewhere else");

    let owner = device_key(&folders[0].0.join(files::KEY)).and_then(|key| Hub::new(&address, key));
    let owner = owner.expect("Anna's account");
    let id = owner.instances().expect("a list")[0].id;
    let ben_id = second_account(&folders[1].0, &address);
    owner.ban(id, ben_id).expect("a ban");
    second.wait("out", |p| p.start.page() == Page::Home);
    second.says("You are out of the instance: the owner or a moderator of the instance keeps you out.");
    second.settle();
    second.says("No instance is open to you now");

    owner.close_instance(id).expect("closed");
    anna.wait("out", |p| p.start.page() == Page::Home);
    anna.says("You are out of the instance: the instance was closed.");
}

fn second_account(folder: &Path, address: &str) -> civbb_protocol::AccountId {
    let hub = device_key(&folder.join(files::KEY)).and_then(|key| Hub::new(address, key));
    hub.expect("a key").account().expect("an account").id
}

impl Player {
    /// Lets the list of friends be asked for again until the page is as `until` wants it.
    fn look(&mut self, what: &str, until: impl Fn(&str) -> bool) {
        let start = Instant::now();
        while !until(&read(&self.start)) {
            assert!(start.elapsed() < WAIT, "not {what} in time:\n{}", read(&self.start));
            self.start.wait(11.0);
            self.step();
            std::thread::sleep(Duration::from_millis(200));
            self.step();
        }
    }
}

#[test]
fn friends_on_the_pages_and_from_there_to_where_they_are() {
    let (hub, _homes) = hub("start-friends");
    let address = format!("http://{}", hub.address);
    let folders = ["friend-anna", "friend-ben"].map(Folder::new);
    let [mut anna, mut ben] = folders.each_ref().map(|f| Player::new(&f.0));
    anna.register(&address, "Anna", &hub.invite());
    ben.register(&address, "Ben", &hub.invite());

    anna.press("Friends");
    anna.says("You have no friends at this hub yet");
    anna.write(Field::Friend, "Ben");
    anna.press("Ask to be friends");
    anna.says("You asked Ben.");
    ben.press("Friends");
    ben.says("Anna: wants to be your friend");
    ben.press("Anna");
    ben.press("Accept");
    ben.says("Anna is offline.");

    anna.press("Back");
    anna.press("Let in who is invited");
    anna.press("Open an instance");
    anna.wait_inside(0);
    ben.look("online", |page| page.contains("Anna is online."));
    ben.press("Go there");
    ben.wait_inside(1);
    anna.wait_inside(1);

    // From an instance of his own into hers.
    ben.start.act(Act::Leave);
    ben.settle();
    anna.wait_inside(0);
    ben.press("Open an instance");
    ben.wait_inside(0);
    ben.start.open(true);
    ben.press("Friends");
    ben.press("Anna");
    ben.press("Go there");
    ben.wait_inside(1);
    anna.wait_inside(1);
    ben.start.open(true);
    ben.says("Anna's instance");
    ben.press("Friends");
    ben.press("Anna");
    ben.says("Here, in this instance");

    // Who leaves while a join is asked stays out.
    ben.start.act(Act::Leave);
    ben.settle();
    anna.wait_inside(0);
    ben.press("Friends");
    ben.press("Anna");
    let go = find(&ben.start, "Go there");
    ben.start.act(go);
    ben.start.act(Act::Leave);
    ben.settle();
    assert!(
        ben.start.page() == Page::Friend && ben.network.is_none(),
        "{}",
        read(&ben.start)
    );

    // A locked instance has no way in.
    let owner = device_key(&folders[0].0.join(files::KEY)).and_then(|key| Hub::new(&address, key));
    let owner = owner.expect("Anna's account");
    let me = second_account(&folders[0].0, &address);
    let id = owner.instances().expect("a list");
    let id = id.iter().find(|i| i.owner.id == me).expect("Anna's").id;
    owner.lock(id, true).expect("locked");
    ben.look("locked", |page| !page.contains("Go there"));
    ben.says("Anna is online, in a locked instance.");
    owner.lock(id, false).expect("unlocked");
    ben.look("unlocked", |page| page.contains("Go there"));
}

/// The parameter that the test's avatar has besides its own, kept from one wearing to the next.
const HAT: &str = "Hat";

/// What the test's player goes into, with what is kept but for the microphone, which a test leaves closed.
fn place(kept: Option<&mut Kept>) -> Config {
    let set = Flags::default().over(kept, false);
    let lean = package::spawn(|| {
        let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
        avatar.state.entries.push(Entry {
            saved: true,
            ..Entry::new(HAT, EntryKind::Bool, 0.0)
        });
        let id = package::generated_id(&avatar);
        Ok(Package::named(avatar, Vec::new(), Some(id)))
    });
    Config {
        packages: vec![lean],
        copies: 1,
        frames: None,
        warmup: 0,
        world: Some(Package::new(civbb_corpus::world(), Vec::new())),
        stations: Vec::new(),
        mirror: None,
        trackers: None,
        walk: None,
        turning: Default::default(),
        steer: Default::default(),
        vignette: set.vignette.unwrap_or(0.0),
        seated: false,
        one_handed: None,
        msaa: 1,
        connect: None,
        talk: Talk::Off,
        sounds: None,
        find: None,
        people: None,
        items: None,
        kept: None,
    }
}

#[test]
fn the_viewer_goes_in_and_out_and_in_again() {
    let (hub, _homes) = hub("start-viewer");
    let folder = Folder::new("viewer");
    let mut player = Player::new(&folder.0);
    player.register(&format!("http://{}", hub.address), "Anna", &hub.invite());
    player.press("Open an instance");
    drop(player);

    // An open microphone that was muted has to be so in every instance.
    let file = r#"{ "version": 1, "talk": "open", "muted": true }"#;
    std::fs::write(folder.0.join("settings.json"), file).expect("written");
    let microphone = |s: &Settings| (s.talk, s.muted) == (Some(Talk::Open), Some(true));
    let told = move |kept: Option<&mut Kept>| {
        assert!(kept.as_ref().is_some_and(|k| microphone(k.settings())), "another start");
        place(kept)
    };
    let screen = Screen::new(&folder.0, told).expect("a start screen");
    let (start, mut entered, mut left) = (Instant::now(), 0, false);
    let ran = view::start::run_watched(screen, [64, 64], |runtime: &mut Runtime| {
        std::thread::sleep(Duration::from_millis(5));
        let joined = (runtime.world.get_resource::<Network>()).is_some_and(|n| matches!(n.status, Status::Joined(_)));
        let islands = runtime.len();
        let screen = &mut runtime.world.resource_mut::<Screen>().start;
        assert!(start.elapsed() < WAIT, "{}", read(screen));
        match screen.page() {
            Page::Home if !screen.busy() => {
                assert!(!joined && islands == 0, "{islands} islands behind the start screen");
                left = entered == 1;
                let act = find(screen, "Your instance");
                screen.act(act);
            }
            // The world's and the player's.
            Page::Inside if joined && islands == 2 && !screen.shows() => {
                entered += 1;
                if entered == 1 {
                    // The frame that leaves is the last to see what was set.
                    screen.act(Act::Leave);
                }
                let world = &mut runtime.world;
                let mut player = world.resource_mut::<client::Player>();
                let (tall, avatar) = (player.eye_height, player.island);
                player.eye_height = Some(1.9);
                let edges = std::mem::replace(&mut world.resource_mut::<Comfort>().vignette, 0.25);
                let mut avatar = world
                    .get_mut::<Island>(avatar.expect("an avatar"))
                    .expect("it is there");
                let hat = avatar
                    .model()
                    .controller()
                    .and_then(|c| c.state.find(HAT))
                    .expect("a hat");
                let on = avatar.params()[hat as usize];
                avatar.set_param(hat, 1.0);
                let before = if entered == 1 {
                    (None, 0.0, 0.0)
                } else {
                    (Some(1.9), 0.25, 1.0)
                };
                assert_eq!((tall, edges, on), before, "in instance {entered}");
                return entered < 2;
            }
            _ => {}
        }
        true
    });
    match ran {
        Ok((summary, _)) => assert_eq!((summary.validation_errors, entered, left), (0, 2, true)),
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => eprintln!("skipped: {e}"),
        Err(e) => panic!("{e}"),
    }
}
