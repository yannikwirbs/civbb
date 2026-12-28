//! The desktop player on the frame schedule (ADRs 0106, 0107, 0114): input moves and turns only the player's island and sets
//! its platform values, the camera
//! sits at its viewpoint in first person with its own head shrunk away, the extract step sees the moved island, and
//! floor poses write `civbb/pose` where the avatar has it and flight toggles only where the world allows it (ADR 0119).

use civbb_client::extract::{Camera, Snapshot};
use civbb_client::frame::Runtime;
use civbb_client::package::Package;
use civbb_client::player::{Input, Player, Posture, RUN, View, WALK};
use civbb_client::station::Station;
use civbb_core::math::{Pose, conj, rotate};
use civbb_format::hierarchy::HumanBone;
use civbb_format::state::{Entry, Platform};

const DT: f32 = 1.0 / 60.0;

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
}

#[test]
fn input_moves_the_players_island_and_the_camera_follows() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let viewpoint = package.avatar.avatar().expect("an avatar").viewpoint;
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.extract_to_snapshot();
    let start = [1.0, 0.0, 0.0];
    let at = |pos| Pose { pos, ..Pose::IDENTITY };
    let e = runtime.spawn_package(&package, 0, true, at(start));
    runtime.spawn_package(&package, 1, false, at([3.0, 0.0, 0.0]));
    {
        let mut player = runtime.world.resource_mut::<Player>();
        (player.island, player.pos, player.view) = (Some(e), start, View::First);
    }
    // A quarter turn left, then one second forward: towards +X.
    runtime.world.insert_resource(Input {
        look: [std::f32::consts::FRAC_PI_2, 0.0],
        ..Default::default()
    });
    runtime.step(0.0);
    runtime.world.resource_mut::<Input>().forward = 1.0;
    for _ in 0..60 {
        runtime.step(DT);
    }
    let expected = [1.0 + WALK, 0.0, 0.0];
    let islands = runtime.islands();
    assert!(close(islands[0].origin.pos, expected), "{:?}", islands[0].origin.pos);
    assert_eq!(islands[1].origin, at([3.0, 0.0, 0.0]), "only the player's island moves");
    // First person: the eye at the turned viewpoint, looking along +X.
    let eye = islands[0].origin.point(viewpoint);
    assert!(
        close(eye, [1.0 + WALK + viewpoint[2], viewpoint[1], -viewpoint[0]]),
        "{eye:?}"
    );
    let camera = *runtime.world.resource::<Camera>();
    assert!(
        close(camera.eye, eye) && close(camera.target, [eye[0] + 1.0, eye[1], eye[2]]),
        "{camera:?}"
    );
    let snapshot = runtime.world.resource::<Snapshot>();
    assert!(close(snapshot.islands[0].origin, expected));
    assert_eq!(snapshot.camera, camera);
}

#[test]
fn the_players_animator_gets_its_platform_values_and_others_keep_theirs() {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let declared = [Platform::VelocityZ, Platform::GestureLeft, Platform::Upright];
    let first = avatar.state.entries.len();
    for p in declared {
        avatar.state.entries.push(Entry::new(p.name(), p.kind(), 0.0));
    }
    let package = Package::new(avatar, Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.spawn_package(&package, 1, false, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.insert_resource(Input {
        forward: 1.0,
        run: true,
        gestures: [3, 0],
        crouch: true,
        ..Default::default()
    });
    runtime.step(DT);
    let params =
        |runtime: &mut Runtime, k| runtime.island_mut(k).animator_mut().expect("an animator").params[first..].to_vec();
    let player = params(&mut runtime, 0);
    // Crouching halves the run.
    assert!((player[0] - RUN / 2.0).abs() < 1e-3, "{player:?}");
    assert_eq!(player[1..], [3.0, Posture::Crouching.upright()]);
    // A remote copy stands still at rest.
    assert_eq!(params(&mut runtime, 1), [0.0, 0.0, 1.0]);
}

#[test]
fn first_person_shrinks_the_players_head_to_a_point() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let avatar = &package.avatar;
    let head = (avatar.avatar().and_then(|a| a.humanoid.as_ref()))
        .and_then(|h| h.node(HumanBone::Head))
        .expect("a head");
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.extract_to_snapshot();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.spawn_package(&package, 1, false, Pose::IDENTITY);
    // Each skin joint of each mesh and whether it is the head.
    let joints: Vec<(usize, usize)> = (avatar.meshes.iter().enumerate())
        .flat_map(|(m, mesh)| {
            let skin = mesh.skin.as_ref().map_or(&[][..], |s| &s.joints[..]);
            skin.iter()
                .enumerate()
                .filter(|(_, j)| **j == head)
                .map(move |(k, _)| (m, k))
        })
        .collect();
    assert!(!joints.is_empty(), "a mesh skinned to the head");
    let head_matrix = |runtime: &Runtime, island: usize, (m, k): (usize, usize)| {
        let s = runtime.world.resource::<Snapshot>();
        s.islands[island].joints[m].as_ref().expect("an active mesh")[k]
    };
    for view in [View::First, View::Third, View::First] {
        {
            let mut player = runtime.world.resource_mut::<Player>();
            (player.island, player.view) = (Some(e), view);
        }
        runtime.step(DT);
        let at = runtime.islands()[0].world()[head as usize].pos;
        for &j in &joints {
            let m = head_matrix(&runtime, 0, j);
            let collapsed = m[..12].iter().all(|&x| x == 0.0) && close([m[12], m[13], m[14]], at);
            assert_eq!(collapsed, view == View::First, "{view:?}: {m:?}");
            // Other islands never hide their head.
            assert!(head_matrix(&runtime, 1, j)[..12].iter().any(|&x| x != 0.0));
        }
    }
}

#[test]
fn looking_up_and_down_turns_the_players_head_only() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let head = (package.avatar.avatar().and_then(|a| a.humanoid.as_ref()))
        .and_then(|h| h.node(HumanBone::Head))
        .expect("a head") as usize;
    let mut runtime = Runtime::default();
    runtime.add_player();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.spawn_package(&package, 1, false, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.step(DT);
    let level = |runtime: &Runtime, k: usize| runtime.islands()[k].world()[head].rot;
    let start = [level(&runtime, 0), level(&runtime, 1)];
    for pitch in [0.5_f32, -0.5] {
        let turned = pitch - runtime.world.resource::<Player>().pitch;
        runtime.world.resource_mut::<Input>().look = [0.0, turned];
        runtime.step(DT);
        // The head's forward, measured against its level placement, tilts by the pitch.
        let forward = rotate(level(&runtime, 0), rotate(conj(start[0]), [0.0, 0.0, 1.0]));
        assert!((forward[1] - pitch.sin()).abs() < 1e-3, "{pitch}: {forward:?}");
        assert_eq!(level(&runtime, 1), start[1], "other islands keep their head");
    }
}

#[test]
fn a_scaled_player_sees_from_its_scaled_viewpoint_and_its_bones_scale() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let viewpoint = package.avatar.avatar().expect("an avatar").viewpoint;
    let mut runtime = Runtime::default();
    runtime.add_player();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.spawn_package(&package, 1, false, Pose::IDENTITY);
    {
        let mut player = runtime.world.resource_mut::<Player>();
        (player.island, player.view) = (Some(e), View::First);
    }
    runtime.step(DT);
    let unscaled = runtime.islands()[0].world().to_vec();
    runtime.world.resource_mut::<Input>().resize = Some(2.0);
    runtime.step(DT);
    let player = *runtime.world.resource::<Player>();
    assert_eq!((player.eye_height, player.scale), (Some(2.0 * viewpoint[1]), 2.0));
    let islands = runtime.islands();
    assert_eq!(islands[0].origin.scale, 2.0);
    assert_eq!(islands[1].origin.scale, 1.0, "others keep their scale");
    // Every bone, IK and dynamics included, sits twice as far from the origin.
    for (a, b) in islands[0].world().iter().zip(&unscaled) {
        assert!(close(a.pos, b.pos.map(|x| 2.0 * x)), "{:?} {:?}", a.pos, b.pos);
    }
    let camera = *runtime.world.resource::<Camera>();
    assert!(close(camera.eye, viewpoint.map(|x| 2.0 * x)), "{camera:?}");
}

#[test]
fn using_a_station_seats_the_player_and_jumping_leaves() {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let declared = [Platform::InStation, Platform::Seated];
    let first = avatar.state.entries.len();
    for p in declared {
        avatar.state.entries.push(Entry::new(p.name(), p.kind(), 0.0));
    }
    let package = Package::new(avatar, Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    let station = Station {
        seat: [0.0, 0.0, 1.0],
        yaw: 1.0,
        exit: [0.0, 0.0, 2.0],
        seated: true,
    };
    let far = Station {
        seat: [0.0, 0.0, 9.0],
        ..station
    };
    runtime.world.spawn_batch([station, far]);
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    let params =
        |runtime: &mut Runtime| runtime.island_mut(0).animator_mut().expect("an animator").params[first..].to_vec();
    runtime.world.resource_mut::<Input>().interact = true;
    runtime.step(DT);
    assert_eq!(runtime.islands()[0].origin.pos, station.seat);
    assert_eq!(params(&mut runtime), [1.0, 1.0]);
    // Walking does nothing; jumping gets off at the exit.
    runtime.world.resource_mut::<Input>().forward = 1.0;
    runtime.step(DT);
    assert_eq!(runtime.islands()[0].origin.pos, station.seat);
    runtime.world.resource_mut::<Input>().forward = 0.0;
    runtime.world.resource_mut::<Input>().jump = true;
    runtime.step(DT);
    assert_eq!(runtime.islands()[0].origin.pos, station.exit);
    assert_eq!(params(&mut runtime), [0.0, 0.0]);
    // Out of reach: using does nothing.
    runtime.world.resource_mut::<Player>().pos = [0.0, 0.0, 5.0];
    runtime.world.resource_mut::<Input>().interact = true;
    runtime.step(DT);
    assert_eq!(runtime.world.resource::<Player>().station, None);
}

#[test]
fn floor_poses_write_the_pose_entry_only_on_avatars_that_have_it() {
    use civbb_anim::defaults::POSE;
    use civbb_client::player::FloorPose;
    let plain = civbb_corpus::generate(&civbb_corpus::lean());
    let mut posing = plain.clone();
    posing
        .state
        .entries
        .push(Entry::new(POSE, civbb_format::state::EntryKind::Int, 0.0));
    for (avatar, poses) in [(posing, true), (plain, false)] {
        let entry = avatar.state.find(POSE);
        let package = Package::new(avatar, Vec::new());
        let mut runtime = Runtime::default();
        runtime.add_player();
        let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
        runtime.world.resource_mut::<Player>().island = Some(e);
        for want in [Some(FloorPose::Sitting), Some(FloorPose::Lying)] {
            runtime.world.resource_mut::<Input>().pose = true;
            runtime.step(DT);
            let player = runtime.world.resource::<Player>().floor_pose;
            assert_eq!(player, want.filter(|_| poses));
            if let Some(entry) = entry {
                let value = runtime.island_mut(0).animator_mut().expect("an animator").params[entry as usize];
                assert_eq!(value, FloorPose::value(want));
            }
        }
    }
}

#[test]
fn flight_toggles_only_where_the_world_allows_it() {
    use civbb_client::player::WorldRules;
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    for allowed in [false, true] {
        let mut runtime = Runtime::default();
        runtime.add_player();
        runtime.world.insert_resource(WorldRules {
            flight: allowed,
            ..Default::default()
        });
        let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
        runtime.world.resource_mut::<Player>().island = Some(e);
        runtime.world.resource_mut::<Input>().fly = true;
        runtime.step(DT);
        assert_eq!(runtime.world.resource::<Player>().flying, allowed);
        // A world that stops allowing it brings the player down.
        runtime.world.insert_resource(WorldRules {
            flight: false,
            ..Default::default()
        });
        runtime.step(DT);
        assert!(!runtime.world.resource::<Player>().flying);
    }
}

/// Taking a seat ends the floor pose and flight, and neither starts in one (#248).
#[test]
fn a_seat_ends_the_floor_pose_and_flight() {
    use civbb_anim::defaults::POSE;
    use civbb_client::player::WorldRules;
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    (avatar.state.entries).push(Entry::new(POSE, civbb_format::state::EntryKind::Int, 0.0));
    let entry = avatar.state.find(POSE).expect("declared") as usize;
    let package = Package::new(avatar, Vec::new());
    for fly in [false, true] {
        let mut runtime = Runtime::default();
        runtime.add_player();
        runtime.world.insert_resource(WorldRules {
            flight: true,
            ..Default::default()
        });
        runtime.world.spawn(Station {
            seat: [0.5, 0.4, 0.5],
            yaw: 0.0,
            exit: [0.5, 0.0, 1.5],
            seated: true,
        });
        let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
        runtime.world.resource_mut::<Player>().island = Some(e);
        let ask = |runtime: &mut Runtime| {
            let mut input = runtime.world.resource_mut::<Input>();
            (input.pose, input.fly) = (!fly, fly);
        };
        let state = |runtime: &Runtime| {
            let p = runtime.world.resource::<Player>();
            (p.station.is_some(), p.floor_pose.is_some(), p.flying)
        };
        ask(&mut runtime);
        runtime.step(DT);
        assert_eq!(state(&runtime), (false, !fly, fly));
        runtime.world.resource_mut::<Input>().interact = true;
        runtime.step(DT);
        assert_eq!(state(&runtime), (true, false, false));
        assert_eq!(runtime.islands()[0].params()[entry], 0.0);
        ask(&mut runtime);
        runtime.step(DT);
        assert_eq!(state(&runtime), (true, false, false));
        runtime.world.resource_mut::<Input>().jump = true;
        runtime.step(DT);
        assert_eq!(state(&runtime), (false, false, false));
    }
}

/// Bigger stops where the room ends (#248): the player stays between floor and ceiling, beside a wall it is pushed off, and
/// in a seat it grows only as far as it can get up.
#[test]
fn growing_stops_under_a_ceiling_but_not_at_a_wall() {
    use civbb_client::controller::{HEIGHT, RADIUS, WorldMesh};
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut room = WorldMesh::plane();
    let [a, b] = [room.triangles[0], room.triangles[1]];
    let high = |[x, _, z]: [f32; 3]| [x, 2.5, z];
    room.triangles.extend([a.map(high), b.map(high)]);
    let mut walled = WorldMesh::plane();
    // The plane turned upright: a wall along z at x 0.
    let upright = |[x, _, z]: [f32; 3]| [0.0, x, z];
    walled.triangles.extend([a.map(upright), b.map(upright)]);
    for (world, seated, most) in [(room.clone(), false, 2.5), (room, true, 2.5), (walled, false, 100.0)] {
        let mut runtime = Runtime::default();
        runtime.world.insert_resource(world);
        runtime.add_player();
        let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
        let mut player = runtime.world.resource_mut::<Player>();
        (player.island, player.pos) = (Some(e), [RADIUS, 0.0, 0.0]);
        if seated {
            player.sit(Station {
                seat: [1.0, 0.4, 0.0],
                yaw: 0.0,
                exit: [2.0, 0.0, 0.0],
                seated: true,
            });
        }
        for _ in 0..12 {
            runtime.world.resource_mut::<Input>().resize = Some(1.1);
            for _ in 0..10 {
                runtime.step(DT);
            }
        }
        if seated {
            runtime.world.resource_mut::<Input>().jump = true;
            (0..10).for_each(|_| _ = runtime.step(DT));
        }
        let p = *runtime.world.resource::<Player>();
        let tall = HEIGHT * p.scale;
        assert!(
            p.grounded && p.pos[1].abs() < 0.02 && tall < most,
            "{tall} m high at {:?}",
            p.pos
        );
        assert!(tall > 0.9 * most.min(HEIGHT * 1.1f32.powi(12)), "{tall} m high");
        let eyes = package.avatar.avatar().expect("an avatar").viewpoint[1] * p.scale;
        assert!((p.eye_height.expect("chosen") - eyes).abs() < 1e-3);
        // Smaller always goes.
        runtime.world.resource_mut::<Input>().resize = Some(1.0 / 1.1);
        runtime.step(DT);
        assert!(runtime.world.resource::<Player>().scale < p.scale);
    }
}

/// The lean avatar as a humanoid with the built-in layers, which has a sit pose.
fn sitter() -> civbb_client::package::Handle {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let hierarchy = avatar.hierarchy.clone();
    let humanoid = avatar
        .avatar_mut()
        .and_then(|a| a.humanoid.as_mut())
        .expect("a humanoid");
    humanoid.muscle_frames = civbb_anim::frames::derive(&hierarchy, humanoid);
    assert!(civbb_anim::defaults::apply(&mut avatar));
    Package::new(avatar, Vec::new())
}

/// An avatar of any size sits with its hips a pad above the seat, and stays there when its size changes (ADR 0271).
#[test]
fn a_seat_fits_every_size() {
    use civbb_client::station::PAD;
    let package = sitter();
    let own = package.avatar.avatar().expect("an avatar").viewpoint[1];
    let fitted = civbb_anim::defaults::sitting(&package.avatar).expect("a humanoid");
    let humanoid = package
        .avatar
        .avatar()
        .and_then(|a| a.humanoid.as_ref())
        .expect("a humanoid");
    let hips = humanoid.node(HumanBone::Hips).expect("hips") as usize;
    let station = Station {
        seat: [0.0, 0.45, 1.0],
        yaw: 1.0,
        exit: [0.0, 0.0, 2.0],
        seated: true,
    };
    let mut runtime = Runtime::default();
    runtime.add_player();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    let mut player = runtime.world.resource_mut::<Player>();
    player.island = Some(e);
    player.sit(station);
    for size in [1.0, 0.5, 2.0] {
        runtime.world.resource_mut::<Player>().eye_height = Some(own * size);
        (0..90).for_each(|_| _ = runtime.step(DT));
        let above = runtime.islands()[0].world()[hips].pos[1] - station.seat[1];
        let pad = PAD * fitted.rest_hips * size;
        assert!((above - pad).abs() < 0.01 * size, "{above} for {pad} at {size}");
    }
    // A station that doesn't seat has the origin at its point.
    let standing = Station {
        seated: false,
        ..station
    };
    runtime.world.resource_mut::<Player>().sit(standing);
    runtime.step(DT);
    assert_eq!(runtime.islands()[0].origin.pos, station.seat);
}

/// A world holds every avatar to its eye heights and leaves the chosen one as it is (ADR 0271).
#[test]
fn a_worlds_eye_heights_hold_the_avatars_size() {
    use civbb_client::controller::WorldMesh;
    use civbb_client::player::WorldRules;
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let own = package.avatar.avatar().expect("an avatar").viewpoint[1];
    let limited = |limits: [f32; 2], chosen: Option<f32>, mesh: WorldMesh| {
        let mut runtime = Runtime::default();
        runtime.world.insert_resource(mesh);
        runtime.add_player();
        runtime.world.insert_resource(WorldRules {
            eye_heights: Some(limits),
            ..Default::default()
        });
        let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
        let mut player = runtime.world.resource_mut::<Player>();
        (player.island, player.eye_height) = (Some(e), chosen);
        runtime.step(DT);
        runtime
    };
    let player = |runtime: &Runtime| *runtime.world.resource::<Player>();
    let close = |a: f32, b: f32| (a - b).abs() < 1e-5;
    let limits = [own * 1.5, own * 2.0];
    // The avatar's own height is below them and nothing is chosen.
    let mut runtime = limited(limits, None, WorldMesh::plane());
    assert!(close(player(&runtime).scale, 1.5), "{}", player(&runtime).scale);
    assert_eq!(player(&runtime).eye_height, None);
    assert!(close(runtime.islands()[0].origin.scale, 1.5));
    // A chosen height above them stays chosen.
    runtime = limited(limits, Some(own * 3.0), WorldMesh::plane());
    assert!(close(player(&runtime).scale, 2.0));
    assert_eq!(player(&runtime).eye_height, Some(own * 3.0));
    // Resizing starts from the height shown and stays within.
    for (factor, scale) in [(1.0 / 1.1, 2.0 / 1.1), (0.5, 1.5), (4.0, 2.0)] {
        runtime.world.resource_mut::<Input>().resize = Some(factor);
        runtime.step(DT);
        assert!(
            close(player(&runtime).scale, scale),
            "{factor}: {}",
            player(&runtime).scale
        );
        assert!(close(player(&runtime).eye_height.expect("chosen"), own * scale));
    }
    // Limits outside what anyone can be don't count.
    assert!(close(
        player(&limited([10.0, 20.0], None, WorldMesh::plane())).scale,
        1.0
    ));
    // Where there is no room to grow, the player stays as it was.
    let mut low = WorldMesh::plane();
    let [a, b] = [low.triangles[0], low.triangles[1]];
    let ceiling = |[x, _, z]: [f32; 3]| [x, 2.0, z];
    low.triangles.extend([a.map(ceiling), b.map(ceiling)]);
    let mut runtime = limited(limits, None, low);
    for _ in 0..10 {
        runtime.step(DT);
        assert_eq!(player(&runtime).scale, 1.0);
    }
}
