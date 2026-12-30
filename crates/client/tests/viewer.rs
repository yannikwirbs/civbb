//! The client as it is put together (#258): two viewers without a window join a node, with avatars loaded from packages. Each
//! walks, sees the other walk in its own avatar, and both blink; both hear a third player talk. Whatever `Viewer::new` or
//! `load_avatar` leaves out is missing here. A viewer in the test world flies or not as its document says (ADR 0270). Skips
//! without a graphics device.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use civbb_audio::RATE;
use civbb_audio::opus::{Encoder, FRAME};
use civbb_client::Island;
use civbb_client::controls::Controls;
use civbb_client::frame::Runtime;
use civbb_client::hearing::Hearing;
use civbb_client::net::remote::RemotePlayer;
use civbb_client::net::{Connect, Event, Link, Network};
use civbb_client::package::{self, Module, load_avatar, load_item};
use civbb_client::player::{Input, Player, WorldRules};
use civbb_client::scripts::Scripts;
use civbb_client::view::{Config, run_watched};
use civbb_client::voice::{Talk, Voice};
use civbb_format::hierarchy::HumanBone;
use civbb_format::hierarchy::Node as Placed;
use civbb_format::math::Transform;
use civbb_format::package::{ContentKind, Header, Platform};
use civbb_format::{BlobId, Document, FORMAT_VERSION, Package, Role, SigningKey};
use civbb_node::Node;
use civbb_protocol::pose::Pose;
use civbb_protocol::{AvatarId, InstanceId, PlayerId};
use civbb_script_host::{Limits, MODULE};

/// How long everything may take; about 7 s are enough, as an avatar blinks within 6.
const WAIT: Duration = Duration::from_secs(30);
/// The avatar's walk is a circle, so that nobody leaves the others behind: radians per frame.
const TURN: f32 = 0.01;

/// Writes the lean avatar with eyes that blink and the muscle frames importers derive, called `name`, to `<name>.civpkg` in
/// `dir`, signed by the key in `key` there.
fn write_package(dir: &Path, name: &str) -> PathBuf {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    civbb_corpus::eyes::add(&mut avatar, true);
    avatar.name = name.into();
    let hierarchy = avatar.hierarchy.clone();
    let humanoid = avatar
        .avatar_mut()
        .and_then(|a| a.humanoid.as_mut())
        .expect("a humanoid");
    humanoid.muscle_frames = civbb_anim::frames::derive(&hierarchy, humanoid);
    let header = Header {
        format_version: FORMAT_VERSION,
        compiler: "test".into(),
        kind: ContentKind::Avatar,
        platform: Platform::Desktop,
        root: BlobId([0; 32]),
        cost: None,
    };
    let package = Package {
        header,
        blobs: Default::default(),
    };
    let key = SigningKey::from_bytes(&[3; 32]);
    let path = dir.join(format!("{name}.civpkg"));
    let bytes = package.with_document(&avatar).encode_signed(&key);
    std::fs::write(&path, bytes).expect("the package is written");
    let public: String = (key.verifying_key().as_bytes().iter())
        .map(|b| format!("{b:02x}"))
        .collect();
    std::fs::write(dir.join("key"), public).expect("the key is written");
    path
}

/// What was seen of one avatar so far.
#[derive(Debug, Default)]
struct Seen {
    /// Where it was first, and how far from there it got.
    from: Option<[f32; 3]>,
    way: f32,
    /// How its thigh was turned first, and the furthest it turned from that, in radians.
    thigh: Option<[f32; 4]>,
    swing: f32,
    /// The furthest its lids closed.
    lids: f32,
}

impl Seen {
    fn look(&mut self, island: &Island, thigh: usize) {
        let pos = island.origin.pos;
        let from = *self.from.get_or_insert(pos);
        self.way = self.way.max((pos[0] - from[0]).hypot(pos[2] - from[2]));
        let now = island.locals()[thigh].rotation;
        let was = *self.thigh.get_or_insert(now);
        let dot: f32 = now.iter().zip(was).map(|(a, b)| a * b).sum();
        self.swing = self.swing.max(2.0 * dot.abs().min(1.0).acos());
        let mut weights = Vec::new();
        island.shape_weights(&mut weights);
        // The first of the five shapes of the eyes.
        self.lids = self.lids.max(weights[0][weights[0].len() - 5]);
    }

    /// It walked, on its legs, and blinked.
    fn all(&self) -> bool {
        self.way > 0.5 && self.swing > 0.2 && self.lids > 0.5
    }
}

/// What a viewer saw and heard: its own avatar, the other viewer's, and the talker.
#[derive(Debug, Default)]
struct Report {
    own: Seen,
    other: Seen,
    /// The avatar the other one is shown with.
    avatar: Option<AvatarId>,
    talker: bool,
    heard: bool,
}

/// Runs a viewer with the avatar at `path` until it has seen and heard all, then until all `viewers` have.
fn view(connect: Connect, path: PathBuf, talker: PlayerId, viewers: &AtomicUsize) -> Report {
    let dir = path.parent().expect("a directory").to_owned();
    let (key, cache) = (dir.join("key"), dir.join("cache"));
    let find = package::finder(cache.clone(), key.clone());
    let cfg = Config {
        packages: vec![package::spawn(move || load_avatar(&path, &key, 0, Some(&cache)))],
        copies: 1,
        frames: Some(u32::MAX),
        warmup: 0,
        world: None,
        mirror: None,
        trackers: None,
        walk: Some(([0.0, 1.0], f32::MAX)),
        turning: Default::default(),
        steer: Default::default(),
        vignette: 0.0,
        seated: false,
        one_handed: None,
        msaa: 1,
        keys: false,
        connect: Some(connect),
        talk: Talk::Off,
        sounds: None,
        find: Some(find),
        people: None,
        items: None,
        kept: None,
    };
    let (mut report, mut done, start) = (Report::default(), false, Instant::now());
    let ran = run_watched(cfg, 64, 64, |runtime: &mut Runtime| {
        std::thread::sleep(Duration::from_millis(5));
        // The talker is heard by the test, not by whoever sits at this PC.
        runtime
            .world
            .get_resource_or_insert_with(Hearing::default)
            .set_volume(0.0);
        runtime.world.resource_mut::<Input>().look[0] += TURN;
        // From its place in the instance on.
        let placed = runtime.world.resource::<Network>().sent > 0;
        let own = runtime.world.resource::<Player>().island.filter(|_| placed);
        let mut islands = runtime
            .world
            .query::<(bevy_ecs::prelude::Entity, &Island, Option<&RemotePlayer>)>();
        for (e, island, remote) in islands.iter(&runtime.world) {
            let r = &mut report;
            match remote {
                None if Some(e) == own => r.own.look(island, thigh()),
                None => {}
                Some(remote) if remote.player == talker => r.talker = true,
                Some(remote) if remote.avatar.is_some() => {
                    r.avatar = remote.avatar;
                    r.other.look(island, thigh());
                }
                Some(_) => {}
            }
        }
        let voice = runtime.world.get_resource::<Voice>();
        report.heard |= voice.is_some_and(|v| v.speaking(talker).is_some_and(|s| s.talking));
        let r = &report;
        if !done && r.own.all() && r.other.all() && r.talker && r.heard {
            done = true;
            viewers.fetch_sub(1, Relaxed);
        }
        viewers.load(Relaxed) > 0 && start.elapsed() < WAIT
    });
    let (summary, _) = ran.expect("the viewer runs");
    assert_eq!(summary.validation_errors, 0);
    report
}

/// The node of the lean avatar's left thigh.
fn thigh() -> usize {
    static THIGH: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *THIGH.get_or_init(|| {
        let avatar = civbb_corpus::generate(&civbb_corpus::lean());
        let humanoid = avatar.avatar().and_then(|a| a.humanoid.as_ref()).expect("a humanoid");
        humanoid.node(HumanBone::LeftUpperLeg).expect("a thigh") as usize
    })
}

/// Says a buzz with a gliding pitch into `link` while `on`, from the middle of the others' circles.
fn talk(mut link: Link, on: impl Fn() -> bool) {
    let line = link.voice().expect("a line");
    let (mut encoder, mut phase, start) = (Encoder::default(), 0.0f32, Instant::now());
    for seq in 0u16.. {
        if !on() {
            return;
        }
        while link.poll().is_some() {}
        if seq % 5 == 0 {
            link.send(Pose::default());
        }
        let frame = std::array::from_fn::<f32, FRAME, _>(|i| {
            let t = (usize::from(seq) * FRAME + i) as f32 / RATE as f32;
            phase = (phase + (150.0 - 50.0 * (3.0 * TAU * t).cos()) / RATE as f32).fract();
            0.16 * (1..=12).map(|k| (TAU * phase * k as f32).sin() / k as f32).sum::<f32>()
        });
        if let Some(packet) = encoder.encode(&frame) {
            line.send(seq, line.server_time(), packet.to_vec());
        }
        let due = start + Duration::from_millis(20) * (u32::from(seq) + 1);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }
}

#[test]
fn two_viewers_see_each_other_walk_and_blink_and_hear_a_third_player() {
    match civbb_render::Renderer::headless(false, 64, 64) {
        Ok(_) => {}
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => return eprintln!("skipped: {e}"),
        Err(e) => panic!("{e}"),
    }
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = rt
        .block_on(async {
            Node::start(civbb_node::Config {
                listen: "127.0.0.1:0".parse().expect("address"),
                instances: vec![InstanceId(1)],
                ..Default::default()
            })
        })
        .expect("node starts");
    let connect = Connect {
        addr: node.addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    };
    let mut talker = Link::connect(connect.clone()).expect("network thread");
    let start = Instant::now();
    let who = loop {
        if let Some(Event::Joined { you }) = talker.poll() {
            break you;
        }
        assert!(start.elapsed() < WAIT, "no join in time");
        std::thread::sleep(Duration::from_millis(1));
    };
    let dir = std::env::temp_dir().join(format!("civbb-viewer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let paths = ["first", "second"].map(|name| write_package(&dir, name));
    let waiting = AtomicUsize::new(paths.len());
    let reports = std::thread::scope(|s| {
        let viewers = paths.map(|path| {
            let (connect, waiting) = (connect.clone(), &waiting);
            s.spawn(move || view(connect, path, who, waiting))
        });
        talk(talker, || viewers.iter().any(|v| !v.is_finished()));
        viewers.map(|v| v.join().expect("the viewer ends well"))
    });
    std::fs::remove_dir_all(&dir).expect("the directory goes");
    eprintln!("after {:.1} s: {reports:?}", start.elapsed().as_secs_f32());
    for r in &reports {
        assert!(r.own.way > 0.5, "the player walks: {r:?}");
        assert!(r.own.swing > 0.2, "on its legs: {r:?}");
        assert!(r.own.lids > 0.5, "and blinks: {r:?}");
        assert!(r.avatar.is_some(), "the other is shown in its avatar: {r:?}");
        assert!(r.other.all(), "it walks and blinks: {r:?}");
        assert!(r.talker, "the third is shown: {r:?}");
        assert!(r.heard, "and heard: {r:?}");
    }
    assert_ne!(reports[0].avatar, reports[1].avatar);
}

/// A viewer's player in `world`, in the lean avatar, shown without a window.
fn in_world(world: Document) -> Config {
    let lean = || {
        let avatar = civbb_corpus::generate(&civbb_corpus::lean());
        Ok(package::Package::new(avatar, Vec::new()))
    };
    Config {
        packages: vec![package::spawn(lean)],
        copies: 1,
        frames: Some(u32::MAX),
        warmup: 0,
        world: Some(package::Package::new(world, Vec::new())),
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

/// The rules a viewer in `world` took, and whether its player flew on asking to.
fn asks_to_fly(world: Document) -> Option<(bool, bool)> {
    let cfg = in_world(world);
    let (mut asked, mut answer, start) = (false, None, Instant::now());
    let ran = run_watched(cfg, 64, 64, |runtime: &mut Runtime| {
        let player = runtime.world.resource::<Player>();
        if asked {
            answer = Some((runtime.world.resource::<WorldRules>().flight, player.flying));
        } else if player.island.is_some() {
            runtime.world.resource_mut::<Input>().fly = true;
            asked = true;
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
        answer.is_none() && start.elapsed() < WAIT
    });
    match ran {
        Ok(_) => Some(answer.expect("the avatar loads in time")),
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => {
            eprintln!("skipped: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn the_player_flies_only_where_the_worlds_document_allows_it() {
    let mut world = civbb_corpus::world();
    let Some(allowed) = asks_to_fly(world.clone()) else {
        return;
    };
    assert_eq!(allowed, (true, true));
    let Role::World(role) = &mut world.role else {
        panic!("the test world is a world");
    };
    role.rules.flight = false;
    assert_eq!(asks_to_fly(world), Some((false, false)));
}

#[test]
fn keys_reach_a_worlds_scripts_in_a_viewer() {
    // Handle 2, the node added below, goes up while W is held.
    let wasm = wat::parse_str(format!(
        r#"(module
             (import "{MODULE}" "key" (func $key (param i32) (result i32)))
             (import "{MODULE}" "set_local_position" (func $put (param i32 f32 f32 f32)))
             (memory (export "memory") 1)
             (func (export "update")
               (if (i32.and (call $key (i32.const 119)) (i32.const 1)) (then
                 (call $put (i32.const 2) (f32.const 0) (f32.const 1) (f32.const 0))))))"#
    ))
    .expect("a module");
    let mut world = civbb_corpus::world();
    let node = Placed {
        name: "node".into(),
        parent: Some(0),
        rest: Transform::IDENTITY,
        active: true,
    };
    world.hierarchy.nodes = vec![world.hierarchy.nodes[0].clone(), node];
    world.meshes.truncate(1);
    // Its stations and the like name nodes that are gone.
    world.role = Role::World(Default::default());
    let module = Module {
        bytes: wasm,
        cache: None,
        limits: Limits::default(),
    };
    let mut cfg = in_world(civbb_corpus::world());
    cfg.world = Some(package::Package::scripted(world, Vec::new(), module));
    let (mut pressed, mut moved, start) = (false, false, Instant::now());
    let ran = run_watched(cfg, 64, 64, |runtime: &mut Runtime| {
        if !runtime.world.resource::<Scripts>().ready() {
            std::thread::sleep(Duration::from_millis(5));
        } else if !pressed {
            runtime.world.resource_mut::<Controls>().set(119, true);
            pressed = true;
        } else {
            moved = runtime.islands()[0].matrix(1)[13] > 0.5;
            std::thread::sleep(Duration::from_millis(1));
        }
        !moved && start.elapsed() < WAIT
    });
    match ran {
        Ok(_) => assert!(moved, "the script sees the key"),
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => eprintln!("skipped: {e}"),
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn a_world_is_neither_an_avatar_nor_an_item() {
    let dir = std::env::temp_dir().join(format!("civbb-viewer-world-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let header = Header {
        format_version: FORMAT_VERSION,
        compiler: "test".into(),
        kind: ContentKind::World,
        platform: Platform::Desktop,
        root: BlobId([0; 32]),
        cost: None,
    };
    let package = Package {
        header,
        blobs: Default::default(),
    };
    let key = SigningKey::from_bytes(&[3; 32]);
    let (path, keys) = (dir.join("world.civpkg"), dir.join("key"));
    let bytes = package.with_document(&civbb_corpus::world()).encode_signed(&key);
    std::fs::write(&path, bytes).expect("the package is written");
    let public: String = (key.verifying_key().as_bytes().iter())
        .map(|b| format!("{b:02x}"))
        .collect();
    std::fs::write(&keys, public).expect("the key is written");
    let as_avatar = load_avatar(&path, &keys, 0, None).err().expect("refused");
    let as_item = load_item(&path, &keys).err().expect("refused");
    assert!(as_avatar.contains("holds a world, not an avatar"), "{as_avatar}");
    assert!(as_item.contains("holds a world, not an item"), "{as_item}");
    std::fs::remove_dir_all(&dir).expect("the directory goes");
}

/// The test world's bench comes from its document (ADR 0271): use sits down on it and use again gets off at the exit,
/// but nothing while another player sits there.
#[test]
fn the_test_worlds_bench_is_sat_on_unless_somebody_is_on_it() {
    use civbb_corpus::world::{EXIT, SEAT};
    let cfg = in_world(civbb_corpus::world());
    let lean = package::Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let (mut step, mut other, start) = (0, None, Instant::now());
    let ran = run_watched(cfg, 64, 64, |runtime: &mut Runtime| {
        let player = *runtime.world.resource::<Player>();
        match step {
            0 if player.island.is_none() => std::thread::sleep(Duration::from_millis(5)),
            0 => {
                runtime.world.resource_mut::<Player>().pos = [SEAT[0], 0.0, SEAT[2] + 0.75];
                let at = civbb_core::math::Pose {
                    pos: [SEAT[0], 0.0, SEAT[2]],
                    ..civbb_core::math::Pose::IDENTITY
                };
                let e = runtime.spawn_package(&lean, 1, false, at);
                let remote = RemotePlayer {
                    player: PlayerId(1),
                    avatar: None,
                };
                runtime.world.entity_mut(e).insert(remote);
                let mut island = runtime.world.get_mut::<Island>(e).expect("spawned");
                island.set_platform(civbb_format::state::Platform::InStation, 1.0);
                other = Some(e);
                runtime.world.resource_mut::<Input>().interact = true;
                step = 1;
            }
            1 => {
                assert_eq!(player.station, None, "somebody sits there");
                runtime.despawn(other.expect("spawned"));
                runtime.world.resource_mut::<Input>().interact = true;
                step = 2;
            }
            2 => {
                assert_eq!(player.station.map(|s| s.seat), Some(SEAT));
                runtime.world.resource_mut::<Input>().interact = true;
                step = 3;
            }
            _ => {
                assert_eq!(player.station, None);
                let off = player.pos.iter().zip(EXIT).all(|(a, b)| (a - b).abs() < 0.01);
                assert!(off, "{:?}", player.pos);
                step = 4;
            }
        }
        step < 4 && start.elapsed() < WAIT
    });
    match ran {
        Ok(_) => assert_eq!(step, 4, "the avatar loads in time"),
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => eprintln!("skipped: {e}"),
        Err(e) => panic!("{e}"),
    }
}
