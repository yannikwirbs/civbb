//! Modules of our own script compiler in the host: `tools/script-compiler/tests/scripts/Spinner.cs`, and `data/guests.cs` on object 1.

use civbb_script_host::{Event, Frame, Host, Player};

use crate::{actor, at, patient};

#[test]
fn a_compiled_script_moves_its_object() {
    let host = Host::new(patient()).expect("a host");
    let wasm = include_bytes!("data/spinner.wasm");
    let mut spinner = actor(
        &host,
        wasm,
        vec![at(None, [1.0, 2.0, 3.0]), at(Some(0), [0.0, 0.0, 1.0])],
    );
    let frame = Frame {
        delta: 0.25,
        ..Frame::default()
    };
    spinner.start(frame.clone());
    // Enough strings to collect several times.
    for i in 0..20_000 {
        spinner.update(frame.clone());
        assert_eq!(spinner.stopped(), None, "update {i}");
        assert_eq!(spinner.scene_mut().take_changed(), [0]);
        let log = spinner.take_log().lines;
        match i {
            0 => assert_eq!(log, ["spinner starts"]),
            3 => assert_eq!(log, ["frame 0, frame 3"]),
            19_999 => assert_eq!(log, ["frame 19996, frame 19999"]),
            _ => {}
        }
    }
    let local = spinner.scene().object(0).expect("it").local;
    // 1 m/s along x for 5,000 s, in steps that f32 holds exactly.
    assert_eq!(local.translation, [5001.0, 2.0, 3.0]);
}

#[test]
fn a_compiled_script_knows_who_plays_and_owns() {
    let host = Host::new(patient()).expect("a host");
    let wasm = include_bytes!("data/guests.wasm");
    let mut guests = actor(&host, wasm, vec![at(None, [0.0; 3])]);
    let player = |number: u32, name: &str| Player {
        number,
        name: name.into(),
        local: number == 2,
        master: number == 1,
        places: vec![(1, [0.0, 1.5, 0.0], [0.0, 0.0, 0.0, 1.0])],
        ..Player::default()
    };
    let both = Frame {
        players: vec![player(1, "Ann"), player(2, "Zo\u{eb}")],
        ..Frame::default()
    };
    guests.start(both.clone());
    guests.update(both.clone());
    let lines = guests.take_log().lines;
    assert_eq!(
        lines,
        [
            "start 2 Zo\u{eb} False",
            "joined Ann 1 False True",
            "joined Zo\u{eb} 2 True False"
        ]
    );
    guests.update(Frame {
        events: vec![(Event::Interact, 0)],
        ..both.clone()
    });
    assert_eq!(guests.take_log().lines, ["mine True 1.5"]);
    assert_eq!(guests.take_owners(), [(0, 2)]);
    assert_eq!(guests.take_speeds(), [(4, 3.0)]);
    guests.update(Frame {
        players: vec![player(2, "Zo\u{eb}")],
        ..Frame::default()
    });
    assert_eq!(guests.take_log().lines, ["left 1 False owner 2"]);
    assert_eq!(guests.stopped(), None);
}
