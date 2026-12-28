//! The toy box (ADRs 0217, 0222, 0225): the menu's Items page, on the desktop and in VR, puts things in front of the player, who takes
//! them into either hand, where they stay while it walks, and puts them down; through a node one player hands a thing to another,
//! and who joins later sees it there; what is not in the folder is a plain box. Wearing is in `wear`.

mod dress;
mod effects;
mod wear;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use civbb_client::extract::{Seen, Snapshot};
use civbb_client::frame::Runtime;
use civbb_client::island::Island;
use civbb_client::menu::{ExpressionMenu, PANEL};
use civbb_client::mirror::Mirror;
use civbb_client::net::remote::{Library, RemotePlayer};
use civbb_client::net::{Connect, Link, Network, Status};
use civbb_client::package::{self, Handle, Package};
use civbb_client::player::{Input, Player, View};
use civbb_client::toys::marks::Says;
use civbb_client::toys::shape::{Shape, held, lying, palm};
use civbb_client::toys::{Folder, Toy, Toys};
use civbb_client::vr::{Haptics, HeadsetPoses, Vr};
use civbb_core::math::{Pose, conj, from_to, length, mul, normalize, rotate, sub};
use civbb_corpus::heads::headed;
use civbb_format::hierarchy::HumanBone;
use civbb_format::item::{Part as For, Wear};
use civbb_format::package::{ContentKind, Header, Package as File, Platform};
use civbb_format::{BlobId, Document, FORMAT_VERSION, Role, SigningKey};
use civbb_node::{Config, Node};
use civbb_protocol::thing::{Adjust, Hand, Part, Request, Spot, Thing, ThingId};
use civbb_protocol::{AvatarId, InstanceId, PlayerId};
use civbb_ui::radial::{Pointer, Ring};
use civbb_xr::{Fingers, Poses, xr};

const DT: f32 = 1.0 / 60.0;
const WAIT: Duration = Duration::from_secs(20);
/// Once more poses than that are sent, the node has one: it does nothing for who has no place, and a request may overtake the first.
const POSES: u64 = 5;
pub(crate) const SCREEN: [f32; 2] = [1280.0, 720.0];

/// An item: the plain box, by another name and that much higher off its origin.
pub(crate) fn item(name: &str, up: f32) -> Document {
    let mut item = civbb_corpus::items::unknown();
    item.name = name.into();
    (item.meshes.iter_mut().flat_map(|m| &mut m.positions)).for_each(|p| p[1] += up);
    item
}

/// The plain box as a hat, as wide as the head that it stands on.
fn hat() -> Document {
    worn("Hat", For::Head)
}

fn worn(name: &str, part: For) -> Document {
    let mut item = item(name, 0.0);
    if let Role::Item(i) = &mut item.role {
        i.wear = Some(Wear {
            part,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            width: 0.1,
        });
    }
    item
}

/// A directory of its own that goes with it.
pub(crate) struct Dir(pub(crate) PathBuf);

/// What the blob of every item's textures holds: no image, so the client draws it untextured.
pub(crate) const TEXTURE: &[u8] = b"no image";

impl Drop for Dir {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Dir {
    /// With `items`, signed, by their names, and the key's public half in `key`.
    pub(crate) fn new(name: &str, items: &[Document]) -> Dir {
        let dir = std::env::temp_dir().join(format!("civbb-toys-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a directory");
        let key = SigningKey::from_bytes(&[5; 32]);
        for (i, item) in items.iter().enumerate() {
            let header = Header {
                format_version: FORMAT_VERSION,
                compiler: "test".into(),
                kind: item.kind(),
                platform: Platform::Desktop,
                root: BlobId([0; 32]),
                cost: None,
            };
            let file = File {
                header,
                blobs: Default::default(),
            };
            let mut file = file.with_document(item);
            if !item.textures.is_empty() {
                file.add_blob(TEXTURE.to_vec());
            }
            let bytes = file.encode_signed(&key);
            std::fs::write(dir.join(format!("{i}.civpkg")), bytes).expect("written");
        }
        let public: String = (key.verifying_key().as_bytes().iter())
            .map(|b| format!("{b:02x}"))
            .collect();
        std::fs::write(dir.join("key"), public).expect("written");
        Dir(dir)
    }

    pub(crate) fn folder(&self) -> Folder {
        Folder {
            dir: self.0.clone(),
            keys: self.0.join("key"),
        }
    }
}

pub(crate) fn lean() -> Handle {
    named(civbb_corpus::generate(&civbb_corpus::lean()))
}

fn named(avatar: Document) -> Handle {
    let id = package::generated_id(&avatar);
    Package::named(avatar, Vec::new(), Some(id))
}

/// A runtime with a player, a menu and marks, that shows things with what `folder` has.
pub(crate) fn runtime(folder: Option<&Path>, connect: Option<Link>, vr: bool) -> Runtime {
    runtime_as(&lean(), &[], folder, connect, vr)
}

/// [`runtime`] of who wears the avatar `package` and knows `others`.
fn runtime_as(package: &Handle, others: &[Handle], folder: Option<&Path>, connect: Option<Link>, vr: bool) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    if vr {
        runtime.add_headset(Vr::default());
    }
    if let Some(link) = connect {
        runtime.add_network(link);
        let mut library = Library::new(lean(), None);
        library.add(package);
        others.iter().for_each(|p| library.add(p));
        runtime.add_remotes(library);
        let net = runtime.world.resource::<Network>();
        net.set_avatar(package.content.expect("named"));
    }
    runtime.add_toys(folder.map(|dir| Folder {
        dir: dir.into(),
        keys: dir.join("key"),
    }));
    runtime.extract_to_snapshot();
    let e = runtime.spawn_package(package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<Player>().view = View::Third;
    runtime.world.resource_mut::<ExpressionMenu>().screen = SCREEN;
    runtime
}

/// Steps all of them in real time until `done`.
pub(crate) fn until(all: &mut [&mut Runtime], what: &str, mut done: impl FnMut(&mut [&mut Runtime]) -> bool) {
    let (start, mut last) = (Instant::now(), Instant::now());
    while !done(all) {
        if start.elapsed() > WAIT {
            let things: Vec<_> = all.iter().map(|r| things(r)).collect();
            panic!("{what}: {things:?}");
        }
        std::thread::sleep(Duration::from_millis(4));
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        all.iter_mut().for_each(|r| _ = r.step(dt));
    }
}

/// Steps for that long.
pub(crate) fn pass(runtime: &mut Runtime, seconds: f32) {
    for _ in 0..(seconds / DT) as usize {
        runtime.step(DT);
    }
}

pub(crate) fn things(runtime: &Runtime) -> Vec<Thing> {
    let toys = runtime.world.resource::<Toys>();
    let things = toys.things(runtime.world.get_resource::<Network>());
    things.map_or(Vec::new(), |t| t.all.values().copied().collect())
}

/// The items on offer.
pub(crate) fn offered(runtime: &Runtime) -> usize {
    let toys = runtime.world.resource::<Toys>();
    let things = toys.things(runtime.world.get_resource::<Network>());
    things.map_or(0, |t| t.items.len())
}

/// Presses sector `i` of `n` of the open menu, and lets go.
pub(crate) fn press(runtime: &mut Runtime, n: usize, i: usize) {
    let ring = Ring::new(SCREEN);
    let pos = ring.at((ring.inner + ring.outer) / 2.0, Ring::middle(n, i));
    for (press, release) in [(true, false), (false, true)] {
        runtime.world.resource_mut::<ExpressionMenu>().pointer = Pointer {
            pos,
            press,
            release,
            back: false,
        };
        runtime.step(DT);
    }
}

/// Opens the menu and enters its page of items: the avatar's pages, locomotion, items and, with a network, safety.
pub(crate) fn open_items(runtime: &mut Runtime) {
    let pages = pages();
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    runtime.step(DT);
    let safety = usize::from(runtime.world.contains_resource::<Network>());
    press(runtime, pages + safety, pages - 1);
}

pub(crate) fn pages() -> usize {
    let lean = civbb_corpus::generate(&civbb_corpus::lean());
    let menu = &(lean.avatar().and_then(|a| a.expressions.as_ref()).expect("a menu")).menu;
    menu.controls.len() + 2
}

/// Presses the key that takes with that hand, and steps once.
pub(crate) fn take(runtime: &mut Runtime, hand: usize) {
    runtime.world.resource_mut::<Input>().take[hand] = true;
    runtime.step(DT);
}

fn close(a: [f32; 3], b: [f32; 3], tolerance: f32) -> bool {
    length(sub(a, b)) < tolerance
}

/// Where the island of a thing is.
fn shown(runtime: &mut Runtime, thing: ThingId) -> Pose {
    let mut q = runtime.world.query::<(&Toy, &Island)>();
    let all: Vec<_> = (q.iter(&runtime.world).filter(|(t, _)| t.0 == thing))
        .map(|(_, i)| i.origin)
        .collect();
    assert_eq!(all.len(), 1, "one island for {thing:?}");
    all[0]
}

pub(crate) fn islands(runtime: &mut Runtime) -> usize {
    let mut q = runtime.world.query::<&Toy>();
    q.iter(&runtime.world).count()
}

/// That the player's hand has the thing at its palm, by the box's side.
fn assert_in_hand(runtime: &mut Runtime, thing: ThingId, hand: usize, what: &str) {
    let at = shown(runtime, thing);
    let own = runtime.world.resource::<Player>().island.expect("an island");
    let wrist = runtime.world.get::<Island>(own).expect("it is there").wrist(hand);
    let side = if hand == 0 { 0.05 } else { -0.05 };
    let (side, palm) = (at.point([side, 0.05, 0.0]), palm(&wrist, 1.0));
    // As the wire rounds it, and as the avatar's size is not quite that of who grips are made for.
    assert!(close(side, palm, 0.03), "{what}: {side:?} in {palm:?}");
}

#[test]
fn the_desktop_player_makes_takes_carries_and_puts_down() {
    let dir = Dir::new("desktop", &[item("Low", 0.0), item("High", 0.2)]);
    let mut runtime = runtime(Some(&dir.0), None, false);
    until(&mut [&mut runtime], "the folder is read", |r| offered(r[0]) == 2);

    // Put away, wear, effects, clear, low, high.
    open_items(&mut runtime);
    press(&mut runtime, 6, 5);
    let [thing] = things(&runtime)[..] else {
        panic!("one press, one thing: {:?}", things(&runtime));
    };
    let Spot::Lying(place) = thing.spot else {
        panic!("{thing:?}")
    };
    assert_eq!(thing.item, 1);
    let ahead = lying(&place);
    assert!(close(ahead.pos, [0.0, 0.0, 1.0], 0.02), "{ahead:?}");
    assert!(rotate(ahead.rot, [0.0, 0.0, 1.0])[2] < -0.99, "it faces the player");
    // The next one lies beside it.
    press(&mut runtime, 6, 4);
    let both: Vec<_> = things(&runtime).iter().map(|t| t.spot).collect();
    let [Spot::Lying(a), Spot::Lying(b)] = both[..] else {
        panic!("{both:?}")
    };
    assert!(length(sub(lying(&a).pos, lying(&b).pos)) > 0.3, "{both:?}");
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    until(&mut [&mut runtime], "both are shown", |r| islands(r[0]) == 2);

    // Looking ahead and down at the first, that is the one with a mark, and the right hand takes it.
    runtime.world.resource_mut::<Player>().pitch = -0.95;
    pass(&mut runtime, 0.1);
    let marks = runtime.world.resource::<Snapshot>().overlay.marks.clone();
    let [mark] = marks[..] else { panic!("{marks:?}") };
    assert_eq!(mark.says, Says::Take);
    assert!(close(mark.at, [0.0, 0.25, 1.0], 0.02), "its middle: {mark:?}");
    take(&mut runtime, 1);
    let is_held = |r: &Runtime, hand| {
        let first = things(r)[0].spot;
        matches!(first, Spot::Held { grip, waits: None, .. } if grip.hand == hand)
    };
    assert!(is_held(&runtime, Hand::Right), "{:?}", things(&runtime));
    pass(&mut runtime, 0.3);
    // It hangs in the hand and stays there while the player walks and its arms swing.
    runtime.world.resource_mut::<Input>().forward = 1.0;
    for i in 0..60 {
        runtime.step(DT);
        let Spot::Held { grip, .. } = things(&runtime)[0].spot else {
            panic!("held")
        };
        let own = runtime.world.resource::<Player>().island.expect("an island");
        let wrist = runtime.world.get::<Island>(own).expect("there").wrist(1);
        let at = shown(&mut runtime, thing.id);
        assert!(close(at.pos, held(&wrist, &grip).pos, 1e-4), "frame {i}");
    }
    runtime.world.resource_mut::<Input>().forward = 0.0;
    runtime.step(DT);
    let walked = runtime.world.resource::<Player>().pos;
    assert!(walked[2] > 1.0, "{walked:?}");

    // The arm holds it up in front of the face, upright and facing where the player does, wherever the animation has the hands.
    let at = shown(&mut runtime, thing.id);
    let ahead = sub(at.pos, walked);
    assert!(ahead[2] > 0.2 && ahead[1] > 1.0, "{ahead:?}");
    for axis in [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
        assert!(close(rotate(at.rot, axis), axis, 0.02), "{at:?}");
    }

    // The other hand can take the other one only.
    let targets = runtime.world.resource::<Toys>().targets();
    assert_ne!(targets[0], Some(thing.id));
    assert_eq!(targets[1], None);

    // The same key puts it down: it sinks to the ground below the hand and stands on it, 0.2 m above its origin.
    let high = shown(&mut runtime, thing.id).pos[1];
    take(&mut runtime, 1);
    let Spot::Lying(place) = things(&runtime)[0].spot else {
        panic!("{:?}", things(&runtime))
    };
    let down = lying(&place);
    assert!((down.pos[1] + 0.2).abs() < 0.01, "{down:?}");
    assert!((down.pos[2] - walked[2]).abs() < 1.0, "{down:?} at {walked:?}");
    let mut before = shown(&mut runtime, thing.id).pos[1];
    assert!((before - high).abs() < 0.05, "it starts from the hand");
    for _ in 0..90 {
        runtime.step(DT);
        let now = shown(&mut runtime, thing.id).pos[1];
        assert!(now <= before + 1e-5, "it only sinks");
        before = now;
    }
    assert!(close(shown(&mut runtime, thing.id).pos, down.pos, 1e-3));
    let hands = runtime.islands()[0].targets.hands;
    assert!(hands.iter().all(Option::is_none), "the arm is the animation's again");

    // Taken with the left hand and put away from the menu, then all is cleared.
    runtime.world.resource_mut::<Player>().view = View::Orbit;
    runtime.step(DT);
    take(&mut runtime, 0);
    let held = |r: &Runtime| things(r).iter().filter(|t| matches!(t.spot, Spot::Held { .. })).count();
    assert_eq!(held(&runtime), 1, "in orbit view what is near is taken");
    open_items(&mut runtime);
    press(&mut runtime, 6, 0);
    assert_eq!((things(&runtime).len(), held(&runtime)), (1, 0));
    press(&mut runtime, 6, 3);
    assert!(things(&runtime).is_empty());
    runtime.step(DT);
    assert_eq!(islands(&mut runtime), 0);
    // Eight and no more.
    for _ in 0..10 {
        press(&mut runtime, 6, 4);
    }
    assert_eq!(things(&runtime).len(), 8);
}

/// `at` as the player's own body sees it.
fn in_body(runtime: &Runtime, at: Pose) -> Pose {
    let own = runtime.world.resource::<Player>().island.expect("an island");
    let body = runtime.world.get::<Island>(own).expect("there").origin;
    let back = conj(body.rot);
    Pose {
        pos: rotate(back, sub(at.pos, body.pos)).map(|x| x / body.scale),
        rot: mul(back, at.rot),
        scale: 1.0,
    }
}

/// Where the player's right wrist is, as its body sees it.
fn right_wrist(runtime: &Runtime) -> Pose {
    let own = runtime.world.resource::<Player>().island.expect("an island");
    let wrist = runtime.world.get::<Island>(own).expect("there").wrist(1);
    in_body(runtime, wrist)
}

#[test]
fn the_raised_hand_goes_with_the_body_in_the_same_frame() {
    let dir = Dir::new("same-frame", &[item("Low", 0.0)]);
    let mut runtime = runtime(Some(&dir.0), None, false);
    until(&mut [&mut runtime], "the folder is read", |r| offered(r[0]) == 1);
    // Put away, wear, effects, clear, the item.
    open_items(&mut runtime);
    press(&mut runtime, 5, 4);
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    until(&mut [&mut runtime], "it is shown", |r| islands(r[0]) == 1);
    let id = things(&runtime)[0].id;
    runtime.world.resource_mut::<Player>().pitch = -0.95;
    pass(&mut runtime, 0.1);

    // The arm starts from where the hand is, though the body turns in that very step.
    let down = right_wrist(&runtime).pos;
    runtime.world.resource_mut::<Player>().yaw += 0.5;
    take(&mut runtime, 1);
    assert!(
        matches!(things(&runtime)[0].spot, Spot::Held { .. }),
        "{:?}",
        things(&runtime)
    );
    let started = right_wrist(&runtime).pos;
    assert!(close(started, down, 0.05), "{down:?} to {started:?}");

    pass(&mut runtime, 0.5);
    let thing = shown(&mut runtime, id);
    let held = in_body(&runtime, thing);
    let same = |runtime: &mut Runtime, tolerance: f32, what: &str| {
        let thing = shown(runtime, id);
        let now = in_body(runtime, thing);
        assert!(close(now.pos, held.pos, tolerance), "{what}: {held:?} to {now:?}");
        for axis in [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            let (a, b) = (rotate(held.rot, axis), rotate(now.rot, axis));
            assert!(close(a, b, tolerance), "{what}: turned from {a:?} to {b:?}");
        }
    };
    let mut player = runtime.world.resource_mut::<Player>();
    player.pos[0] += 3.0;
    player.yaw += 1.0;
    runtime.step(DT);
    same(&mut runtime, 0.02, "set aside and turned");
    // Walking: less than the 3.3 cm that a frame at 2 m/s makes.
    runtime.world.resource_mut::<Input>().forward = 1.0;
    for i in 0..30 {
        runtime.step(DT);
        same(&mut runtime, 0.02, &format!("step {i} of the walk"));
    }
}

#[test]
fn whoever_has_grown_holds_it_by_the_palm_again() {
    let dir = Dir::new("grown", &[item("Low", 0.0)]);
    let mut runtime = runtime(Some(&dir.0), None, false);
    until(&mut [&mut runtime], "the folder is read", |r| offered(r[0]) == 1);
    open_items(&mut runtime);
    press(&mut runtime, 5, 4);
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    until(&mut [&mut runtime], "it is shown", |r| islands(r[0]) == 1);
    runtime.step(DT);
    let thing = things(&runtime)[0].id;
    for hand in [0, 1] {
        take(&mut runtime, hand);
        pass(&mut runtime, 0.5);
        assert_in_hand(&mut runtime, thing, hand, "taken");
        take(&mut runtime, hand);
        pass(&mut runtime, 1.5);
    }
    take(&mut runtime, 1);
    for _ in 0..10 {
        runtime.world.resource_mut::<Input>().resize = Some(1.1);
        runtime.step(DT);
    }
    pass(&mut runtime, 2.5);
    let eyes = lean().avatar.avatar().expect("an avatar").viewpoint[1];
    let size = eyes * runtime.world.resource::<Player>().scale / 1.6;
    assert!(size > 2.0, "{size}");
    let own = runtime.world.resource::<Player>().island.expect("an island");
    let wrist = runtime.world.get::<Island>(own).expect("there").wrist(1);
    let side = shown(&mut runtime, thing).point([-0.05, 0.05, 0.0]);
    assert!(close(side, palm(&wrist, size), 0.03), "{side:?}");
}

fn posef(pos: [f32; 3], [x, y, z, w]: [f32; 4]) -> xr::Posef {
    let [px, py, pz] = pos;
    xr::Posef {
        orientation: xr::Quaternionf { x, y, z, w },
        position: xr::Vector3f { x: px, y: py, z: pz },
    }
}

/// In VR the ray picks from the same page, pointing at a thing and closing the hand takes it, and opening it puts it down.
#[test]
fn in_vr_a_hand_that_closes_takes_and_one_that_opens_puts_down() {
    let dir = Dir::new("vr", &[item("Low", 0.0)]);
    let mut runtime = runtime(Some(&dir.0), None, true);
    // In the play space, the player looking along -Z. The right hand points at `at`; its trigger and its grip.
    let hand = [0.25, 1.1, -0.35];
    let frame = |runtime: &mut Runtime, menu: bool, at: [f32; 3], trigger: f32, squeeze: f32| {
        let aim = from_to([0.0, 0.0, -1.0], normalize(sub(at, hand)));
        let fingers = Fingers {
            trigger,
            squeeze,
            ..Fingers::default()
        };
        runtime.world.insert_resource(HeadsetPoses(Poses {
            head: Some(posef([0.0, 1.6, 0.0], [0.0, 0.0, 0.0, 1.0])),
            grips: [
                Some(posef([-0.25, 1.1, -0.35], [0.0, 0.0, 0.0, 1.0])),
                Some(posef(hand, [0.0, 0.0, 0.0, 1.0])),
            ],
            aims: [None, Some(posef(hand, aim))],
            fingers: [Some(Fingers::default()), Some(fingers)],
            menu,
            ..Poses::default()
        }));
        runtime.step(DT);
        std::mem::take(&mut runtime.world.resource_mut::<Haptics>().0)
    };
    let away = [0.25, 1.1, -5.0];
    let start = Instant::now();
    while offered(&runtime) == 0 {
        assert!(start.elapsed() < WAIT, "the folder is read");
        frame(&mut runtime, false, away, 0.0, 0.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    frame(&mut runtime, true, away, 0.0, 0.0);
    let pick = |runtime: &mut Runtime, n: usize, i: usize| {
        let ring = Ring::new([PANEL; 2]);
        let px = ring.at((ring.inner + ring.outer) / 2.0, Ring::middle(n, i));
        let panel = runtime.world.resource::<ExpressionMenu>().panel().expect("open");
        for trigger in [0.0, 1.0, 0.0] {
            frame(runtime, false, panel.point(px), trigger, 0.0);
        }
    };
    let pages = pages();
    pick(&mut runtime, pages, pages - 1);
    pick(&mut runtime, 5, 4);
    let [thing] = things(&runtime)[..] else {
        panic!("one press, one thing: {:?}", things(&runtime));
    };
    frame(&mut runtime, true, away, 0.0, 0.0);
    frame(&mut runtime, true, away, 0.0, 0.0);
    assert!(!runtime.world.resource::<ExpressionMenu>().radial.is_open());
    let start = Instant::now();
    while islands(&mut runtime) == 0 {
        assert!(start.elapsed() < WAIT, "it is shown");
        frame(&mut runtime, false, away, 0.0, 0.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    frame(&mut runtime, false, away, 0.0, 0.0);
    assert_eq!(
        runtime.world.resource::<Toys>().targets(),
        [None; 2],
        "nobody points at it"
    );

    // Where it lies, a metre in front, in the play space: the avatar is about as tall as the user.
    let at = [0.0, 0.05, -1.0];
    frame(&mut runtime, false, at, 0.0, 0.0);
    frame(&mut runtime, false, at, 0.0, 0.0);
    assert_eq!(runtime.world.resource::<Toys>().targets(), [None, Some(thing.id)]);
    let mut felt = Vec::new();
    for _ in 0..30 {
        felt.extend(frame(&mut runtime, false, away, 0.0, 1.0));
    }
    let mut pulses = felt.chunks(2).enumerate().filter(|(_, h)| h[1].is_some());
    // The hand still pointed there in the frame before.
    let taken = things(&runtime)[0].spot;
    assert!(
        matches!(taken, Spot::Lying(_)),
        "what it doesn't point at when it closes is not taken: {taken:?}"
    );
    assert!(pulses.next().is_none());
    frame(&mut runtime, false, at, 0.0, 0.0);
    let mut felt = 0;
    for _ in 0..30 {
        felt += usize::from(frame(&mut runtime, false, at, 0.0, 1.0)[1].is_some());
    }
    assert_eq!(felt, 1, "one pulse as it comes");
    assert_in_hand(&mut runtime, thing.id, 1, "in VR");
    let hand_height = shown(&mut runtime, thing.id).pos[1];
    assert!(hand_height > 0.7, "{hand_height}");
    // A little looser is still closed.
    frame(&mut runtime, false, at, 0.0, 0.4);
    assert!(matches!(things(&runtime)[0].spot, Spot::Held { .. }));
    frame(&mut runtime, false, at, 0.0, 0.0);
    let Spot::Lying(place) = things(&runtime)[0].spot else {
        panic!("{:?}", things(&runtime))
    };
    assert!(lying(&place).pos[1].abs() < 0.01);
}

pub(crate) fn node(rt: &tokio::runtime::Runtime, dir: &Path) -> Node {
    let (items, refused) = civbb_node::items::read(dir).expect("the folder");
    assert!(refused.is_empty(), "{refused:?}");
    rt.block_on(async {
        Node::start(Config {
            listen: "127.0.0.1:0".parse().expect("address"),
            instances: vec![InstanceId(1)],
            items,
            ..Config::default()
        })
    })
    .expect("node starts")
}

pub(crate) fn link(node: &Node) -> Link {
    Link::connect(Connect {
        addr: node.addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    })
    .expect("network thread")
}

pub(crate) fn me(runtime: &Runtime) -> Option<PlayerId> {
    match runtime.world.resource::<Network>().status {
        Status::Joined(you) => Some(you),
        _ => None,
    }
}

/// Says what `runtime` shows on the thing.
fn says(runtime: &Runtime) -> Vec<Says> {
    let marks = &runtime.world.resource::<Snapshot>().overlay.marks;
    marks.iter().map(|m| m.says).collect()
}

/// Where `runtime` shows the thing, and where the right palm of `who` is there.
pub(crate) fn in_hand_of(runtime: &mut Runtime, thing: ThingId, who: PlayerId) -> bool {
    let mut q = runtime.world.query::<(&Toy, &Island)>();
    let Some(at) = q
        .iter(&runtime.world)
        .find(|(t, _)| t.0 == thing)
        .map(|(_, i)| i.origin)
    else {
        return false;
    };
    let wrist = if me(runtime) == Some(who) {
        let own = runtime.world.resource::<Player>().island.expect("an island");
        runtime.world.get::<Island>(own).map(|i| i.wrist(1))
    } else {
        let mut q = runtime.world.query::<(&RemotePlayer, &Island)>();
        let other = q
            .iter(&runtime.world)
            .find(|(r, _)| r.player == who && r.avatar.is_some());
        other.map(|(_, i)| i.wrist(1))
    };
    wrist.is_some_and(|w| close(at.point([-0.05, 0.05, 0.0]), palm(&w, 1.0), 0.03))
}

#[test]
fn a_thing_goes_from_one_player_to_the_other_and_a_third_who_joins_sees_it() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let dir = Dir::new("node", &[item("Low", 0.0), item("High", 0.2)]);
    let node = node(&rt, &dir.0);
    // B has no folder: it sees plain boxes.
    let mut a = runtime(Some(&dir.0), Some(link(&node)), false);
    let mut b = runtime(None, Some(link(&node)), false);
    until(&mut [&mut a, &mut b], "both see each other and the items", |r| {
        r.iter_mut().all(|r| {
            let mut q = r.world.query::<&RemotePlayer>();
            let others = q.iter(&r.world).filter(|r| r.avatar.is_some()).count();
            offered(r) == 2 && others == 1 && r.world.resource::<Network>().sent > 0
        })
    });
    let (pa, pb) = (me(&a).expect("joined"), me(&b).expect("joined"));
    // Opposite each other on the ring; A in orbit view takes what is near.
    a.world.resource_mut::<Player>().view = View::Orbit;
    b.world.resource_mut::<Player>().view = View::Orbit;

    let make = |r: &mut Runtime| {
        let pages = pages();
        r.world.resource_mut::<ExpressionMenu>().toggle = true;
        r.step(DT);
        press(r, pages + 1, pages - 1);
        press(r, 6, 4);
        r.world.resource_mut::<ExpressionMenu>().toggle = true;
        r.step(DT);
    };
    make(&mut a);
    until(&mut [&mut a, &mut b], "both show it", |r| {
        r.iter_mut().all(|r| islands(r) == 1)
    });
    let thing = things(&a)[0].id;
    a.step(DT);
    assert_eq!(a.world.resource::<Toys>().targets(), [Some(thing); 2]);
    take(&mut a, 1);
    until(&mut [&mut a, &mut b], "A holds it for both", |r| {
        r.iter_mut().all(|r| in_hand_of(r, thing, pa))
    });

    // B reaches for it: both see that it waits, and A still has it.
    b.step(DT);
    assert_eq!(
        b.world.resource::<Toys>().targets(),
        [Some(thing); 2],
        "{:?}",
        things(&b)
    );
    take(&mut b, 1);
    until(&mut [&mut a, &mut b], "B waits", |r| {
        says(r[0]) == [Says::Wanted] && says(r[1]) == [Says::Waiting]
    });
    // B thinks better of it, then asks again.
    take(&mut b, 1);
    until(&mut [&mut a, &mut b], "B waits no more", |r| {
        says(r[0]).is_empty() && says(r[1]) == [Says::Take]
    });
    assert!(in_hand_of(&mut a, thing, pa));
    b.step(DT);
    take(&mut b, 1);
    until(&mut [&mut a, &mut b], "B waits again", |r| says(r[0]) == [Says::Wanted]);
    take(&mut a, 1);
    until(&mut [&mut a, &mut b], "B has it for both", |r| {
        r.iter_mut().all(|r| in_hand_of(r, thing, pb))
    });
    // For good: nobody lets go of it by itself.
    let start = Instant::now();
    until(&mut [&mut a, &mut b], "a while", |_| {
        start.elapsed() > Duration::from_millis(2500)
    });
    assert!(in_hand_of(&mut a, thing, pb) && in_hand_of(&mut b, thing, pb));

    // C joins, with the folder, and sees it in B's right hand.
    let mut c = runtime(Some(&dir.0), Some(link(&node)), false);
    until(&mut [&mut a, &mut b, &mut c], "C sees it", |r| {
        in_hand_of(r[2], thing, pb)
    });
    assert_eq!(things(&c)[0].owner, pa);

    drop(b);
    // Clear all is for who sits at the node's PC, as here.
    let pages = pages();
    c.world.resource_mut::<ExpressionMenu>().toggle = true;
    c.step(DT);
    press(&mut c, pages + 1, pages - 1);
    press(&mut c, 6, 3);
    until(&mut [&mut a, &mut c], "all is gone for both", |r| {
        r.iter_mut().all(|r| islands(r) == 0)
    });
}

/// The node says nothing for a hand that asks for what is gone, holds or isn't allowed: the hand gives up by itself, and what
/// it holds without wanting to is put down.
#[test]
fn a_hand_and_the_node_agree_in_the_end() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let dir = Dir::new("agree", &[item("Low", 0.0)]);
    let node = node(&rt, &dir.0);
    let mut a = runtime(Some(&dir.0), Some(link(&node)), false);
    a.world.resource_mut::<Player>().view = View::Orbit;
    until(&mut [&mut a], "it has a place", |r| {
        offered(r[0]) == 1 && r[0].world.resource::<Network>().sent > POSES
    });
    let place = civbb_client::toys::shape::place(a.world.resource::<Player>().pos, 0.0);
    // Past the hands: asked for by the network's side alone.
    let ask = |r: &Runtime, request| assert!(r.world.resource::<Network>().ask(request));
    ask(&a, Request::Spawn { item: 0, place });
    until(&mut [&mut a], "it lies there", |r| islands(r[0]) == 1);
    let thing = things(&a)[0].id;
    let shape = Shape::of(&Package::new(item("Low", 0.0), Vec::new()));
    let grip = shape.grip(Hand::Left, 1.0);
    ask(&a, Request::Take { thing, grip });
    let is_held = |r: &Runtime| matches!(things(r)[0].spot, Spot::Held { .. });
    until(&mut [&mut a], "the left hand has it", |r| is_held(r[0]));
    until(&mut [&mut a], "and puts it down", |r| !is_held(r[0]));
    // The right hand wants it, but it goes before that arrives.
    a.step(DT);
    ask(&a, Request::PutAway { thing });
    take(&mut a, 1);
    until(&mut [&mut a], "it is gone", |r| {
        islands(r[0]) == 0 && things(r[0]).is_empty()
    });
}

/// Anything but an item that a trusted key signed is not in the box, and somebody's things made of it are plain boxes.
#[test]
fn only_trusted_items_are_offered() {
    let avatar = civbb_corpus::generate(&civbb_corpus::lean());
    assert_eq!(avatar.kind(), ContentKind::Avatar);
    let dir = Dir::new("trust", &[item("Low", 0.0), avatar]);
    std::fs::write(dir.0.join("2.civpkg"), b"nothing").expect("written");
    let folder = dir.folder();
    let items = package::items_in(&folder.dir, &folder.keys).expect("read");
    let names: Vec<_> = items.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(names, ["Low"]);
    let load = package::item_finder(folder.dir.clone(), folder.keys.clone());
    let get = |id| bevy_tasks::block_on(load(id).expect("tried"));
    let known = get(items[0].0).expect("it is there");
    assert_eq!(known.avatar.name, "Low");
    assert!(get(AvatarId([1; 32])).is_err());
    let other: String = SigningKey::from_bytes(&[6; 32])
        .verifying_key()
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    std::fs::write(&folder.keys, other).expect("written");
    assert!(package::items_in(&folder.dir, &folder.keys).expect("read").is_empty());
    assert!(get(items[0].0).is_err());
}
