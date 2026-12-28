//! Where joining players start (#218, ADR 0167): ten clients joining the test world through a loopback node one after
//! another, others in the place of those who left, and several at once overlap nowhere; nobody is seen anywhere but in
//! its place; the places are on free ground, enough for a full instance; a headset's room and a seat don't matter. Whoever
//! falls off the world comes back to such a place (#248, ADR 0182). In a world with a spawn the places are around it
//! (#348, ADR 0289).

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
use civbb_client::spawn::{CLEAR, FALL, Start, place};
use civbb_client::station::Station;
use civbb_client::vr::{HeadsetPoses, Vr};
use civbb_core::math::{Pose as Origin, length, sub};
use civbb_format::Role;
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
    apart_around(clients, &world(), [0.0; 3]);
}

fn apart_around(clients: &[Runtime], world: &WorldMesh, middle: Vec3) {
    for (i, r) in clients.iter().enumerate() {
        let p = player(r);
        assert!(p.grounded && p.pos[1].abs() < 0.02, "{p:?}");
        assert!(world.fits(p.pos, HEIGHT, 1.0), "{:?}", p.pos);
        let (f, from) = (p.forward(), sub(p.pos, middle));
        let d = from[0].hypot(from[2]);
        assert!(length([from[0] + f[0] * d, 0.0, from[2] + f[2] * d]) < 0.05, "{p:?}");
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
    let (want, yaw) = place(&world(), None, PlayerId(0), &[], 1.0).expect("a place");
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
            let (pos, _) =
                place(&world, None, PlayerId(65_530u16.wrapping_add(i * step)), &taken, 1.0).expect("a place");
            assert!(world.fits(pos, HEIGHT, 1.0) && pos[1].abs() < 0.02, "{pos:?}");
            assert!(taken.iter().all(|&t| length(sub(t, pos)) >= CLEAR), "{pos:?}");
            taken.push(pos);
        }
    }
    // Someone who went to stand in a place keeps it; a bigger player gets more room.
    let (first, _) = place(&world, None, PlayerId(3), &[], 1.0).expect("a place");
    let (other, _) = place(&world, None, PlayerId(3), &[first], 2.0).expect("a place");
    assert!(length(sub(first, other)) >= 2.0 * CLEAR, "{first:?} {other:?}");
    // No ground, no place.
    assert_eq!(place(&WorldMesh::default(), None, PlayerId(0), &[], 1.0), None);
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
    let (want, yaw) = place(&world(), None, PlayerId(0), &[], 1.0).expect("a place");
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

/// The spawn of [`spawning`]: away from the origin and turned.
const SPAWN: Vec3 = [8.0, 0.0, -6.0];
const TURNED: f32 = 2.0;

/// The test world with a spawn at [`SPAWN`].
fn spawning() -> Handle {
    let mut document = civbb_corpus::world();
    let mut node = document.hierarchy.nodes[0].clone();
    (node.name, node.parent) = ("Start".into(), Some(0));
    node.rest.translation = SPAWN;
    let (s, c) = (TURNED / 2.0).sin_cos();
    node.rest.rotation = [0.0, s, 0.0, c];
    let index = document.hierarchy.nodes.len() as u32;
    document.hierarchy.nodes.push(node);
    let Role::World(role) = &mut document.role else {
        panic!("a world");
    };
    role.spawn = Some(index);
    Package::new(document, Vec::new())
}

/// A player in `world`, its avatar shown, with no network.
fn visitor(world: &Handle, package: &Handle) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_world(world);
    runtime.add_player();
    let e = runtime.spawn_package(package, 0, true, Origin::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime
}

#[test]
fn who_joins_a_world_with_a_spawn_stands_around_it() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = node(&rt);
    let (world, package) = (spawning(), lean());
    let mut clients = [(); 2].map(|()| {
        let mut r = visitor(&world, &package);
        r.add_network(link(&node));
        r
    });
    settle(&mut clients);
    let mesh = WorldMesh::from_document(&world.avatar, Origin::IDENTITY);
    apart_around(&clients, &mesh, SPAWN);
    for p in clients.iter().map(player) {
        assert!((length(sub(p.pos, SPAWN)) - 2.0).abs() < 0.05, "{p:?}");
    }
}

#[test]
fn a_player_alone_starts_at_the_spawn_and_falls_back_near_it() {
    let (world, package) = (spawning(), lean());
    let start = Start::of(&world.avatar).0.expect("a spawn");
    assert!(length(sub(start.0, SPAWN)) < 1e-5 && (start.1 - TURNED).abs() < 1e-5);
    let mut runtime = visitor(&world, &package);
    let p = player(&runtime);
    assert!(p.pos == start.0 && p.yaw == start.1, "{p:?}");
    runtime.step(DT);
    assert!(
        length(sub(player(&runtime).pos, SPAWN)) < 0.02,
        "{:?}",
        player(&runtime)
    );
    // A player who is in the world stays where it is.
    runtime.world.resource_mut::<Player>().pos = [1.0, 0.0, 1.0];
    runtime.add_player();
    assert_eq!(player(&runtime).pos, [1.0, 0.0, 1.0]);

    let mut runtime = visitor(&world, &package);
    runtime.world.resource_mut::<Player>().pos = [15.5, 0.0, -10.0];
    for _ in 0..(3.0 / DT) as u32 {
        runtime.step(DT);
    }
    let mesh = WorldMesh::from_document(&world.avatar, Origin::IDENTITY);
    let (want, yaw) = place(&mesh, Some(start), PlayerId(0), &[], 1.0).expect("a place");
    let p = player(&runtime);
    assert!(length(sub(p.pos, want)) < 0.02 && p.grounded && p.yaw == yaw, "{p:?}");
    assert!((length(sub(p.pos, SPAWN)) - 2.0).abs() < 0.05, "{p:?}");
}

/// A wall 3 m high on the ground from `a` to `b`.
fn wall(mesh: &mut WorldMesh, a: [f32; 2], b: [f32; 2]) {
    let at = |p: [f32; 2], y| [p[0], y, p[1]];
    mesh.add([
        [at(a, 0.0), at(b, 0.0), at(b, 3.0)],
        [at(a, 0.0), at(b, 3.0), at(a, 3.0)],
    ]);
}

#[test]
fn a_wall_rules_a_place_out_and_without_any_the_spawn_itself_is_the_place() {
    let start = Some(([3.0, 0.0, 4.0], 0.0));
    let you = PlayerId(0);
    // Player 0's first place is 2 m before the spawn, towards -Z.
    let mut mesh = WorldMesh::plane();
    let (first, _) = place(&mesh, start, you, &[], 1.0).expect("a place");
    assert!(length(sub(first, [3.0, 0.0, 2.0])) < 0.02, "{first:?}");
    wall(&mut mesh, [2.5, 3.0], [3.5, 3.0]);
    let (next, _) = place(&mesh, start, you, &[], 1.0).expect("a place");
    assert!(length(sub(next, first)) > 1.0, "{next:?}");
    // Without a spawn a wall parts nobody.
    let (open, _) = place(&WorldMesh::plane(), None, you, &[], 1.0).expect("a place");
    let mut walled = WorldMesh::plane();
    wall(&mut walled, [-0.5, -1.0], [0.5, -1.0]);
    assert_eq!(place(&walled, None, you, &[], 1.0).map(|p| p.0), Some(open));

    // A room 2 m on a side.
    let mut room = WorldMesh::plane();
    let corners = [[2.0, 3.0], [4.0, 3.0], [4.0, 5.0], [2.0, 5.0]];
    for i in 0..4 {
        wall(&mut room, corners[i], corners[(i + 1) % 4]);
    }
    assert_eq!(place(&room, start, you, &[], 1.0), start);
    assert_eq!(place(&room, start, you, &[[3.0, 0.0, 4.0]], 1.0), start);
}
