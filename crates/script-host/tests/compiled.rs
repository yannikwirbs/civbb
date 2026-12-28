//! Modules of our own script compiler in the host: `tools/script-compiler/tests/scripts/Spinner.cs`, and `data/guests.cs` and `data/shared.cs` on object 1.

use civbb_script_host::{Event, Frame, Host, Mode, Player, Recipient, Send, Synced};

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

#[test]
fn a_compiled_script_keeps_its_fields_in_step() {
    let host = Host::new(patient()).expect("a host");
    let wasm = include_bytes!("data/shared.wasm");
    // Two clients of one world, whose master is number 1.
    let frame = |me: u32| Frame {
        players: [(1, "Ann"), (2, "Ben")]
            .map(|(number, name)| Player {
                number,
                name: name.into(),
                local: number == me,
                master: number == 1,
                ..Player::default()
            })
            .to_vec(),
        ..Frame::default()
    };
    let mut clients = [1, 2].map(|me| {
        let mut client = actor(&host, wasm, vec![at(None, [0.0; 3])]);
        client.start(frame(me));
        client.update(frame(me));
        assert_eq!(client.take_log().lines, [""; 0]);
        client
    });
    let [ann, ben] = &mut clients;
    let script = Synced {
        script: 0,
        object: 0,
        mode: Some(Mode::Manual),
    };
    assert_eq!(ann.scripts(), [script]);

    ben.update(Frame {
        events: vec![(Event::Interact, 0)],
        ..frame(2)
    });
    assert_eq!(ben.take_log().lines, ["score 2"]);
    assert_eq!(ben.take_owners(), [(0, 2)]);
    assert_eq!(ben.take_requests(), [0]);
    let ding = Send {
        script: 0,
        target: Recipient::All,
        name: "Ding".into(),
    };
    assert_eq!(ben.take_sends().list, [ding], "what is for the owner stays with Ben");
    let state = ben.save(0).expect("a state");
    assert_eq!(ben.take_log().lines, ["saving"]);

    // Not even one byte less is taken, and nothing of it.
    ann.update(Frame {
        states: vec![(0, state[..state.len() - 1].to_vec())],
        ..frame(1)
    });
    assert_eq!(ann.take_log().lines, [""; 0]);
    ann.update(Frame {
        owners: vec![(0, 2)],
        states: vec![(0, state)],
        received: vec![(0, "Ding".into()), (0, "_Hidden".into())],
        ..frame(1)
    });
    assert_eq!(
        ann.take_log().lines,
        ["owner Ben", "score 2", "got 1 turn 1 2 1", "ding 1"]
    );
    ben.update(frame(2));
    assert_eq!(ben.take_log().lines, ["owner Ben", "ding 1"]);
    assert_eq!((ann.stopped(), ben.stopped()), (None, None));
}
