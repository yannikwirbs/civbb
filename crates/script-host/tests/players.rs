//! Who plays and who owns what, as a module's imports and its `player_event` tell it (ADR 0295).

use civbb_script_host::{Actor, Deed, Frame, Host, Limits, Player, Stop};

use crate::{actor, at, module, patient};

/// A player of this number; 1 is the local one and the master.
fn player(number: u32) -> Player {
    Player {
        number,
        name: format!("player {number}"),
        local: number == 1,
        master: number == 1,
        ..Player::default()
    }
}

fn frame(numbers: &[u32]) -> Frame {
    Frame {
        players: numbers.iter().map(|&n| player(n)).collect(),
        ..Frame::default()
    }
}

/// An actor over `objects` objects whose `update` is `body`, with `$put(h, x, y, z)` to say what it saw.
fn updating(imports: &[&str], objects: usize, body: &str) -> Actor {
    let host = Host::new(patient()).expect("a host");
    let imports = [imports, &["set_local_position"]].concat();
    let body = format!(
        r#"(func $put (param i32 f32 f32 f32)
             local.get 0 local.get 1 local.get 2 local.get 3 call $set_local_position)
           (func (export "update") {body})"#
    );
    let objects = vec![at(None, [0.0; 3]); objects];
    actor(&host, &module(&imports, &body), objects)
}

/// What was put on the object of this index.
fn seen(actor: &Actor, object: u32) -> [f32; 3] {
    actor.scene().object(object).expect("it").local.translation
}

/// A call's integer as a number.
fn number(call: &str) -> String {
    format!("{call} f32.convert_i32_s")
}

#[test]
fn players_come_in_order_and_who_is_gone_is_not_valid() {
    let at_n = |n: i32| number(&format!("i32.const {n} call $player_at"));
    let body = format!(
        "i32.const 1 {} {} {} call $put
         i32.const 2 {} {} i32.const 3 i32.const 0 call $player_number call $put
         i32.const 3 i32.const 1 i32.const 0 call $player_number {} i32.const 1 i32.const 2 call $player_number call $put",
        number("call $player_count"),
        at_n(0),
        at_n(1),
        at_n(2),
        at_n(-1),
        number("i32.const 1 call $player_name_length"),
    );
    let imports = ["player_count", "player_at", "player_number", "player_name_length"];
    let mut actor = updating(&imports, 3, &body);
    actor.update(frame(&[3, 1]));
    assert_eq!(actor.stopped(), None);
    assert_eq!(seen(&actor, 0), [2.0, 1.0, 3.0]);
    assert_eq!(seen(&actor, 1), [0.0, 0.0, 1.0]);
    assert_eq!(seen(&actor, 2), [1.0, 8.0, 1.0]);
    actor.update(frame(&[3]));
    assert_eq!(seen(&actor, 0), [1.0, 3.0, 0.0]);
    assert_eq!(seen(&actor, 2), [0.0, 0.0, 0.0]);
}

#[test]
fn joining_and_leaving_is_told_once_each_before_events_and_the_update() {
    let host = Host::new(patient()).expect("a host");
    // Logs the event and the player as two digits; a player who left is not valid any more.
    let body = r#"
        (data (i32.const 8) "e\00u\00")
        (func (export "player_event") (param i32 i32)
          local.get 0 if local.get 1 i32.const 0 call $player_number f32.const 0 f32.ne if unreachable end end
          i32.const 0 local.get 0 i32.const 48 i32.add i32.store16
          i32.const 2 local.get 1 i32.const 48 i32.add i32.store16
          i32.const 0 i32.const 2 call $log)
        (func (export "event") (param i32 i32) i32.const 8 i32.const 1 call $log)
        (func (export "update") i32.const 10 i32.const 1 call $log)"#;
    let wasm = module(&["log", "player_number"], body);
    let mut actor = actor(&host, &wasm, vec![at(None, [0.0; 3])]);
    actor.start(frame(&[2, 1]));
    assert!(actor.take_log().lines.is_empty());
    let mut update = |numbers: &[u32]| {
        let mut frame = frame(numbers);
        frame.events = vec![(civbb_script_host::Event::Interact, 0)];
        actor.update(frame);
        assert_eq!(actor.stopped(), None);
        actor.take_log().lines
    };
    assert_eq!(update(&[2, 1]), ["01", "02", "e", "u"]);
    assert_eq!(update(&[1, 2]), ["e", "u"]);
    assert_eq!(update(&[3, 1]), ["03", "12", "e", "u"]);
    assert_eq!(update(&[]), ["11", "13", "e", "u"]);
}

#[test]
fn a_name_is_copied_as_utf16() {
    let copy = |ptr: i32, player: i32| {
        let host = Host::new(patient()).expect("a host");
        let body = format!(
            r#"(func (export "update")
                 i32.const {player} i32.const {ptr} call $player_name
                 i32.const {ptr} i32.const {player} call $player_name_length call $log)"#
        );
        let wasm = module(&["log", "player_name", "player_name_length"], &body);
        let mut actor = actor(&host, &wasm, vec![]);
        let mut frame = frame(&[1]);
        frame.players[0].name = "a\u{1f600}b".into();
        actor.update(frame);
        (actor.stopped().cloned(), actor.take_log().lines)
    };
    assert_eq!(copy(100, 1), (None, vec!["a\u{1f600}b".into()]));
    // Nobody's name is empty.
    assert_eq!(copy(100, 9), (None, vec![String::new()]));
    for (ptr, said) in [(101, "odd address"), (65530, "past the memory")] {
        match copy(ptr, 1).0 {
            Some(Stop::Call(text)) => assert!(text.contains(said), "{text}"),
            other => panic!("{ptr}: {other:?}"),
        }
    }
}

#[test]
fn only_the_local_players_speeds_can_be_set() {
    let set = |player: i32, what: i32, value: &str| {
        format!("i32.const {player} i32.const {what} {value} call $set_player_number")
    };
    let get = |player: i32, what: i32| format!("i32.const {player} i32.const {what} call $player_number");
    let body = format!(
        "call $time_delta f32.const 0 f32.gt if {} {} {} {} {} end
         i32.const 1 {} {} {} call $put",
        set(1, 4, "call $time_delta"),
        set(1, 4, "call $time_delta f32.const 1 f32.add"),
        set(2, 5, "f32.const 9"),
        set(1, 0, "f32.const 9"),
        set(1, 6, "f32.const nan"),
        get(1, 4),
        get(2, 5),
        get(1, 6),
    );
    let imports = ["time_delta", "player_number", "set_player_number"];
    let mut actor = updating(&imports, 1, &body);
    let mut moving = frame(&[1, 2]);
    moving.delta = 2.0;
    actor.update(moving);
    assert_eq!(actor.stopped(), None);
    assert_eq!(actor.take_speeds(), [(4, 3.0)]);
    assert_eq!(actor.take_speeds(), []);
    actor.update(frame(&[1, 2]));
    assert_eq!(seen(&actor, 0), [3.0, 4.0, 2.0]);
    assert_eq!(actor.take_speeds(), []);

    for call in [
        "i32.const 1 i32.const 9 call $player_number drop",
        "i32.const 7 i32.const -1 f32.const 0 call $set_player_number",
    ] {
        let mut actor = updating(&["player_number", "set_player_number"], 1, call);
        actor.update(frame(&[1]));
        assert!(matches!(actor.stopped(), Some(Stop::Call(_))), "{:?}", actor.stopped());
    }
}

#[test]
fn an_unknown_place_is_zero_and_unturned() {
    // Each turn goes into two objects: x, y, z and then w.
    let turn = |player: i32, place: i32, object: i32| {
        format!(
            "i32.const {player} i32.const {place} call $player_turn
             local.set 0 local.set 1 local.set 2 local.set 3
             i32.const {object} local.get 3 local.get 2 local.get 1 call $put
             i32.const {} local.get 0 f32.const 0 f32.const 0 call $put",
            object + 1
        )
    };
    let body = format!(
        "(local f32 f32 f32 f32)
         i32.const 1 i32.const 1 i32.const 16 call $player_point call $put
         i32.const 2 i32.const 1 i32.const 7 call $player_point call $put
         {} {} {}",
        turn(1, 16, 3),
        turn(1, 7, 5),
        turn(9, 16, 7),
    );
    let mut actor = updating(&["player_point", "player_turn"], 8, &body);
    let mut frame = frame(&[1]);
    frame.players[0].places = vec![(16, [1.0, 2.0, 3.0], [0.0, 1.0, 0.0, 0.0])];
    actor.update(frame);
    assert_eq!(actor.stopped(), None);
    assert_eq!((seen(&actor, 0), seen(&actor, 1)), ([1.0, 2.0, 3.0], [0.0; 3]));
    assert_eq!((seen(&actor, 2), seen(&actor, 3)[0]), ([0.0, 1.0, 0.0], 0.0));
    for object in [4, 6] {
        assert_eq!((seen(&actor, object), seen(&actor, object + 1)[0]), ([0.0; 3], 1.0));
    }
}

#[test]
fn who_counts_as_master_can_take_an_object() {
    // A delta of 1 takes object 1 for player 1.
    let body = format!(
        "call $time_delta f32.const 1 f32.eq if i32.const 1 i32.const 1 call $set_owner end
         i32.const 3 {} f32.const 0 f32.const 0 call $put",
        number("i32.const 1 call $owner"),
    );
    let mut actor = updating(&["time_delta", "owner", "set_owner"], 3, &body);
    let mut update = |delta: f32, master: u32| {
        let mut frame = frame(&[1, 2]);
        frame.delta = delta;
        for player in &mut frame.players {
            player.master = player.number == master;
        }
        actor.update(frame);
        assert_eq!(actor.stopped(), None);
        (seen(&actor, 2)[0] as u32, actor.take_owners())
    };
    assert_eq!(update(1.0, 1), (1, vec![(0, 1)]));
    assert_eq!(update(1.0, 1), (1, vec![]));
    assert_eq!(update(0.0, 2), (1, vec![]));
}

#[test]
fn an_object_belongs_to_the_master_until_taken() {
    let set = |handle: i32, player: i32| format!("i32.const {handle} i32.const {player} call $set_owner");
    // A delta of 1 takes object 1 for player 2 (and tries one for nobody), of 2 for player 3 and then 2.
    let body = format!(
        "call $time_delta f32.const 1 f32.eq if {} {} {} end
         call $time_delta f32.const 2 f32.eq if {} {} end
         i32.const 3 {} {} f32.const 0 call $put",
        set(1, 2),
        set(1, 2),
        set(2, 9),
        set(1, 3),
        set(1, 2),
        number("i32.const 1 call $owner"),
        number("i32.const 2 call $owner"),
    );
    let mut actor = updating(&["time_delta", "owner", "set_owner"], 3, &body);
    let mut update = |delta: f32, numbers: &[u32], owners: &[(u32, u32)]| {
        let mut frame = frame(numbers);
        frame.delta = delta;
        frame.owners = owners.to_vec();
        // The lowest number is the master.
        if let Some(first) = frame.players.iter_mut().min_by_key(|p| p.number) {
            first.master = true;
        }
        actor.update(frame);
        assert_eq!(actor.stopped(), None);
        let [first, second, _] = seen(&actor, 2);
        ([first as u32, second as u32], actor.take_owners())
    };
    assert_eq!(update(0.0, &[1, 2, 3], &[]), ([1, 1], vec![]));
    assert_eq!(update(1.0, &[1, 2, 3], &[]), ([2, 1], vec![(0, 2)]));
    assert_eq!(update(1.0, &[1, 2, 3], &[]), ([2, 1], vec![]));
    // The owner left: the master again, and stays so when they are back.
    assert_eq!(update(0.0, &[1, 3], &[]), ([1, 1], vec![]));
    assert_eq!(update(0.0, &[1, 2, 3], &[]), ([1, 1], vec![]));
    assert_eq!(update(2.0, &[1, 2, 3], &[]), ([2, 1], vec![(0, 2)]));
    // What the host says counts; what names no object or player does not.
    let owners = [(0, 3), (1, 9), (99, 2), (u32::MAX, 2)];
    assert_eq!(update(0.0, &[1, 2, 3], &owners), ([3, 1], vec![]));
    assert_eq!(update(0.0, &[2, 3], &[]), ([3, 2], vec![]));
}

#[test]
fn an_owner_of_zero_is_nobodys() {
    let body = format!(
        "i32.const 1 {} f32.const 0 f32.const 0 call $put",
        number("i32.const 1 call $owner")
    );
    let mut actor = updating(&["owner"], 1, &body);
    let mut update = |owners: &[(u32, u32)]| {
        let mut frame = frame(&[1, 2]);
        frame.owners = owners.to_vec();
        actor.update(frame);
        (actor.owner(0), seen(&actor, 0)[0] as u32)
    };
    assert_eq!(update(&[(0, 2)]), (2, 2));
    // The master's again.
    assert_eq!(update(&[(0, 0)]), (1, 1));
}

#[test]
fn the_hosts_owner_wins_over_one_not_yet_taken() {
    let body = "call $time_delta f32.const 1 f32.eq if i32.const 1 i32.const 2 call $set_owner end";
    let mut actor = updating(&["time_delta", "set_owner"], 1, body);
    let mut taking = frame(&[1, 2, 3]);
    taking.delta = 1.0;
    actor.update(taking);
    let mut told = frame(&[1, 2, 3]);
    told.owners = vec![(0, 3)];
    actor.update(told);
    assert_eq!(actor.take_owners(), []);
}

#[test]
fn without_players_everything_is_null() {
    let body = format!(
        "i32.const 1 i32.const 1 call $set_owner
         i32.const 1 i32.const 4 f32.const 9 call $set_player_number
         i32.const 1 {} {} {} call $put
         i32.const 2 {} i32.const 1 i32.const 4 call $player_number {} call $put",
        number("call $player_count"),
        number("i32.const 0 call $player_at"),
        number("i32.const 1 call $owner"),
        number("i32.const 1 call $player_name_length"),
        number("i32.const 0 call $player_at"),
    );
    let imports = [
        "set_owner",
        "set_player_number",
        "player_count",
        "player_at",
        "owner",
        "player_name_length",
        "player_number",
    ];
    let mut actor = updating(&imports, 2, &body);
    actor.update(Frame::default());
    assert_eq!(actor.stopped(), None);
    assert_eq!((seen(&actor, 0), seen(&actor, 1)), ([0.0; 3], [0.0; 3]));
    assert_eq!((actor.take_owners(), actor.take_speeds()), (vec![], vec![]));
}

#[test]
fn player_events_share_the_limits_of_the_update() {
    let limits = Limits {
        update_fuel: 10_000,
        ..patient()
    };
    let host = Host::new(limits).expect("a host");
    // About 4,000 of fuel each.
    let body = r#"(func (export "player_event") (param i32 i32) (local i32)
        (loop $l local.get 2 i32.const 1 i32.add local.tee 2 i32.const 600 i32.lt_u br_if $l))"#;
    let mut actor = actor(&host, &module(&[], body), vec![]);
    actor.update(frame(&[1]));
    actor.update(frame(&[2]));
    assert_eq!(actor.stopped(), None);
    actor.update(frame(&[3, 4, 5, 6, 7, 8]));
    assert_eq!(actor.stopped(), Some(&Stop::Fuel));
}

#[test]
fn what_is_too_much_is_cut() {
    let length = |player: i32| number(&format!("i32.const {player} call $player_name_length"));
    let x = |place: i32| format!("i32.const 1 i32.const {place} call $player_point drop drop");
    let body = format!(
        "i32.const 1 {} {} {} call $put
         i32.const 2 {} {} f32.const 0 call $put
         i32.const 3 {} {} {} call $put",
        number("call $player_count"),
        number("i32.const 127 call $player_at"),
        number("i32.const 128 call $player_at"),
        length(1),
        length(2),
        x(80),
        x(81),
        x(5),
    );
    let imports = ["player_count", "player_at", "player_name_length", "player_point"];
    let mut actor = updating(&imports, 3, &body);
    let numbers: Vec<u32> = (0..=129).rev().collect();
    let mut frame = frame(&numbers);
    for player in &mut frame.players {
        match player.number {
            // The pair would end past the 256th unit.
            1 => player.name = "a".repeat(255) + "\u{1f600}",
            2 => player.name = "a".repeat(300),
            _ => {}
        }
    }
    let one = &mut frame.players[128];
    assert_eq!(one.number, 1);
    // A place that is not finite is left out and takes no room.
    one.places = vec![(5, [f32::NAN, 0.0, 0.0], [0.0; 4])];
    one.places.extend((1..=81).map(|n| (n, [n as f32; 3], [0.0; 4])));
    actor.update(frame);
    assert_eq!(actor.stopped(), None);
    assert_eq!(seen(&actor, 0), [128.0, 128.0, 0.0]);
    assert_eq!(seen(&actor, 1), [255.0, 256.0, 0.0]);
    assert_eq!(seen(&actor, 2), [80.0, 0.0, 5.0]);
}

#[test]
fn a_pulse_is_a_deed_of_a_hand() {
    let pulse = |hand: i32, seconds: &str| {
        format!("i32.const {hand} f32.const {seconds} f32.const 0.5 f32.const 100 call $pulse")
    };
    let body = [
        pulse(1, "2"),
        pulse(0, "2"),
        pulse(3, "2"),
        pulse(2, "inf"),
        pulse(2, "1"),
    ]
    .join(" ");
    let mut actor = updating(&["pulse"], 1, &body);
    actor.update(Frame::default());
    let of = |hand, seconds| Deed::Pulse {
        hand,
        seconds,
        amplitude: 0.5,
        frequency: 100.0,
    };
    assert_eq!(
        actor.scene_mut().components_mut().take_deeds().list,
        [of(1, 2.0), of(2, 1.0)]
    );
}
