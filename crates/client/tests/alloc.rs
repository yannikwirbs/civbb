//! Island steps and whole frames allocate nothing on the heap after warm-up (design doc §5 "Scheduling rules", #135,
//! #139): a counting global allocator, process-wide, so it has a file of its own; counts are per thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use civbb_anim::ik::{Goal, Targets};
use civbb_audio::clip::Clip;
use civbb_audio::mixer::mixer;
use civbb_client::comfort::Comfort;
use civbb_client::extract::{Camera, Seen, Snapshot};
use civbb_client::frame::{self, Runtime};
use civbb_client::grabs::Grabs;
use civbb_client::hearing::{Devices, Hearing};
use civbb_client::mirror::Mirror;
use civbb_client::nameplates::Nameplates;
use civbb_client::net::remote::Library;
use civbb_client::net::{Connect, Link, Network, Remote};
use civbb_client::package::Handle;
use civbb_client::package::Package;
use civbb_client::player::{Input, Player, View};
use civbb_client::settings::Kept;
use civbb_client::sounds::AvatarSounds;
use civbb_client::toys::Toys;
use civbb_client::{Island, Model};
use civbb_core::math::Pose;
use civbb_format::animator::{Curve, Key, MeshProperty, Target};
use civbb_format::audio::{AudioSource, Rolloff};
use civbb_format::material::{MaterialField, MaterialModel, TextureSlot};
use civbb_protocol::pose as protocol;
use civbb_protocol::thing::Item;
use civbb_protocol::{InstanceId, PlayerId};

/// The system allocator, counting allocations made on the current thread.
struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

// SAFETY: forwards every call unchanged to the system allocator; the count is a const-initialised thread local,
// which never allocates.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: the caller upholds `alloc`'s contract, passed on as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller upholds `dealloc`'s contract, passed on as is.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: the caller upholds `realloc`'s contract, passed on as is.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn allocations() -> u64 {
    ALLOCATIONS.with(Cell::get)
}

#[test]
fn island_steps_do_not_allocate_after_warm_up() {
    for (name, spec) in [("lean", civbb_corpus::lean()), ("bloated", civbb_corpus::bloated())] {
        let avatar = civbb_corpus::generate(&spec);
        let mut island = Island::new(Arc::new(Model::new(&avatar)), 0, true, Pose::IDENTITY);
        // IK with every target set (ADRs 0111, 0112): 10-point goals around a slight crouch, the view pitched.
        let goal = |pos| Goal {
            pos,
            rot: [0.0, 0.0, 0.0, 1.0],
        };
        island.targets = Targets {
            head: Some(goal([0.0, 1.3, 0.1])),
            hands: [Some(goal([0.2, 1.1, 0.3])), Some(goal([-0.2, 1.1, 0.3]))],
            hips: Some(goal([0.0, 0.85, 0.05])),
            chest: Some(goal([0.0, 1.15, 0.1])),
            feet: [Some(goal([0.1, 0.08, 0.1])), Some(goal([-0.1, 0.08, 0.0]))],
            elbows: [Some([0.3, 1.0, 0.0]), Some([-0.3, 1.0, 0.0])],
            knees: [Some([0.1, 0.5, 0.4]), Some([-0.1, 0.5, 0.4])],
            look: 0.4,
            aside: 0.4,
            fingers: [Some([0.0; 20]); 2],
        };
        let mut counters = Default::default();
        let controller = island.model().controller().cloned();
        let entries = controller.as_ref().map_or(0, |c| c.state.entries.len());
        // Warm up, then toggle every parameter so states change and transitions run during the counted frames.
        for _ in 0..10 {
            island.step(1.0 / 90.0, &mut counters);
        }
        let before = allocations();
        for frame in 0..200 {
            if frame % 50 == 25 {
                let a = island.animator_mut().expect("the corpus avatars have animators");
                for p in a.params.iter_mut().take(entries) {
                    *p = 1.0 - *p;
                }
            }
            island.step(1.0 / 90.0, &mut counters);
        }
        assert_eq!(
            allocations() - before,
            0,
            "{name}: heap allocations in 200 island steps"
        );
    }
}

/// The materials of a scrolling texture on both sides of a toon (ADR 0224), into the same buffer every frame.
#[test]
fn animated_materials_do_not_allocate_after_warm_up() {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let material = avatar.meshes[0].submeshes[0].material as usize;
    let MaterialModel::Toon(t) = &mut avatar.materials[material].model else {
        panic!("not a toon");
    };
    t.base_color_tex = Some(TextureSlot {
        texture: 0,
        uv_set: 0,
        scale_offset: [1.0, 1.0, 0.0, 0.0],
        scroll: [0.0; 2],
    });
    t.shade_tex = t.base_color_tex;
    let key = |time: f32| Key {
        time,
        value: time,
        in_tangent: 1.0,
        out_tangent: 1.0,
    };
    for c in &mut avatar.clips {
        (c.length, c.looping) = (1.0, true);
        let property = MeshProperty::Material {
            field: MaterialField::BaseColorTransform,
            component: 2,
            srgb: false,
        };
        let target = Target::Mesh { mesh: 0, property };
        let keys = vec![key(0.0), key(1.0)];
        c.curves.push(Curve { target, keys });
    }
    let mut island = Island::new(Arc::new(Model::new(&avatar)), 0, true, Pose::IDENTITY);
    let (mut counters, mut out) = (Default::default(), Vec::new());
    let mut frame = || {
        island.step(1.0 / 90.0, &mut counters);
        island.materials(&mut out);
        let MaterialModel::Toon(t) = &out[0].model else {
            panic!("not a toon");
        };
        assert_eq!(t.shade_tex, t.base_color_tex);
        t.base_color_tex.map(|s| s.scale_offset[2])
    };
    let first = (0..10).map(|_| frame()).last();
    let before = allocations();
    let moved = (0..50).filter(|_| Some(frame()) != first).count();
    assert_eq!(allocations() - before, 0, "heap allocations in 50 frames");
    assert!(moved > 0, "the texture stands still");
}

#[test]
fn frames_do_not_allocate_after_warm_up() {
    for (name, spec) in [("lean", civbb_corpus::lean()), ("bloated", civbb_corpus::bloated())] {
        let mut avatar = civbb_corpus::generate(&spec);
        civbb_corpus::eyes::add(&mut avatar, false);
        let model = Arc::new(Model::new(&avatar));
        // Close enough that contacts of neighbours touch.
        let mut islands: Vec<Island> = (0..4)
            .map(|id| {
                let origin = Pose {
                    pos: [id as f32 * 0.3, 0.0, 0.0],
                    ..Pose::IDENTITY
                };
                Island::new(Arc::clone(&model), id, id == 0, origin)
            })
            .collect();
        // One worker: the calling thread runs every job, so the thread-local count sees them all.
        let pool = Arc::new(civbb_core::jobs::pool(1, || {}));
        let mut runtime = Runtime::with_workers(Arc::clone(&pool));
        runtime.add_eyes();
        for island in &islands {
            runtime.spawn(Island::new(Arc::clone(&model), island.id, island.local, island.origin));
        }
        let sway = |frame: usize, k: usize, island: &mut Island| {
            island.origin.pos[0] = k as f32 * 0.3 + (frame as f32 * 0.05).sin() * 0.2;
        };
        for _ in 0..10 {
            frame::step_on(&pool, &mut islands, |_, _| true, 1.0 / 90.0);
            runtime.step(1.0 / 90.0);
        }
        let before = allocations();
        for f in 0..200 {
            for (k, island) in islands.iter_mut().enumerate() {
                sway(f, k, island);
            }
            frame::step_on(&pool, &mut islands, |_, _| true, 1.0 / 90.0);
        }
        assert_eq!(allocations() - before, 0, "{name}: heap allocations in 200 frames");
        let before = allocations();
        for f in 0..200 {
            for k in 0..runtime.len() {
                sway(f, k, &mut runtime.island_mut(k));
            }
            runtime.step(1.0 / 90.0);
        }
        assert_eq!(
            allocations() - before,
            0,
            "{name}: heap allocations in 200 runtime frames"
        );
    }
}

/// Picking the sounds of six avatars with six sources each, turned up and down while they play (ADR 0169).
#[test]
fn sounds_do_not_allocate_after_warm_up() {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let source = AudioSource {
        enabled: true,
        node: 0,
        clip: Some(0),
        play_on_active: true,
        looping: true,
        volume: 0.5,
        pitch: 1.0,
        spatial_blend: 1.0,
        rolloff: Rolloff::Logarithmic,
        min_distance: 1.0,
        max_distance: 10.0,
        doppler: 1.0,
    };
    avatar.audio.sources = vec![source; 6];
    let clip = Arc::new(Clip::new(1, 0, 4800, [&[0xf8u8][..]; 5].into_iter()));
    let package = Package::sounding(avatar, Vec::new(), vec![clip], None);
    let mut runtime = Runtime::with_workers(Arc::new(civbb_core::jobs::pool(1, || {})));
    let (control, _mixer) = mixer();
    let (sounds, _band) = AvatarSounds::new(control, 1.0);
    runtime.add_sounds(sounds);
    runtime.extract_to_snapshot();
    for id in 0..6 {
        let pos = [id as f32, 0.0, 0.0];
        runtime.spawn_package(&package, id, false, Pose { pos, ..Pose::IDENTITY });
    }
    for _ in 0..10 {
        runtime.step(1.0 / 90.0);
    }
    let before = allocations();
    for f in 0..200 {
        runtime.world.resource_mut::<AvatarSounds>().volume = (f % 3) as f32 / 2.0;
        runtime.step(1.0 / 90.0);
    }
    assert_eq!(allocations() - before, 0, "heap allocations in 200 frames");
}

/// Six things of the toy box (ADR 0222): the player walks with one in a hand, and the other hand would take the nearest.
#[test]
fn things_do_not_allocate_after_warm_up() {
    let tailed = civbb_corpus::Spec {
        tails: 1,
        tail_bones: 4,
        ..civbb_corpus::lean()
    };
    let package = Package::new(civbb_corpus::generate(&tailed), Vec::new());
    let mut runtime = Runtime::with_workers(Arc::new(civbb_core::jobs::pool(1, || {})));
    runtime.extract_to_snapshot();
    runtime.add_player();
    runtime.add_menu();
    runtime.add_toys(None);
    runtime.world.insert_resource(Toys::offering(vec![Item {
        package: [1; 32],
        name: "Box".into(),
    }]));
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    for _ in 0..6 {
        runtime.world.resource_mut::<Toys>().make(0);
        runtime.step(1.0 / 90.0);
    }
    runtime.step(1.0 / 90.0);
    runtime.world.resource_mut::<Input>().take[1] = true;
    runtime.world.resource_mut::<Input>().forward = 0.1;
    for _ in 0..30 {
        runtime.step(1.0 / 90.0);
    }
    let held = |runtime: &Runtime| {
        let toys = runtime.world.resource::<Toys>();
        assert_eq!(toys.targets().map(|t| t.is_some()), [true, false]);
        let things = toys.things(None).expect("without a node");
        (things
            .all
            .values()
            .filter(|t| matches!(t.spot, civbb_protocol::thing::Spot::Held { .. })))
        .count()
    };
    assert_eq!(held(&runtime), 1);
    let before = allocations();
    for _ in 0..200 {
        runtime.step(1.0 / 90.0);
    }
    assert_eq!(allocations() - before, 0, "heap allocations in 200 frames");
    assert_eq!(held(&runtime), 1);

    // The free hand holds a bone of another player's chain too (ADR 0266).
    runtime.world.resource_mut::<Input>().forward = 0.0;
    // Away from the things that lie there: a hand that would take one takes no bone.
    runtime.world.resource_mut::<Player>().pos[0] += 20.0;
    runtime.step(1.0 / 90.0);
    let feet = runtime.world.resource::<Player>().pos;
    let at = [feet[0], feet[1], feet[2] + 1.0];
    runtime.spawn_package(
        &package,
        (1 << 32) | 5,
        false,
        Pose {
            pos: at,
            ..Pose::IDENTITY
        },
    );
    runtime.step(1.0 / 90.0);
    let chain = &package.avatar.dynamics.chains[0];
    let nodes = &package.avatar.hierarchy.nodes;
    let below = nodes.iter().position(|n| n.parent == Some(chain.root)).expect("a bone");
    let bone = runtime.islands().last().expect("spawned").world()[below].pos;
    let viewpoint = package.avatar.avatar().expect("an avatar").viewpoint;
    let [x, y, z] = [bone[0] - feet[0], bone[1] - feet[1] - viewpoint[1], bone[2] - feet[2]];
    let mut player = runtime.world.resource_mut::<Player>();
    (player.yaw, player.pitch) = (x.atan2(z), y.atan2(x.hypot(z)));
    player.view = View::First;
    runtime.world.resource_mut::<Input>().take[0] = true;
    for _ in 0..60 {
        runtime.step(1.0 / 90.0);
    }
    assert!(runtime.world.resource::<Grabs>().holds(0));
    let before = allocations();
    for _ in 0..200 {
        runtime.step(1.0 / 90.0);
    }
    assert_eq!(
        allocations() - before,
        0,
        "heap allocations in 200 frames with a held chain"
    );
    assert!(runtime.world.resource::<Grabs>().holds(0));
}

/// A hat worn in first person (ADR 0225), before a mirror, which shows both in another way.
#[test]
fn a_worn_thing_does_not_allocate_after_warm_up() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut hat = civbb_corpus::items::unknown();
    if let civbb_format::Role::Item(item) = &mut hat.role {
        item.wear = Some(civbb_format::item::Wear {
            part: civbb_format::item::Part::Head,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            width: 0.1,
        });
    }
    let hat = Package::named(hat, Vec::new(), Some(civbb_protocol::AvatarId([1; 32])));
    let mut runtime = Runtime::with_workers(Arc::new(civbb_core::jobs::pool(1, || {})));
    runtime.extract_to_snapshot();
    runtime.add_player();
    runtime.add_menu();
    runtime.add_toys(None);
    runtime.items_mut().expect("added").add(&hat);
    runtime.world.insert_resource(Toys::offering(vec![Item {
        package: [1; 32],
        name: "Hat".into(),
    }]));
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.world.resource_mut::<Toys>().make(0);
    let frames = |runtime: &mut Runtime, n: usize| (0..n).for_each(|_| _ = runtime.step(1.0 / 90.0));
    frames(&mut runtime, 3);
    runtime.world.resource_mut::<Input>().take[1] = true;
    frames(&mut runtime, 30);
    runtime.world.resource_mut::<Toys>().put_on();
    frames(&mut runtime, 30);
    let worn = |runtime: &Runtime| {
        let toys = runtime.world.resource::<Toys>();
        let things = toys.things(None).expect("without a node");
        let spot = things.all.values().next().expect("one").spot;
        matches!(spot, civbb_protocol::thing::Spot::Worn { .. })
    };
    assert!(worn(&runtime));
    runtime.world.resource_mut::<Player>().view = civbb_client::player::View::First;
    let [center, right, up] = civbb_corpus::world::MIRROR;
    runtime.world.insert_resource(Mirror {
        surface: civbb_render::Surface { center, right, up },
        on: true,
        faced: None,
    });
    runtime.world.resource_mut::<Input>().forward = 0.1;
    frames(&mut runtime, 30);
    let before = allocations();
    frames(&mut runtime, 200);
    assert_eq!(allocations() - before, 0, "heap allocations in 200 frames");
    assert!(worn(&runtime));
    let shown = &runtime.world.resource::<Snapshot>().islands;
    assert_eq!(shown.iter().filter(|s| s.seen == Seen::InMirror).count(), 2);
}

/// Looking for changed settings (ADR 0230), here of an avatar whose parameters are all saved, and with a speaker chosen; dials
/// being turned take memory only when the writer has fetched what they said before.
#[test]
fn noticing_what_is_set_does_not_allocate_after_warm_up() {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::bloated());
    avatar.state.entries.iter_mut().for_each(|e| e.saved = true);
    let package = Package::named(avatar, Vec::new(), Some(civbb_protocol::AvatarId([1; 32])));
    let folder = std::env::temp_dir().join(format!("civbb-alloc-{}", std::process::id()));
    let mut runtime = Runtime::with_workers(Arc::new(civbb_core::jobs::pool(1, || {})));
    runtime.extract_to_snapshot();
    runtime.add_player();
    let (control, _mixer) = mixer();
    runtime.world.insert_resource(Hearing::new(control));
    let mut devices = Devices::listed(None, Default::default);
    let host = if cfg!(windows) { "wasapi" } else { "alsa" };
    devices.choose(Some(civbb_audio::device::Device {
        id: format!("{host}:speakers").parse().expect("an id"),
        name: "speakers".into(),
    }));
    runtime.world.insert_resource(devices);
    runtime.add_kept(Kept::open(folder.clone()));
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    let mut frames = |turn: bool| {
        let before = allocations();
        for f in 0..200 {
            if turn {
                runtime.world.resource_mut::<Comfort>().vignette = (f % 50) as f32 / 50.0;
                runtime.island_mut(0).set_param(0, (f % 2) as f32);
            }
            runtime.step(1.0 / 90.0);
        }
        allocations() - before
    };
    frames(true);
    let turned = frames(true);
    frames(false);
    assert_eq!(frames(false), 0, "heap allocations in 200 frames");
    assert!(
        turned < 50,
        "{turned} heap allocations in 200 frames with dials being turned"
    );
    drop(runtime);
    let _ = std::fs::remove_dir_all(folder);
}

/// Players of a network that stand and walk (#331), with names over them (ADR 0247) and without.
#[test]
fn remote_players_and_their_names_do_not_allocate_after_warm_up() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut runtime = Runtime::with_workers(Arc::new(civbb_core::jobs::pool(1, || {})));
    runtime.extract_to_snapshot();
    runtime.add_player();
    runtime.add_menu();
    let link = Link::connect(Connect {
        addr: "127.0.0.1:9".parse().expect("address"),
        certificate: Vec::new(),
        place: InstanceId(1).into(),
    });
    runtime.add_network(link.expect("network thread"));
    runtime.add_remotes(Library::new(Handle::clone(&package), None));
    runtime.world.init_resource::<Camera>();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    // Without a certificate the link gives up at once, and forgets everybody as it does.
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        runtime.step(1.0 / 90.0);
    }
    for n in 1..=4 {
        let players = &mut runtime.world.resource_mut::<Network>().players;
        players.insert(PlayerId(n), Remote::default());
    }
    // The usual frame's count: the second half of the players walks.
    let mut frames = |on: bool| {
        runtime.world.resource_mut::<Nameplates>().on = on;
        let mut counts: Vec<u64> = (0..200)
            .map(|f| {
                let mut net = runtime.world.resource_mut::<Network>();
                // Sampled now: playback would fling a player on from poses of long ago.
                let now = net.server_time();
                for (&p, remote) in &mut net.players {
                    let z = if p.0 > 2 { (f as f32 * 0.05).sin() } else { 0.0 };
                    let pose = protocol::Pose {
                        root: protocol::Pose::root_from_metres([f32::from(p.0), 0.0, z]),
                        ..protocol::Pose::default()
                    };
                    remote.buffer.push(now, now, Box::new(pose));
                }
                let before = allocations();
                runtime.step(1.0 / 90.0);
                allocations() - before
            })
            .collect();
        let shown = runtime.world.resource::<Snapshot>().overlay.plates.len();
        assert_eq!(shown, if on { 4 } else { 0 });
        counts.sort_unstable();
        counts[counts.len() / 2]
    };
    frames(true);
    assert_eq!(frames(false), 0, "heap allocations in a frame without names");
    assert_eq!(frames(true), 0, "heap allocations in a frame with names");
}
