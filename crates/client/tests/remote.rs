//! Remote players (ADR 0141): an island driven from recorded pose messages takes the sender's IK targets, origin,
//! platform values and synced parameters; two networked runtimes each show the other's avatar where it walks,
//! a player without a known avatar shows the placeholder, and leaving despawns the island and, some time later, frees the
//! avatar.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use civbb_client::frame::Runtime;
use civbb_client::net::remote::{Library, RemotePlayer, drive, unpack};
use civbb_client::net::{Connect, Link, Network, Status, pose};
use civbb_client::package::{self, Handle, Package};
use civbb_client::player::{Input, Player};
use civbb_client::tracking::Scripted;
use civbb_core::math::Pose as Origin;
use civbb_format::state::{Entry, EntryKind, Platform, Range, SyncMode};
use civbb_node::{Config, Node};
use civbb_protocol::pose::{Receiver, Sender, Update};
use civbb_protocol::wire::Reader;
use civbb_protocol::{AvatarId, InstanceId};

const DT: f32 = 1.0 / 90.0;
const WAIT: Duration = Duration::from_secs(10);

/// The lean corpus avatar, with the platform entries a Gesture layer reads (ADR 0096).
fn lean() -> Handle {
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

fn node(rt: &tokio::runtime::Runtime) -> Node {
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
fn online(node: &Node, package: &Handle, known: &[&Handle]) -> Runtime {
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
fn online_with(node: &Node, package: &Handle, library: Library) -> Runtime {
    let mut runtime = walking(package);
    let link = Link::connect(Connect {
        addr: node.addr,
        certificate: node.certificate.as_ref().to_vec(),
        instance: InstanceId(1),
    })
    .expect("network thread");
    runtime.add_network(link);
    runtime.add_remotes(library);
    let net = runtime.world.resource::<Network>();
    net.set_avatar(package.content.expect("a named package"));
    runtime
}

fn remotes(runtime: &mut Runtime) -> Vec<(RemotePlayer, Origin)> {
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
