//! A headset session written, played again and seen from outside, and the board of quests in it (ADR 0319).

use std::time::{Duration, Instant};

use civbb_client::menu::Overlay;
use civbb_client::play::run::play;
use civbb_client::play::scenario::Scenario;
use civbb_client::player::Player;
use civbb_client::quests::Quests;
use civbb_client::recording::{Recorder, Replay};
use civbb_client::scripts::test_world;
use civbb_xr::{Fingers, Poses, xr};

use crate::drive::{config, driven};
use crate::scenarios::device;

fn at(x: f32, y: f32, z: f32) -> xr::Posef {
    xr::Posef {
        orientation: xr::Quaternionf::IDENTITY,
        position: xr::Vector3f { x, y, z },
    }
}

/// Someone standing, both hands ahead at `height`.
pub fn standing(height: f32) -> Poses {
    let hands = [-0.2, 0.2].map(|x| Some(at(x, height, -0.4)));
    Poses {
        head: Some(at(0.0, 1.6, 0.0)),
        grips: hands,
        aims: hands,
        fingers: [Some(Fingers::default()); 2],
        ..Poses::default()
    }
}

/// A folder of the test's own.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("civbb-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Two seconds at 100 Hz, the hands going up from the first second on, a jump at 0.505 s and a quest done at the end.
fn recorded(dir: &std::path::Path) -> std::path::PathBuf {
    let mut recorder = Recorder::new(dir).expect("a file");
    let start = Instant::now();
    for k in 0..200 {
        let mut poses = standing(if k < 100 { 1.0 } else { 1.5 });
        poses.hands[1] = Some([at(0.1, 0.2, 0.3); xr::HAND_JOINT_COUNT]);
        poses.jump = k == 51;
        recorder
            .frame(start + Duration::from_millis(10 * k), &poses)
            .expect("written");
    }
    recorder.done("a \"done\" quest").expect("written");
    recorder.path().to_owned()
}

#[test]
fn a_recording_is_played_again_frame_by_frame() {
    let dir = folder("recording");
    let text = std::fs::read_to_string(recorded(&dir)).expect("read");
    // A session that was killed leaves half a line.
    let replay = Replay::read(&format!("{text}{{\"t\":2.0,\"he")).expect("read");
    assert_eq!(replay.times.len(), 200);
    let jumps: Vec<usize> = (0..200)
        .filter(|&n| replay.frame(n).is_some_and(|(p, _)| p.jump))
        .collect();
    assert_eq!(jumps, [51]);
    let (first, none) = replay.frame(0).expect("a first");
    assert_eq!((first.grips[0].map(|g| g.position.y), none), (Some(1.0), 0.0));
    let (last, lasted) = replay.frame(199).expect("a last");
    assert!((lasted - 0.01).abs() < 1e-6, "{lasted}");
    assert_eq!(last.grips[0].map(|g| g.position.y), Some(1.5));
    assert_eq!(last.hands[1].map(|j| j[25].position.z), Some(0.3));
    assert_eq!(
        (last.hands[0].is_none(), last.fingers[0]),
        (true, Some(Fingers::default()))
    );
    assert!(replay.frame(200).is_none());
    assert_eq!(replay.done(199).collect::<Vec<_>>(), ["a \"done\" quest"]);
    assert_eq!(replay.done(198).count(), 0);
    assert!(Replay::read("").is_err());
    assert!(Replay::read("{}\n{}").is_err());
    let backwards: Vec<&str> = text.lines().take(2).collect();
    assert!(Replay::read(&format!("{}\n{}\n", backwards[1], backwards[0])).is_err());
    std::fs::remove_dir_all(dir).expect("removed");
}

/// Skips without a device.
#[test]
fn a_scenario_moves_the_player_by_a_recording() {
    if !device() {
        return;
    }
    let dir = folder("replayed");
    let file = recorded(&dir).display().to_string().replace('\\', "/");
    let scenario = format!(
        r#"
        avatars = ["lean"]
        headset = "{file}"
        size = [160, 160]
        cameras = [{{ name = "side", at = [2, 1.2, 0.5], to = [0, 1, 0] }}]
        pictures = [0.4, 1.8]
        "#
    );
    let both = Scenario::read(&format!("{scenario}\nsteps = [\"jump\"]")).expect_err("steps beside it");
    assert!(both.contains("`steps` beside `headset`"), "{both}");
    let scenario = Scenario::read(&scenario).expect("a scenario");
    let played = play(&scenario, "replayed", &dir.join("out"), false).expect("played");
    assert_eq!((played.failed, played.pictures), (vec![], 4));
    let side: Vec<_> = std::fs::read_dir(dir.join("out"))
        .expect("pictures")
        .flatten()
        .collect();
    let side = side
        .iter()
        .filter(|e| e.file_name().to_string_lossy().ends_with("-side.png"));
    let [a, b] = <[_; 2]>::try_from(
        side.map(|e| image::open(e.path()).expect("a picture").to_rgb8())
            .collect::<Vec<_>>(),
    )
    .expect("two from the side");
    let moved = a.pixels().zip(b.pixels()).filter(|(a, b)| a != b).count();
    assert!(moved > 50, "{moved} pixels say that the arms went up");
    std::fs::remove_dir_all(dir).expect("removed");
}

/// Skips without a device.
#[test]
fn the_board_is_seen_to_the_left_of_ahead() {
    if !device() {
        return;
    }
    let quests = "[[quest]]\nname = \"Arms down\"\nhow = \"Stand still, your arms hanging down.\"\nseconds = 30\n[[quest]]\nname = \"Sit\"\nhow = \"On the bench.\"\ndone = \"sit\"\n";
    let look = |quests: Option<&str>| {
        let mut picture = None;
        let ran = driven(config(1, None), |stage| {
            if stage.frame() == 0 {
                stage.wear();
                if let Some(text) = quests {
                    stage.runtime().add_quests(Quests::read(text).expect("quests"));
                }
            }
            let mut poses = standing(1.0);
            // Half a right angle to the left.
            let (s, c) = (std::f32::consts::FRAC_PI_8 * 0.75).sin_cos();
            poses.head = Some(xr::Posef {
                orientation: xr::Quaternionf {
                    x: 0.0,
                    y: s,
                    z: 0.0,
                    w: c,
                },
                ..at(0.0, 1.6, 0.0)
            });
            stage.headset(poses);
            if stage.frame() < 5 {
                return true;
            }
            picture = stage.picture().expect("a picture");
            false
        });
        assert!(ran);
        picture.expect("a picture")
    };
    let (with, without) = (look(Some(quests)), look(None));
    if let Ok(dir) = std::env::var("CIVBB_LOOK") {
        with.save(std::path::Path::new(&dir).join("board.png")).expect("saved");
    }
    let changed = with.pixels().zip(without.pixels()).filter(|(a, b)| a != b).count();
    assert!(changed > 3000, "{changed} pixels show it");
}

/// In the viewer, which makes a new camera each frame: the runtime's own tests keep theirs (#174). Skips without a device.
#[test]
fn a_hand_that_points_at_a_button_rings_it() {
    if !device() {
        return;
    }
    let began = Instant::now();
    let mut ringed = false;
    let ran = driven(config(1, Some(test_world(None))), |stage| {
        if stage.frame() == 0 {
            stage.wear();
        }
        let mut poses = standing(1.0);
        poses.aims = [None, Some(at(0.0, 0.8, 0.0))];
        stage.headset(poses);
        let world = &mut stage.runtime().world;
        // Before the button's post, looking at it.
        world.resource_mut::<Player>().pos = [-5.0, 0.0, 0.6];
        ringed = !world.resource::<Overlay>().presses.is_empty();
        // The world's scripts load on a thread of their own.
        !ringed && began.elapsed() < Duration::from_secs(60)
    });
    assert!(!ran || ringed);
}
