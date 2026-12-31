//! The viewer on a fixed clock, driven from outside (`view::drive`, ADR 0312). Skips without a graphics device.

use std::time::Duration;

use civbb_client::Island;
use civbb_client::extract::Camera;
use civbb_client::frame::Fixed;
use civbb_client::menu::ExpressionMenu;
use civbb_client::package::{self, Handle, Package};
use civbb_client::player::{Input, Player, View};
use civbb_client::scripts::{Scripts, test_world};
use civbb_client::view::{Config, Happened, Stage, drive};
use civbb_format::Role;
use civbb_format::world::World;
use civbb_script_host::Limits;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::recording::standing;
use crate::scripts::{module, scripts, world_of};

const FIXED: Fixed = Fixed {
    step: 1.0 / 30.0,
    seed: 7,
};
pub const SIZE: [u32; 2] = [320, 240];

/// The lean avatar, with eyes that blink if `eyes`.
pub fn avatar(eyes: bool) -> Handle {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    if eyes {
        civbb_corpus::eyes::add(&mut avatar, true);
    }
    Package::new(avatar, Vec::new())
}

pub fn config(copies: u32, world: Option<Handle>) -> Config {
    Config {
        packages: vec![package::spawn(|| Ok(avatar(true)))],
        copies,
        frames: None,
        warmup: 0,
        world,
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
        talk: civbb_client::voice::Talk::Off,
        sounds: None,
        find: None,
        people: None,
        items: None,
        kept: None,
    }
}

/// Drives `cfg` offscreen; false without a device.
pub fn driven(cfg: Config, each: impl FnMut(&mut Stage) -> bool) -> bool {
    match drive(cfg, FIXED, SIZE, false, each) {
        Ok(_) => true,
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => {
            eprintln!("skipped: {e}");
            false
        }
        Err(e) => panic!("{e}"),
    }
}

/// What the state is, one line a frame.
fn line(stage: &mut Stage) -> String {
    let runtime = stage.runtime();
    let player = runtime.world.resource::<Player>();
    let mut line = format!("{:?} {:?}", player.pos, player.yaw);
    let mut weights = Vec::new();
    for island in runtime.islands() {
        island.shape_weights(&mut weights);
        line += &format!(" {:?} {:?} {weights:?}", island.params(), island.locals());
    }
    line
}

/// 300 frames in the test world with a walk and a turn; with `slow` some take wall time.
fn walk_through(slow: bool) -> Option<Vec<String>> {
    let mut lines = Vec::new();
    let ran = driven(config(3, Some(test_world(None))), |stage| {
        let frame = stage.frame();
        if slow && frame % 3 == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        match frame {
            10 => {
                stage.view(View::First);
                stage.walk(Some([0.0, 1.0]), false);
            }
            60 => stage.happens(Happened::Motion([300.0, 0.0])),
            120 => stage.walk(Some([1.0, 0.0]), true),
            180 => stage.walk(None, false),
            _ => {}
        }
        lines.push(line(stage));
        frame < 300
    });
    ran.then_some(lines)
}

#[test]
fn a_driven_run_is_the_same_twice() {
    let Some(first) = walk_through(false) else { return };
    let second = walk_through(true).expect("a device");
    assert_eq!(first.len(), 301);
    assert_ne!(first[10], first[120], "nothing moved");
    for (frame, (a, b)) in first.iter().zip(&second).enumerate() {
        assert!(a == b, "frame {frame}:\n{a}\n{b}");
    }
}

/// Where the turntable stands at every frame up to 60; the second run is slow.
fn turntable(slow: bool) -> Option<Vec<[f32; 16]>> {
    let world = test_world(None);
    // Nodes keep their numbers; new ones go at the end.
    let node = 3;
    let mut at = Vec::new();
    let ran = driven(config(1, Some(world)), |stage| {
        if slow {
            std::thread::sleep(Duration::from_millis(2));
        }
        // An island has no pose before its first frame.
        if stage.frame() > 0 {
            at.push(stage.runtime().islands()[0].matrix(node));
        }
        stage.frame() < 60
    });
    ran.then_some(at)
}

/// A world whose script logs a line in each frame. One call of `wants` or `update` takes longer than the host's 20 ms
/// for it, on a quick PC too: a driven run must not stop it for that, as it would on a slow PC with any script.
fn slow_world() -> Handle {
    let body = r#"(data (i32.const 0) "h\00i\00")
        (func $busy (local $n i32)
          (local.set $n (i32.const 150000000))
          (loop $on (br_if $on (local.tee $n (i32.sub (local.get $n) (i32.const 1))))))
        (func (export "wants") (param i32) (result i32) (call $busy) (i32.const 0))
        (func (export "update") (call $busy) (call $log (i32.const 0) (i32.const 2)))"#;
    let limits = Limits {
        update_fuel: 1 << 30,
        ..Limits::default()
    };
    world_of(Vec::new(), module(&["log"], body), limits)
}

/// Lines logged after every frame up to 8 in [`slow_world`], and why its scripts stopped.
fn slow_script() -> Option<(Vec<usize>, Option<String>)> {
    let mut lines = Vec::new();
    let mut trouble = None;
    let ran = driven(config(1, Some(slow_world())), |stage| {
        let scripts = scripts(stage.runtime());
        lines.push(scripts.lines().len());
        trouble = scripts.trouble().map(str::to_owned);
        stage.frame() < 8
    });
    ran.then_some((lines, trouble))
}

#[test]
fn scripts_keep_step_with_a_driven_run() {
    // Waited for in every frame; a quick script is in time without.
    let Some((lines, trouble)) = slow_script() else { return };
    assert_eq!(trouble, None);
    let started = lines.iter().position(|&n| n > 0).expect("the script ran");
    assert!(started <= 3, "{lines:?}");
    assert!(lines[started..].windows(2).all(|w| w[1] == w[0] + 1), "{lines:?}");
    let Some(first) = turntable(false) else { return };
    let second = turntable(true).expect("a device");
    assert_ne!(first[0], first[59], "the turntable stood");
    assert_eq!(first, second);
}

#[test]
fn a_missed_answer_ends_the_run() {
    let ran = drive(config(1, Some(slow_world())), FIXED, SIZE, false, |stage| {
        // Which answer is the first to miss depends on the PC; after it nobody is asked again.
        let late = stage.runtime().world.resource::<Scripts>().late().map(str::to_owned);
        assert_eq!(late, None, "the run went on");
        if stage.frame() == 0 {
            let mut scripts = stage.runtime().world.resource_mut::<Scripts>();
            scripts.wait_for(Duration::from_millis(1));
        }
        stage.frame() < 8
    });
    match ran {
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => eprintln!("skipped: {e}"),
        Err(civbb_render::Error::Target(why)) => {
            assert!(why.contains("no answer in time"), "{why}");
        }
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("the run went on"),
    }
}

#[test]
fn keys_and_mouse_go_the_windows_way() {
    let player = |stage: &mut Stage| *stage.runtime().world.resource::<Player>();
    // The ground holds the height only to rounding.
    let place = |stage: &mut Stage| [0, 2].map(|k| stage.runtime().world.resource::<Player>().pos[k]);
    let camera = |stage: &mut Stage| {
        let c = stage.runtime().world.resource::<Camera>();
        (c.eye, c.target)
    };
    let menu = |stage: &mut Stage| stage.runtime().world.resource::<ExpressionMenu>().radial.is_open();
    let (mut pos, mut yaw, mut eye) = ([0.0; 2], 0.0, ([0.0; 3], [0.0; 3]));
    driven(config(1, None), |stage| {
        let key = |stage: &mut Stage, code, down| stage.happens(Happened::Key(code, down));
        let button = |stage: &mut Stage, button, down| stage.happens(Happened::Button(button, down));
        match stage.frame() {
            0 => {
                pos = place(stage);
                key(stage, KeyCode::KeyW, true);
            }
            15 => {
                assert_ne!(place(stage), pos, "W walks");
                key(stage, KeyCode::KeyW, false);
            }
            45 => pos = place(stage),
            50 => {
                assert_eq!(place(stage), pos, "no key, no walk");
                key(stage, KeyCode::Tab, true);
            }
            52 => {
                assert!(menu(stage), "Tab opens the menu");
                key(stage, KeyCode::Tab, false);
                key(stage, KeyCode::Tab, true);
            }
            54 => {
                assert!(!menu(stage), "Tab closes it");
                key(stage, KeyCode::Tab, false);
                eye = camera(stage);
                stage.happens(Happened::Cursor([100.0, 100.0]));
                button(stage, MouseButton::Left, true);
                stage.happens(Happened::Cursor([180.0, 100.0]));
                button(stage, MouseButton::Left, false);
            }
            55 => {
                assert_ne!(camera(stage), eye, "a drag turns the orbit");
                eye = camera(stage);
                button(stage, MouseButton::Right, true);
                stage.happens(Happened::Cursor([180.0, 160.0]));
                button(stage, MouseButton::Right, false);
            }
            56 => {
                assert_ne!(camera(stage).1, eye.1, "the right button lifts it");
                eye = camera(stage);
                stage.happens(Happened::Wheel(2.0));
            }
            57 => {
                assert_ne!(camera(stage).0, eye.0, "the wheel zooms");
                key(stage, KeyCode::KeyV, true);
                key(stage, KeyCode::KeyV, false);
            }
            58 => {
                assert_eq!(player(stage).view, View::First);
                yaw = player(stage).yaw;
                stage.happens(Happened::Motion([200.0, 0.0]));
            }
            59 => {
                assert_ne!(player(stage).yaw, yaw, "the mouse turns the player");
                key(stage, KeyCode::KeyW, true);
            }
            65 => stage.happens(Happened::Focused(false)),
            90 => {
                assert!(stage.runtime().world.resource::<Input>().afk);
                pos = place(stage);
            }
            95 => assert_eq!(place(stage), pos, "a lost focus lets the key go"),
            _ => {}
        }
        stage.frame() < 95
    });
}

#[test]
fn a_picture_shows_the_frame_just_made() {
    let mut pictures = Vec::new();
    let ran = driven(config(1, None), |stage| {
        let mut take = |stage: &mut Stage| pictures.push(stage.picture().expect("a picture"));
        match stage.frame() {
            0 => take(stage),
            5 => {
                take(stage);
                take(stage);
                stage.happens(Happened::Wheel(3.0));
            }
            6 => take(stage),
            _ => {}
        }
        stage.frame() < 6
    });
    if !ran {
        return;
    }
    let [before, a, b, after] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert!(before.is_none(), "no frame yet");
    let (a, b, after) = (a.as_ref(), b.as_ref(), after.as_ref());
    let a = a.expect("offscreen");
    assert_eq!([a.width(), a.height()], SIZE);
    assert!(a.pixels().any(|p| p != a.get_pixel(0, 0)), "one colour");
    assert_eq!(Some(a), b);
    assert_ne!(Some(a), after);
}

/// #389: what the player is told of the world's scripts is in the picture. Skips without a device.
#[test]
fn a_note_is_seen() {
    // Takes the picture one frame after the note is known (`at` is `None`), else at frame `at`.
    let look = |world: Handle, mut at: Option<u32>| {
        let mut picture = None;
        let ran = driven(config(1, Some(world)), |stage| {
            if stage.frame() == 0 {
                stage.wear();
            }
            stage.headset(standing(1.0));
            let frame = stage.frame();
            let scripts = stage.runtime().world.get_resource::<Scripts>();
            if at.is_none() && scripts.is_some_and(|s| s.note().is_some()) {
                at = Some(frame + 1);
            }
            if at != Some(frame) {
                assert!(frame < 60, "no note");
                return true;
            }
            picture = stage.picture().expect("a picture");
            false
        });
        ran.then(|| (picture.expect("a picture"), at.expect("a frame")))
    };
    let broken = world_of(Vec::new(), b"not wasm".to_vec(), Limits::default());
    let Some((with, at)) = look(broken, None) else { return };
    let mut plain = civbb_corpus::world();
    plain.hierarchy.nodes.truncate(1);
    plain.meshes.truncate(1);
    plain.role = Role::World(World::default());
    let (without, _) = look(Package::new(plain, Vec::new()), Some(at)).expect("a device");
    if let Ok(dir) = std::env::var("CIVBB_LOOK") {
        with.save(std::path::Path::new(&dir).join("note.png")).expect("saved");
    }
    let changed = with.pixels().zip(without.pixels()).filter(|(a, b)| a != b).count();
    assert!(changed > 300, "{changed} pixels show it");
}

#[test]
fn packages_come_in_the_order_asked() {
    let mut cfg = config(1, None);
    cfg.packages = vec![
        package::spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            Ok(avatar(true))
        }),
        package::spawn(|| Ok(avatar(false))),
    ];
    let nodes = [true, false].map(|eyes| avatar(eyes).avatar.hierarchy.nodes.len());
    assert_ne!(nodes[0], nodes[1]);
    driven(cfg, |stage| {
        let runtime = stage.runtime();
        let shown: Vec<usize> = runtime.islands().iter().map(|i| i.locals().len()).collect();
        assert_eq!(shown, nodes, "all there before the first frame, in the order asked");
        let player = runtime.world.resource::<Player>().island.expect("a player");
        let island = runtime.world.get::<Island>(player).expect("the player's island");
        assert_eq!(island.locals().len(), nodes[0]);
        false
    });
}
