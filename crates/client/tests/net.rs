//! The network thread against a loopback node (ADR 0140): synced parameters pack in table order, a walking player's
//! pose reaches another client at 30 Hz with the frame time of the same runtime without a network, a refusal ends the
//! connection and a closed node is tried again while the player keeps running, the avatar a player names and its pose reach a late
//! joiner, and leaving is announced.

use std::time::{Duration, Instant};

use civbb_client::frame::Runtime;
use civbb_client::net::{Connect, Event, Link, Network, Status, pose::pack};
use civbb_client::package::{Handle, Package};
use civbb_client::player::{Input, Player};
use civbb_core::math::Pose as Origin;
use civbb_format::state::{Entry, EntryKind, Range, SyncMode};
use civbb_node::{Config, Node};
use civbb_protocol::pose::Platform;
use civbb_protocol::{AvatarId, InstanceId, PlayerId};

use crate::overload::{stand_in, unless_overloaded};

const DT: f32 = 1.0 / 90.0;
const WAIT: Duration = Duration::from_secs(10);

fn synced(mut e: Entry, range: Option<Range>) -> Entry {
    (e.range, e.sync) = (range, SyncMode::Owner);
    e
}

#[test]
fn synced_parameters_pack_in_table_order_least_significant_bit_first() {
    let entries = [
        synced(Entry::new("on", EntryKind::Bool, 0.0), None),
        synced(
            Entry::new("int", EntryKind::Int, 0.0),
            Some(Range::Int { min: 0, max: 7 }),
        ),
        Entry::new("local", EntryKind::Float, 0.0),
        synced(
            Entry::new("float", EntryKind::Float, 0.0),
            Some(Range::Float {
                min: 0.0,
                max: 1.0,
                bits: 8,
            }),
        ),
    ];
    // 1 in bit 0, 5 in bits 1 to 3, the local entry left out, 127 (0.5 of 254 steps) in bits 4 to 11.
    assert_eq!(pack(&entries, &[1.0, 5.0, 0.3, 0.5]), [0xfb, 0x07]);
    // More than 1,024 bits: cut at 128 bytes.
    let many: Vec<Entry> = (0..40)
        .map(|i| synced(Entry::new(format!("f{i}"), EntryKind::Float, 0.0), None))
        .collect();
    assert_eq!(pack(&many, &[1.0; 40]).len(), 128);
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

fn link(node: &Node, instance: u64) -> Link {
    Link::connect(Connect {
        addr: node.addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: InstanceId(instance).into(),
    })
    .expect("network thread")
}

/// A runtime whose player walks the lean corpus avatar forward.
fn walking(package: &Handle) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_player();
    let e = runtime.spawn_package(package, 0, true, Origin::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<Input>().forward = 1.0;
    runtime
}

fn status(runtime: &Runtime) -> Status {
    runtime.world.resource::<Network>().status.clone()
}

/// The next event of `observer`, polling until `until` matches one; panics after [`WAIT`].
fn wait_for(observer: &mut Link, until: impl Fn(&Event) -> bool) -> Event {
    let start = Instant::now();
    loop {
        if let Some(e) = observer.poll().filter(&until) {
            return e;
        }
        assert!(start.elapsed() < WAIT, "no matching event in time");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

#[test]
fn a_walking_players_pose_reaches_another_client_at_30_hz_without_slowing_frames() {
    unless_overloaded(walk);
}

/// One run of [`a_walking_players_pose_reaches_another_client_at_30_hz_without_slowing_frames`].
fn walk() -> Result<(), String> {
    // It paces the frames, and the node is another PC: poses sent or passed on late and at once count as one.
    stand_in();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .on_thread_start(stand_in)
        .build()
        .expect("tokio");
    let node = node(&rt);
    let mut observer = link(&node, 1);
    let Event::Joined { you: watcher } = wait_for(&mut observer, |e| matches!(e, Event::Joined { .. })) else {
        unreachable!()
    };
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut online = walking(&package);
    let mut offline = walking(&package);
    online.add_network(link(&node, 1));
    let start = Instant::now();
    while !matches!(status(&online), Status::Joined(_)) {
        assert!(start.elapsed() < WAIT, "joined in time: {:?}", status(&online));
        online.step(DT);
    }
    let Status::Joined(player) = status(&online) else {
        unreachable!()
    };
    assert_ne!(player, watcher);
    let Event::PlayerJoined {
        player: joined,
        who,
        avatar: None,
    } = wait_for(&mut observer, |e| matches!(e, Event::PlayerJoined { .. }))
    else {
        panic!("it names no avatar yet");
    };
    assert_eq!(joined, player);

    // The player gets its place and sends from there.
    while online.world.resource::<Network>().sent == 0 {
        assert!(start.elapsed() < WAIT, "placed in time");
        online.step(DT);
        std::thread::sleep(Duration::from_millis(1));
    }
    let place = online.islands()[0].origin.pos;

    // Two seconds at 90 frames per second in real time, both runtimes stepped in turn so they share the noise.
    let (frames, sent) = (180, online.world.resource::<Network>().sent);
    let (mut times, mut received, mut newest) = ([Vec::new(), Vec::new()], 0u32, None);
    let start = Instant::now();
    for k in 1..=frames {
        // In turn which goes first: the first step after the sleep pays for waking the core.
        let mut both = [(0, &mut online), (1, &mut offline)];
        both.rotate_left(k % 2);
        for (r, runtime) in both {
            let t = Instant::now();
            runtime.step(DT);
            times[r].push(t.elapsed().as_secs_f64() * 1e3);
        }
        while let Some(e) = observer.poll() {
            if let Event::Pose { player: from, pose, .. } = e {
                assert_eq!(from, player);
                (received, newest) = (received + 1, Some(pose));
            }
        }
        if let Some(rest) = (start + Duration::from_secs_f32(k as f32 * DT)).checked_duration_since(Instant::now()) {
            std::thread::sleep(rest);
        }
    }
    let seconds = start.elapsed().as_secs_f32();
    let sent = online.world.resource::<Network>().sent - sent;
    let [with, without] = times.map(median);
    eprintln!(
        "{sent} poses sent, {received} received in {seconds:.2} s; frame median {with:.3} ms with the network, {without:.3} ms without"
    );
    assert_eq!(sent, 60, "every third frame of 90 Hz");
    let rate = received as f32 / seconds;
    if !(27.0..=31.0).contains(&rate) {
        return Err(format!("{received} poses in {seconds} s"));
    }
    assert!(with <= without * 1.2 + 0.02, "{with} ms against {without} ms");
    // The newest pose stands where the player walks: within a pose interval's walk (with the queue's).
    let walked = online.islands()[0].origin.pos;
    let newest = newest.expect("a pose");
    let root = newest.root_metres();
    let apart = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).hypot(a[2] - b[2]);
    assert!(
        apart(root, walked) < 0.2 && apart(walked, place) > 3.0,
        "{root:?} against {walked:?}"
    );
    // A grounded desktop player walking forward.
    let p = newest.platform;
    assert!(p.velocity[2] > 0 && p.velocity[0] == 0, "{p:?}");
    assert_eq!((p.flags, p.tracking), (Platform::GROUNDED, 3), "{p:?}");

    // The avatar the player names reaches the others; a late joiner gets it and the standing player's pose from the
    // join snapshot (ADR 0141), with no pose sent since.
    let avatar = AvatarId([7; 32]);
    online.world.resource::<Network>().set_avatar(avatar);
    assert_eq!(
        wait_for(&mut observer, |e| matches!(e, Event::Avatar { .. })),
        Event::Avatar { player, avatar }
    );
    let mut late = link(&node, 1);
    assert_eq!(
        wait_for(
            &mut late,
            |e| matches!(e, Event::PlayerJoined { player: p, .. } if *p == player)
        ),
        Event::PlayerJoined {
            player,
            who,
            avatar: Some(avatar)
        }
    );
    let Event::Pose { pose, .. } = wait_for(
        &mut late,
        |e| matches!(e, Event::Pose { player: p, .. } if *p == player),
    ) else {
        unreachable!()
    };
    assert!(apart(pose.root_metres(), walked) < 0.2, "{pose:?}");

    // Dropping the runtime leaves the instance.
    drop(online);
    assert_eq!(
        wait_for(&mut observer, |e| matches!(e, Event::PlayerLeft(_))),
        Event::PlayerLeft(player)
    );
    drop(late);
    Ok(())
}

#[test]
fn a_refusal_ends_the_connection_and_a_closed_node_is_tried_again_while_the_player_keeps_running() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let ended = |runtime: &mut Runtime| {
        let start = Instant::now();
        loop {
            runtime.step(DT);
            if let Status::Ended(why) | Status::Lost(why) = status(runtime) {
                return why;
            }
            assert!(start.elapsed() < WAIT, "ended in time: {:?}", status(runtime));
            std::thread::sleep(Duration::from_millis(2));
        }
    };

    let mut runtime = walking(&package);
    runtime.add_network(link(&node, 9));
    assert_eq!(ended(&mut runtime), "join refused: the node has no such instance");
    let z = runtime.islands()[0].origin.pos[2];
    runtime.step(DT);
    assert!(runtime.islands()[0].origin.pos[2] > z, "the player walks on");

    let mut runtime = walking(&package);
    runtime.add_network(link(&node, 1));
    let start = Instant::now();
    while !matches!(status(&runtime), Status::Joined(PlayerId(_))) {
        assert!(start.elapsed() < WAIT, "joined in time: {:?}", status(&runtime));
        runtime.step(DT);
    }
    node.close();
    ended(&mut runtime);
    assert!(matches!(status(&runtime), Status::Lost(_)), "{:?}", status(&runtime));
}

/// While no frame runs (the headset is off), the viewer only takes the events: voices go on, whoever leaves meanwhile (#248).
#[test]
fn voices_go_on_while_no_frame_runs() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let mut idle = link(&node, 1);
    wait_for(&mut idle, |e| matches!(e, Event::Joined { .. }));
    // The node forwards voices to those whose place it knows.
    idle.send(civbb_protocol::pose::Pose::default());
    let mut line = idle.voice().expect("a line");
    let mut idle = Network::new(idle);
    let mut others: Vec<Link> = (0..12).map(|_| link(&node, 1)).collect();
    for o in &mut others {
        wait_for(o, |e| matches!(e, Event::Joined { .. }));
    }
    let talker = others[0].voice().expect("a line");
    let (frame, start) = (Duration::from_millis(20), Instant::now());
    // 480 poses a second are more than the queue holds after 2.2 s; somebody leaves after 3 s.
    let mut heard = [0; 5];
    for seq in 0..250u16 {
        idle.receive();
        for (k, o) in others.iter_mut().enumerate() {
            while o.poll().is_some() {}
            if !(usize::from(seq) + k).is_multiple_of(5) {
                let mut pose = civbb_protocol::pose::Pose::default();
                pose.root[0] = i32::from(seq % 50);
                o.send(pose);
            }
        }
        talker.send(seq, talker.server_time(), vec![0x78; 60]);
        if seq == 150 {
            others.pop();
        }
        while line.poll().is_some() {
            heard[usize::from(seq) / 50] += 1;
        }
        std::thread::sleep((start + frame * u32::from(seq + 1)).saturating_duration_since(Instant::now()));
    }
    assert!(heard[4] > 40, "heard per second: {heard:?}");
    assert_eq!(idle.players.len(), 11);
}
