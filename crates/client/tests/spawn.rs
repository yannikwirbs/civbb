//! Where joining players start (#218, ADR 0167): ten clients joining the test world through a loopback node one after
//! another, others in the place of those who left, and several at once overlap nowhere; nobody is seen anywhere but in
//! its place; the places are on free ground, enough for a full instance; a headset's room and a seat don't matter. Whoever
//! falls off the world comes back to such a place (#248, ADR 0182).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use bevy_ecs::prelude::With;
use civbb_client::controller::{HEIGHT, WorldMesh};
use civbb_client::frame::Runtime;
use civbb_client::island::Island;
use civbb_client::net::remote::{Library, RemotePlayer};
use civbb_client::net::{Connect, Event, Link, Network, Status};
use civbb_client::package::{Handle, Package};
use civbb_client::player::{Input, Player};
use civbb_client::spawn::{CLEAR, FALL, place};
use civbb_client::station::Station;
use civbb_client::vr::{HeadsetPoses, Vr};
use civbb_core::math::{Pose as Origin, length, sub};
use civbb_format::math::Vec3;
use civbb_node::{Config, Node};
use civbb_protocol::{InstanceId, PlayerId};
use civbb_xr::xr::Posef;

const DT: f32 = 1.0 / 90.0;
const WAIT: Duration = Duration::from_secs(20);

fn world() -> WorldMesh {
    WorldMesh::from_document(&civbb_corpus::world(), Origin::IDENTITY)
}

fn lean() -> Handle {
    Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new())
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

fn link(node: &Node) -> Link {
    Link::connect(Connect {
        addr: node.addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    })
    .expect("network thread")
}

/// A client in the test world, its avatar shown.
fn client(node: &Node, package: &Handle) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.world.insert_resource(world());
    runtime.add_player();
    let e = runtime.spawn_package(package, 0, true, Origin::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.add_network(link(node));
    runtime
}

fn player(r: &Runtime) -> Player {
    *r.world.resource::<Player>()
}

fn sends(r: &Runtime) -> bool {
    r.world.resource::<Network>().sent > 0
}

/// Steps every client until all have their place and sent a pose from it.
fn settle(clients: &mut [Runtime]) {
    let start = Instant::now();
    while !clients.iter().all(sends) {
        assert!(start.elapsed() < WAIT, "placed in time");
        for r in &mut *clients {
            r.step(DT);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Fails unless everyone is on free ground, facing the middle, and clear of the others.
fn apart(clients: &[Runtime]) {
    let world = world();
    for (i, r) in clients.iter().enumerate() {
        let p = player(r);
        assert!(p.grounded && p.pos[1].abs() < 0.02, "{p:?}");
        assert!(world.fits(p.pos, HEIGHT, 1.0), "{:?}", p.pos);
        let (f, d) = (p.forward(), p.pos[0].hypot(p.pos[2]));
        assert!(length([p.pos[0] + f[0] * d, 0.0, p.pos[2] + f[2] * d]) < 0.05, "{p:?}");
        for q in clients[..i].iter().map(player) {
            assert!(length(sub(p.pos, q.pos)) >= CLEAR, "{:?} and {:?}", p.pos, q.pos);
        }
    }
}

#[test]
fn clients_joining_one_after_another_or_at_once_overlap_nowhere() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let package = lean();
    let mut observer = link(&node);
    let mut clients: Vec<Runtime> = Vec::new();
    for _ in 0..10 {
        clients.push(client(&node, &package));
        settle(&mut clients);
    }
    apart(&clients);

    // Some leave and others come, twice; then four at once, who don't know each other's places.
    for _ in 0..2 {
        clients.drain(3..6);
        for _ in 0..3 {
            clients.push(client(&node, &package));
            settle(&mut clients);
        }
        apart(&clients);
    }
    clients.extend((0..4).map(|_| client(&node, &package)));
    settle(&mut clients);
    apart(&clients);

    // Every pose anyone sent was from its place: nobody was at the origin or on the way.
    let start = Instant::now();
    let mut seen: BTreeMap<PlayerId, Vec3> = BTreeMap::new();
    let at: BTreeMap<PlayerId, Vec3> = (clients.iter())
        .map(|r| match r.world.resource::<Network>().status {
            Status::Joined(you) => (you, player(r).pos),
            ref other => panic!("{other:?}"),
        })
        .collect();
    while !at.keys().all(|p| seen.contains_key(p)) {
        assert!(start.elapsed() < WAIT, "{} of {} seen", seen.len(), at.len());
        while let Some(e) = observer.poll() {
            if let Event::Pose { player, pose, .. } = e {
                let root = pose.root_metres();
                let first = *seen.entry(player).or_insert(root);
                assert!(length(sub(first, root)) < 0.02, "{player:?} from {first:?} to {root:?}");
            }
        }
        // The observer's queue may have been full when the last ones sent their first.
        for r in &mut clients {
            r.step(DT);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    for (p, pos) in &at {
        assert!(length(sub(seen[p], *pos)) < 0.02, "{p:?}: {:?} and {pos:?}", seen[p]);
    }
}

#[test]
fn a_player_without_a_pose_is_not_shown() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let package = lean();
    // Joined, its avatar still loading.
    let mut loading = link(&node);
    let start = Instant::now();
    while !matches!(loading.poll(), Some(Event::Joined { .. })) {
        assert!(start.elapsed() < WAIT, "joined in time");
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut clients = [client(&node, &package)];
    clients[0].add_remotes(Library::new(package.clone(), None));
    settle(&mut clients);
    let world = &mut clients[0].world;
    assert_eq!(world.resource::<Network>().players.len(), 1);
    assert_eq!(world.query::<&RemotePlayer>().iter(world).count(), 0);
}

/// Where the only player of a new instance is once placed, after `before` did something with its runtime.
fn alone(package: &Handle, before: impl FnOnce(&mut Runtime)) -> Player {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let mut clients = [client(&node, package)];
    before(&mut clients[0]);
    settle(&mut clients);
    player(&clients[0])
}

#[test]
fn walking_a_seat_and_the_headsets_room_before_the_join_do_not_move_the_place() {
    let package = lean();
    let (want, yaw) = place(&world(), PlayerId(0), &[], 1.0).expect("a place");
    let walked = alone(&package, |r| {
        r.world.resource_mut::<Input>().forward = 1.0;
        r.world.resource_mut::<Player>().pos = [5.0, 0.0, -5.0];
        r.world.resource_mut::<Player>().yaw = 2.0;
    });
    let seated = alone(&package, |r| {
        r.world.resource_mut::<Player>().sit(Station {
            seat: civbb_corpus::world::SEAT,
            yaw: 0.0,
            exit: civbb_corpus::world::EXIT,
            seated: true,
        });
    });
    // The headset is found in the frame that places the player, its head a metre and a half off the room's middle.
    let headset = alone(&package, |r| {
        r.add_headset(Vr::default());
        let island = r.world.resource_mut::<Player>().island.take();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(300)
            || !matches!(r.world.resource::<Network>().status, Status::Joined(_))
        {
            assert!(start.elapsed() < WAIT, "joined in time");
            r.step(DT);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!sends(r), "no place without an island");
        r.world.resource_mut::<Player>().island = island;
        let mut head = Posef::IDENTITY;
        (head.position.x, head.position.y, head.position.z) = (1.5, 1.6, 0.0);
        r.world.resource_mut::<HeadsetPoses>().0.head = Some(head);
    });
    assert_eq!(headset.vr, Some(3.0));
    for p in [walked, seated, headset] {
        // A walking player has made one step from it.
        assert!(length(sub(p.pos, want)) < 0.03 && (p.yaw - yaw).abs() < 1e-3, "{p:?}");
        assert!(p.station.is_none(), "{p:?}");
    }
}

#[test]
fn the_test_world_has_free_places_for_a_full_instance_whatever_the_ids() {
    let world = world();
    for step in [0, 1, 10, 37] {
        let mut taken: Vec<Vec3> = Vec::new();
        for i in 0..80 {
            let (pos, _) = place(&world, PlayerId(65_530u16.wrapping_add(i * step)), &taken, 1.0).expect("a place");
            assert!(world.fits(pos, HEIGHT, 1.0) && pos[1].abs() < 0.02, "{pos:?}");
            assert!(taken.iter().all(|&t| length(sub(t, pos)) >= CLEAR), "{pos:?}");
            taken.push(pos);
        }
    }
    // Someone who went to stand in a place keeps it; a bigger player gets more room.
    let (first, _) = place(&world, PlayerId(3), &[], 1.0).expect("a place");
    let (other, _) = place(&world, PlayerId(3), &[first], 2.0).expect("a place");
    assert!(length(sub(first, other)) >= 2.0 * CLEAR, "{first:?} {other:?}");
    // No ground, no place.
    assert_eq!(place(&WorldMesh::default(), PlayerId(0), &[], 1.0), None);
}

/// Steps `clients` by the clock, as their poses' times are, until `done`.
fn play(clients: &mut [Runtime], mut done: impl FnMut(&mut [Runtime]) -> bool) {
    let start = Instant::now();
    let mut last = start;
    while !done(clients) {
        assert!(
            start.elapsed() < WAIT,
            "{:?}",
            clients.iter().map(player).collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(5));
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        clients.iter_mut().for_each(|r| _ = r.step(dt));
    }
}

/// Whoever falls off the world comes back to a free place (ADR 0182, #248); the others see it arrive there, not fly there,
/// and the node takes every pose, whichever way it fell twice in a row.
#[test]
fn whoever_falls_off_the_world_arrives_at_a_free_place() {
    // Alone and offline.
    let package = lean();
    let mut runtime = Runtime::default();
    runtime.world.insert_resource(world());
    runtime.add_player();
    let e = runtime.spawn_package(&package, 0, true, Origin::IDENTITY);
    let edge = [15.5, 0.0, -10.0];
    let mut p = runtime.world.resource_mut::<Player>();
    (p.island, p.pos) = (Some(e), edge);
    let mut lowest = 0.0f32;
    for _ in 0..(3.0 / DT) as u32 {
        runtime.step(DT);
        lowest = lowest.min(player(&runtime).pos[1]);
    }
    let (want, yaw) = place(&world(), PlayerId(0), &[], 1.0).expect("a place");
    let p = player(&runtime);
    assert!(length(sub(p.pos, want)) < 0.02 && p.grounded && p.yaw == yaw, "{p:?}");
    assert!((-FALL - 1.0..=-FALL).contains(&lowest), "{lowest}");

    // Before others.
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let mut clients = [client(&node, &package), client(&node, &package)];
    clients[1].add_remotes(Library::new(package.clone(), None));
    settle(&mut clients);
    for _ in 0..2 {
        clients[0].world.resource_mut::<Player>().pos = edge;
        // Both, or the other one has not heard of the fall yet.
        let (mut fell, mut back) = (false, false);
        play(&mut clients, |clients| {
            let q = &mut clients[1].world;
            let mut q = q.query_filtered::<&Island, With<RemotePlayer>>();
            let Some(seen) = q.iter(&clients[1].world).next().map(|i| i.origin.pos) else {
                return false;
            };
            let at = player(&clients[0]).pos;
            fell |= seen[1] < -5.0;
            back = fell && length(sub(seen, at)) < 0.02;
            let falling = (seen[0] - edge[0]).hypot(seen[2] - edge[2]) < 0.1;
            assert!(!fell || falling || back, "seen at {seen:?} on the way to {at:?}");
            back
        });
        apart(&clients);
    }
    assert_eq!(node.dropped(), Default::default());
}
