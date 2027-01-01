//! Remote players (ADR 0141): an island driven from recorded pose messages takes the sender's IK targets, origin,
//! platform values and synced parameters; two networked runtimes each show the other's avatar where it walks,
//! a player without a known avatar shows the placeholder, and leaving despawns the island and, some time later, frees the
//! avatar.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use civbb_client::frame::{self, Runtime};
use civbb_client::net::remote::{Library, RemotePlayer, drive, unpack};
use civbb_client::net::{Connect, Link, Network, Status, pose};
use civbb_client::package::{self, Handle, Package};
use civbb_client::player::{EYE_MAX, EYE_MIN, Input, Player};
use civbb_client::tracking::Scripted;
use civbb_client::{Island, Model};
use civbb_core::math::Pose as Origin;
use civbb_format::animator::{Action, EntryOp};
use civbb_format::dynamics::{ContactShape, ReceiverKind};
use civbb_format::state::{Entry, EntryKind, Platform, Range, SyncMode};
use civbb_node::{Config, Node};
use civbb_protocol::pose::{self as wire, Receiver, Sender, Update};
use civbb_protocol::wire::Reader;
use civbb_protocol::{AvatarId, InstanceId};

const DT: f32 = 1.0 / 90.0;
const WAIT: Duration = Duration::from_secs(10);

/// The lean corpus avatar, with the platform entries a Gesture layer reads (ADR 0096).
pub(crate) fn lean() -> Handle {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let state = &mut avatar.state.entries;
    state.push(Entry::new(Platform::GestureLeft.name(), EntryKind::Int, 0.0));
    state.push(Entry::new(Platform::GestureRight.name(), EntryKind::Int, 0.0));
    state.push(Entry::new(Platform::Grounded.name(), EntryKind::Bool, 0.0));
    let id = package::generated_id(&avatar);
    Package::named(avatar, Vec::new(), Some(id))
}

/// A runtime whose player walks `package` forward.
fn walking(package: &Handle) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_player();
    let e = runtime.spawn_package(package, 0, true, Origin::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<Input>().forward = 1.0;
    runtime
}

fn close(a: [f32; 3], b: [f32; 3], tolerance: f32) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tolerance)
}

/// Whose seat is taken is read off the pose, also for an avatar that doesn't read `InStation` (ADR 0271).
#[test]
fn a_remote_island_is_in_a_station_as_its_pose_says() {
    let package = lean();
    let mut runtime = walking(&package);
    let remote = runtime.spawn_package(&package, 1, false, Origin::IDENTITY);
    let mut island = runtime.world.get_mut::<Island>(remote).expect("remote island");
    for flags in [wire::Platform::IN_STATION, 0] {
        let mut pose = wire::Pose::default();
        pose.platform.flags = flags;
        drive(&mut island, &pose, 1.5, None);
        assert_eq!(island.in_station(), flags != 0);
    }
}

#[test]
fn synced_parameters_unpack_as_they_were_packed() {
    let synced = |mut e: Entry, range| {
        (e.range, e.sync) = (range, SyncMode::Owner);
        e
    };
    let entries = [
        synced(Entry::new("on", EntryKind::Bool, 0.0), None),
        Entry::new("local", EntryKind::Float, 0.0),
        synced(
            Entry::new("int", EntryKind::Int, 0.0),
            Some(Range::Int { min: 0, max: 7 }),
        ),
        synced(
            Entry::new("float", EntryKind::Float, 0.0),
            Some(Range::Float {
                min: 0.0,
                max: 1.0,
                bits: 8,
            }),
        ),
    ];
    let values = [1.0, 0.3, 5.0, 0.5];
    let bytes = pose::pack(&entries, &values);
    let mut got = Vec::new();
    unpack(&entries, &bytes, |i, v| got.push((i, v)));
    let want: Vec<_> = [0, 2, 3]
        .map(|i| {
            (
                i,
                entries[i as usize].decode(entries[i as usize].encode(values[i as usize])),
            )
        })
        .into();
    assert_eq!(got, want);
    // Bytes cut short: the entries past them are left alone.
    let mut got = Vec::new();
    unpack(&entries, &bytes[..1], |i, _| got.push(i));
    assert_eq!(got, [0, 2]);
}

/// The wearer keeps what the others get, whoever writes a fraction to an entry of whole numbers (ADR 0199).
#[test]
fn whole_number_entries_are_the_same_for_the_wearer_and_the_others() {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let first = avatar.state.entries.len() as u32;
    let mut entry = |kind, min, max| {
        avatar.state.entries.push(Entry {
            range: Some(Range::Int { min, max }),
            sync: SyncMode::Owner,
            ..Entry::new(format!("whole {}", avatar.state.entries.len()), kind, 0.0)
        });
        avatar.state.entries.len() as u32 - 1
    };
    let (float, int) = (EntryKind::Float, EntryKind::Int);
    let set = [
        (entry(float, 0, 255), 2.5, 2.0),
        (entry(int, 0, 255), 2.5, 2.0),
        (entry(float, 0, 255), 3.5, 4.0),
        (entry(float, 0, 1), 0.3, 1.0),
    ];
    let copied = [(entry(float, 0, 255), 3.0), (entry(int, 0, 255), 3.0)];
    let [touched, random] = [entry(float, 0, 255), entry(float, 0, 255)];
    avatar.state.entries.push(Entry::new("source", float, 3.7));
    let src = avatar.state.entries.len() as u32 - 1;

    // A sender 0.03 m from the middle of a receiver of 0.1 m: proximity 0.7.
    let receiver = &mut avatar.contacts.receivers[0];
    (receiver.allow_self, receiver.kind) = (true, ReceiverKind::Proximity);
    receiver.parameter = Some(touched);
    receiver.volume.shape = ContactShape::Sphere { radius: 0.1 };
    let sender = &mut avatar.contacts.senders[0].volume;
    *sender = receiver.volume.clone();
    sender.shape = ContactShape::Sphere { radius: 0.0 };
    sender.position[1] += 0.03;

    let mut ops: Vec<EntryOp> = (set.iter())
        .map(|&(param, value, _)| EntryOp::Set { param, value })
        .collect();
    ops.extend(copied.map(|(dst, _)| EntryOp::Copy { src, dst, remap: None }));
    ops.push(EntryOp::Random {
        param: random,
        min: 5.0,
        max: 9.0,
        chance: 0.0,
    });
    let layers = &mut avatar.animator.as_mut().expect("lean has an animator").layers;
    let mut layer = layers[0].clone();
    layer.state_machine.any_state_transitions.clear();
    layer.state_machine.states.truncate(1);
    let state = &mut layer.state_machine.states[0];
    (state.motion, state.transitions) = (None, Vec::new());
    state.actions = vec![Action::Entries { owner_only: true, ops }];
    layer.state_machine.default_state = 0;
    layer.state_machine.entry_transitions.clear();
    layers.push(layer);
    civbb_format::validate::validate(&avatar, &Default::default(), |_| true).expect("a valid avatar");

    let model = Arc::new(Model::new(&avatar));
    let mut wearer = vec![Island::new(model.clone(), 0, true, Origin::IDENTITY)];
    let mut other = Island::new(model, 1, false, Origin::IDENTITY);
    for _ in 0..4 {
        frame::step(&mut wearer, |_, _| true, DT);
    }
    let proximity = wearer[0].contact_values()[0];
    assert!((proximity - 0.7).abs() < 0.01, "{proximity}");
    let entries = &avatar.state.entries;
    let bytes = pose::pack(entries, wearer[0].params());
    unpack(entries, &bytes, |i, v| other.set_param(i, v));
    let (worn, seen) = (wearer[0].params(), other.params());
    for i in first..src {
        assert_eq!(worn[i as usize], seen[i as usize], "{}", entries[i as usize].name);
    }
    let want = set
        .map(|(i, _, v)| (i, v))
        .into_iter()
        .chain(copied)
        .chain([(touched, 1.0)]);
    for (i, v) in want {
        assert_eq!(worn[i as usize], v, "{}", entries[i as usize].name);
    }
    let drawn = worn[random as usize];
    assert!((5.0..=9.0).contains(&drawn) && drawn.fract() == 0.0, "{drawn}");
}

#[test]
fn a_remote_island_follows_recorded_pose_messages() {
    let package = lean();
    let mut runtime = walking(&package);
    runtime.add_trackers(Some(Scripted::new(10).expect("10-point trackers")));
    runtime.world.resource_mut::<Input>().gestures = [2, 5];
    let remote = runtime.spawn_package(&package, 1, false, Origin::IDENTITY);
    let controller = package.model.controller().expect("lean has an animator");
    let entries = &controller.state.entries;
    let toggle = (entries.iter().position(|e| e.sync == SyncMode::Owner)).expect("lean syncs a toggle");
    let own = package.avatar.avatar().map_or(0.0, |a| a.viewpoint[1]);
    let (mut tx, mut rx) = (Sender::default(), Receiver::default());
    for frame in 0..120 {
        runtime.step(DT);
        // The head turned aside, as on a seat.
        runtime.island_mut(0).targets.aside = 0.7;
        let local = runtime.islands()[0].targets;
        let on = if frame % 40 < 20 { 1.0 } else { 0.0 };
        runtime.island_mut(0).set_param(toggle as u32, on);
        // The message as the network thread would send it, through bytes, applied against acknowledged states.
        let (player, input) = (runtime.world.resource::<Player>(), runtime.world.resource::<Input>());
        let wire = pose::of(runtime.islands()[0], player, input, None, own);
        let update = tx.update(&wire);
        let mut bytes = Vec::new();
        update.write(&mut bytes);
        let update = Update::read(&mut Reader::new(&bytes)).expect("decodes");
        let received = rx.receive(&update).expect("applies").clone();
        tx.ack(update.seq);
        let mut island = runtime.world.get_mut(remote).expect("remote island");
        drive(&mut island, &received, own, Some(entries));

        // Targets within the quantisation steps; the origin where the player is.
        let (sent, got) = (local, &island.targets);
        let head = (sent.head.zip(got.head)).expect("a head goal both sides");
        assert!(close(head.0.pos, head.1.pos, 1e-3), "{head:?}");
        let rot = head.0.rot.iter().zip(head.1.rot).map(|(a, b)| a * b).sum::<f32>().abs();
        assert!(rot > 0.9999, "{head:?}");
        for (a, b) in sent.feet.iter().zip(&got.feet) {
            let (a, b) = a.zip(*b).expect("feet goals both sides");
            assert!(close(a.pos, b.pos, 1e-3), "{a:?} {b:?}");
        }
        assert!((sent.look - got.look).abs() < 1e-3);
        assert!((sent.aside - got.aside).abs() < 1e-3);
        let origin = runtime.islands()[0].origin;
        let island = runtime
            .world
            .get::<civbb_client::island::Island>(remote)
            .expect("remote island");
        assert!(
            close(island.origin.pos, origin.pos, 1e-3),
            "{:?} {:?}",
            island.origin,
            origin
        );
        assert!((island.origin.scale - origin.scale).abs() < 1e-3);
        // Platform values and the synced toggle.
        let param = |p: Platform| controller.state.find(p.name()).map(|i| island.params()[i as usize]);
        assert_eq!(
            (param(Platform::GestureLeft), param(Platform::GestureRight)),
            (Some(2.0), Some(5.0))
        );
        assert_eq!(param(Platform::Grounded), Some(1.0));
        assert_eq!(island.params()[toggle], on, "frame {frame}");
    }
}

/// What passes the node, which doesn't know the avatar, is held to it where it is shown (#200): nobody is a giant or reaches
/// further than their avatar.
#[test]
fn a_remote_island_is_no_larger_and_reaches_no_further_than_its_avatar_can() {
    let package = lean();
    let shown = |pose: &wire::Pose, own: f32| {
        let mut runtime = walking(&package);
        let remote = runtime.spawn_package(&package, 1, false, Origin::IDENTITY);
        let mut island = runtime.world.get_mut::<Island>(remote).expect("remote island");
        drive(&mut island, pose, own, None);
        (island.origin.scale * own, island.targets)
    };
    let sent = |eye_height: u16, at: [f32; 3]| {
        let mut p = wire::Pose::default();
        p.platform.eye_height = eye_height;
        let goal = wire::Goal {
            pos: wire::Point::from_metres(at),
            ..wire::Goal::default()
        };
        p.goals = [Some(goal); 7];
        p.bends = [Some(goal.pos); 4];
        p
    };
    // The avatar's own eye height, the one sent and the one shown.
    for (own, eye, seen) in [
        (1.5, 1500, 1.5),
        (1.5, 65_000, EYE_MAX),
        (1.5, 1, EYE_MIN),
        // One that is out of the range by itself may stay as it is.
        (8.0, 8000, 8.0),
        (0.1, 100, 0.1),
    ] {
        let (got, _) = shown(&sent(eye, [0.0; 3]), own);
        assert!((got - seen).abs() < 1e-3, "{own} {eye}: {got}");
    }
    // The same hand, 3 m away: past a small avatar's reach, but not past a large one's.
    let far = [0.0, 1.8, 2.4];
    let (_, large) = shown(&sent(1500, far), 1.5);
    let (_, small) = shown(&sent(300, far), 0.3);
    for (targets, at) in [(large, far), (small, [0.0, 0.54, 0.72])] {
        let goals = [targets.head, targets.hips, targets.chest].into_iter();
        let goals = goals
            .chain(targets.hands)
            .chain(targets.feet)
            .map(|g| g.expect("a goal").pos);
        let bends = targets
            .elbows
            .into_iter()
            .chain(targets.knees)
            .map(|p| p.expect("a point"));
        let all: Vec<_> = goals.chain(bends).collect();
        assert_eq!(all.len(), 11);
        assert!(all.iter().all(|&p| close(p, at, 2e-3)), "{all:?}");
    }
}

pub(crate) fn node(rt: &tokio::runtime::Runtime) -> Node {
    rt.block_on(async {
        Node::start(Config {
            listen: "127.0.0.1:0".parse().expect("address"),
            instances: vec![InstanceId(1)],
            max_players: 80,
            flight: false,
            ..Config::default()
        })
    })
    .expect("node starts")
}

/// A walking networked runtime that shows remote players with `known` and the placeholder for the rest.
pub(crate) fn online(node: &Node, package: &Handle, known: &[&Handle]) -> Runtime {
    let mut library = Library::new(
        Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new()),
        None,
    );
    for p in known {
        library.add(p);
    }
    online_with(node, package, library)
}

/// The same, finding their avatars in `library`.
pub(crate) fn online_with(node: &Node, package: &Handle, library: Library) -> Runtime {
    let mut runtime = walking(package);
    let link = Link::connect(Connect {
        addr: node.addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    })
    .expect("network thread");
    runtime.add_network(link);
    runtime.add_remotes(library);
    let net = runtime.world.resource::<Network>();
    net.set_avatar(package.content.expect("a named package"));
    runtime
}

pub(crate) fn remotes(runtime: &mut Runtime) -> Vec<(RemotePlayer, Origin)> {
    let mut q = runtime.world.query::<(&RemotePlayer, &civbb_client::island::Island)>();
    q.iter(&runtime.world).map(|(r, i)| (*r, i.origin)).collect()
}

#[test]
fn two_networked_players_see_each_other_walk_and_leave() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let package = lean();
    let id = package.content.expect("named");
    let mut a = online(&node, &package, &[&package]);
    let mut b = online(&node, &package, &[&package]);
    // Until both show the other's avatar and B walked a metre where A sees it. Stepped by the wall clock, which the
    // playback delay runs on: at 2 m/s, half a metre is 250 ms behind.
    let start = Instant::now();
    let mut last = start;
    loop {
        assert!(start.elapsed() < WAIT, "{:?} {:?}", remotes(&mut a), remotes(&mut b));
        std::thread::sleep(Duration::from_millis(5));
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        a.step(dt);
        b.step(dt);
        let (ra, rb) = (remotes(&mut a), remotes(&mut b));
        let walked = b.islands()[0].origin.pos;
        if let ([(seen_b, at)], [(seen_a, _)]) = (&ra[..], &rb[..])
            && seen_b.avatar == Some(id)
            && seen_a.avatar == Some(id)
            && walked[2] > 1.0
            && at.pos[2] > 1.0
            && (at.pos[2] - walked[2]).abs() < 0.5
        {
            break;
        }
    }
    let Status::Joined(pb) = b.world.resource::<Network>().status.clone() else {
        panic!("B joined")
    };
    assert_eq!(remotes(&mut a)[0].0.player, pb);

    // A third player whose avatar this client does not know shows the placeholder.
    let other = Package::named(
        civbb_corpus::generate(&civbb_corpus::bloated()),
        Vec::new(),
        Some(AvatarId([9; 32])),
    );
    let mut c = online(&node, &other, &[]);
    let start = Instant::now();
    while remotes(&mut c).len() < 2 || remotes(&mut c).iter().any(|(r, _)| r.avatar.is_some()) {
        assert!(start.elapsed() < WAIT, "{:?}", remotes(&mut c));
        for r in [&mut a, &mut b, &mut c] {
            r.step(DT);
        }
    }

    // B leaves: A despawns its island.
    drop(b);
    let start = Instant::now();
    while remotes(&mut a).iter().any(|(r, _)| r.player == pb) {
        assert!(start.elapsed() < WAIT, "B's island despawned in time");
        a.step(DT);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A decoder that panics on someone's avatar (as in #64, #67 and #153) costs that avatar, not the client: its player is
/// shown with the placeholder.
#[test]
fn a_panic_while_loading_someones_avatar_ends_only_that_load() {
    let load = || package::spawn(|| panic!("the decoder cannot take this texture"));
    assert!(bevy_tasks::block_on(load()).is_err());

    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let package = lean();
    let tried = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&tried);
    let loader = move |_| {
        seen.store(true, Ordering::Relaxed);
        Some(load())
    };
    let placeholder = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut a = online_with(&node, &package, Library::new(placeholder, Some(Box::new(loader))));
    let mut b = online(&node, &package, &[]);
    let start = Instant::now();
    // The load is asked for with the first pose and has long ended half a second later.
    let mut left = 100;
    while left > 0 {
        assert!(start.elapsed() < WAIT, "{:?}", remotes(&mut a));
        std::thread::sleep(Duration::from_millis(5));
        a.step(DT);
        b.step(DT);
        left -= i32::from(tried.load(Ordering::Relaxed));
    }
    let shown: Vec<_> = remotes(&mut a).iter().map(|(r, _)| r.avatar).collect();
    assert_eq!(shown, [None], "the placeholder");
}

/// An avatar nobody wears any more is freed after a while (#249), one whose wearer left while it loaded too; whoever comes
/// back before that costs no new load.
#[test]
fn an_avatar_nobody_wears_is_freed() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let mine = lean();
    let theirs = |id| {
        let avatar = civbb_corpus::generate(&civbb_corpus::lean());
        Package::named(avatar, Vec::new(), Some(AvatarId([id; 32])))
    };
    let loads = Arc::new(AtomicUsize::new(0));
    let loaded: Arc<Mutex<Vec<Weak<Package>>>> = Arc::default();
    let (count, keep) = (Arc::clone(&loads), Arc::clone(&loaded));
    let loader = move |id: AvatarId| {
        count.fetch_add(1, Ordering::Relaxed);
        let keep = Arc::clone(&keep);
        Some(package::spawn(move || {
            if id.0[0] == 8 {
                std::thread::sleep(Duration::from_millis(500));
            }
            let p = theirs(id.0[0]);
            keep.lock().expect("whole").push(Arc::downgrade(&p));
            Ok(p)
        }))
    };
    let mut library = Library::new(lean(), Some(Box::new(loader)));
    library.keep = Duration::from_secs(1);
    let mut a = online_with(&node, &mine, library);
    let until = |a: &mut Runtime, mut b: Option<&mut Runtime>, done: &dyn Fn(&mut Runtime) -> bool| {
        let start = Instant::now();
        while !done(a) {
            assert!(start.elapsed() < WAIT, "{:?}", remotes(a));
            a.step(DT);
            b.iter_mut().for_each(|b| _ = b.step(DT));
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let shows = |id| move |a: &mut Runtime| matches!(&remotes(a)[..], [(r, _)] if r.avatar == Some(AvatarId([id; 32])));
    let alone = |a: &mut Runtime| remotes(a).is_empty();
    let freed = |_: &mut Runtime| {
        let loaded = loaded.lock().expect("whole");
        !loaded.is_empty() && loaded.iter().all(|p| p.strong_count() == 0)
    };
    // Twice in a row, on one load.
    for _ in 0..2 {
        let mut b = online(&node, &theirs(7), &[]);
        until(&mut a, Some(&mut b), &shows(7));
        drop(b);
        until(&mut a, None, &alone);
    }
    assert_eq!((loads.load(Ordering::Relaxed), freed(&mut a)), (1, false));
    until(&mut a, None, &freed);

    // Gone before the avatar is here.
    let mut b = online(&node, &theirs(8), &[]);
    until(&mut a, Some(&mut b), &|_| loads.load(Ordering::Relaxed) == 2);
    drop(b);
    until(&mut a, None, &|_| loaded.lock().expect("whole").len() == 2);
    until(&mut a, None, &freed);
}
