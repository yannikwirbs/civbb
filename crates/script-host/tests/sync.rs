//! Synced fields, network events and new owners, as a module's exports and imports tell them (ADRs 0295, 0297).

use civbb_script_host::{Actor, Event, Frame, Host, Limits, Mode, Player, Recipient, Send, Sends, Stop, Synced};

use crate::{actor, at, module, patient, wasm};

/// Players of these numbers; 1 is the local one, `master` the master.
fn frame_of(numbers: &[u32], master: u32) -> Frame {
    let player = |&number: &u32| Player {
        number,
        name: format!("player {number}"),
        local: number == 1,
        master: number == master,
        ..Player::default()
    };
    Frame {
        players: numbers.iter().map(player).collect(),
        ..Frame::default()
    }
}

fn frame(numbers: &[u32]) -> Frame {
    frame_of(numbers, 1)
}

/// The exports that say there are `count` scripts, script `n` on the object whose handle `handle` computes.
fn scripts(count: i32, handle: &str) -> String {
    format!(
        r#"(func (export "scripts") (result i32) i32.const {count})
           (func (export "object_of") (param i32) (result i32) {handle})"#
    )
}

/// Script `n` is on object `n`.
const EACH_ITS_OWN: &str = "local.get 0 i32.const 1 i32.add";

/// `$say(c)` logs one character.
const SAY: &str = "(func $say (param i32) i32.const 0 local.get 0 i32.store16 i32.const 0 i32.const 1 call $log)";

/// An actor over `objects` objects with fuel and time to spare.
fn made(imports: &[&str], objects: usize, body: &str) -> Actor {
    let host = Host::new(patient()).expect("a host");
    actor(&host, &module(imports, body), vec![at(None, [0.0; 3]); objects])
}

fn lines(actor: &mut Actor) -> Vec<String> {
    assert_eq!(actor.stopped(), None);
    actor.take_log().lines
}

fn bad_call(actor: &Actor, said: &str) {
    match actor.stopped() {
        Some(Stop::Call(text)) => assert!(text.contains(said), "{text}"),
        other => panic!("{said}: {other:?}"),
    }
}

#[test]
fn a_state_is_saved_and_loaded_byte_for_byte() {
    // Script 0 saves the 5 bytes at the odd address 1, script 1 what it loaded, at the odd address 101.
    let body = format!(
        r#"(data (i32.const 1) "abc\00\ff")
           (global $len (mut i32) (i32.const 0))
           {}
           (func (export "sync") (param i32) (result i32) local.get 0 i32.const 1 i32.add)
           (func (export "save") (param i32)
             local.get 0 if
               i32.const 101 global.get $len call $state
             else
               i32.const 201 i32.const 1 call $state
               i32.const 1 i32.const 5 call $state
             end)
           (func (export "load") (param i32 i32) local.get 1 global.set $len i32.const 101 call $read_state)"#,
        scripts(
            3,
            "local.get 0 i32.const 2 i32.lt_u if (result i32) local.get 0 i32.const 1 i32.add else i32.const 99 end"
        )
    );
    let mut actor = made(&["state", "read_state"], 2, &body);
    let synced = |script, mode| Synced {
        script,
        object: script,
        mode: Some(mode),
    };
    assert_eq!(actor.scripts(), [synced(0, Mode::Continuous), synced(1, Mode::Manual)]);
    let saved = actor.save(0).expect("a state");
    assert_eq!(saved, b"abc\0\xff");
    let mut arrived = frame(&[1]);
    arrived.states = vec![(9, vec![7]), (1, saved.clone())];
    actor.update(arrived);
    assert_eq!(actor.save(1), Some(saved));
    assert_eq!(actor.save(3), None);
    assert_eq!(actor.stopped(), None);
}

#[test]
fn what_a_script_asks_to_send_is_listed_once() {
    let body = format!(
        r#"(data (i32.const 8) "G\00o\00")
           {}
           (func (export "update")
             i32.const 1 call $request_state i32.const 0 call $request_state i32.const 1 call $request_state
             i32.const 2 call $request_state i32.const -1 call $request_state
             i32.const 1 i32.const 2 i32.const 8 i32.const 2 call $send
             i32.const 2 i32.const 2 i32.const 8 i32.const 2 call $send)"#,
        scripts(2, EACH_ITS_OWN)
    );
    let mut actor = made(&["request_state", "send"], 2, &body);
    actor.update(frame(&[1]));
    assert_eq!(actor.stopped(), None);
    assert_eq!(actor.take_requests(), [1, 0]);
    assert!(actor.take_requests().is_empty());
    let go = Send {
        script: 1,
        target: Recipient::Others,
        name: "Go".into(),
    };
    assert_eq!(
        actor.take_sends(),
        Sends {
            list: vec![go],
            dropped: 0
        }
    );
    assert_eq!(actor.take_sends(), Sends::default());
    actor.update(frame(&[1]));
    assert_eq!(actor.take_requests(), [1, 0]);
}

#[test]
fn state_and_read_state_work_only_where_they_belong() {
    const STATE: &str = "i32.const 0 i32.const 2 call $state";
    const READ: &str = "i32.const 0 call $read_state";
    let run = |export: &str, params: &str, call: &str| {
        let body = format!(
            r#"{} (func (export "{export}") {params} {call})"#,
            scripts(1, EACH_ITS_OWN)
        );
        let mut actor = made(&["state", "read_state"], 1, &body);
        actor.start(frame(&[1]));
        let mut news = frame(&[1, 2]);
        news.events = vec![(Event::Interact, 0)];
        news.states = vec![(0, vec![1])];
        news.received = vec![(0, "x".into())];
        news.owners = vec![(0, 2)];
        actor.update(news);
        let _ = actor.save(0);
        actor
    };
    let two = "(param i32 i32)";
    for (export, params) in [
        ("start", ""),
        ("update", ""),
        ("event", two),
        ("player_event", two),
        ("owned", two),
        ("load", two),
        ("receive", two),
    ] {
        bad_call(&run(export, params, STATE), "not in save");
    }
    for (export, params) in [
        ("start", ""),
        ("update", ""),
        ("event", two),
        ("player_event", two),
        ("owned", two),
        ("save", "(param i32)"),
    ] {
        bad_call(&run(export, params, READ), "not in load or receive");
    }
    bad_call(&run("receive", two, "i32.const 1 call $read_state"), "odd address");
    bad_call(&run("load", two, "i32.const 65536 call $read_state"), "past the memory");
    bad_call(
        &run("save", "(param i32)", "i32.const 65535 i32.const 2 call $state"),
        "past the memory",
    );
    assert_eq!(run("load", two, "i32.const 1 call $read_state").stopped(), None);
}

#[test]
fn a_send_that_is_none_stops_the_module() {
    let send = |target: i32, ptr: i32, len: i32| {
        // No script has the number 7: what is wrong with a send counts all the same.
        let body = format!(
            r#"(func (export "update") i32.const 7 i32.const {target} i32.const {ptr} i32.const {len} call $send)"#
        );
        let mut actor = made(&["send"], 0, &body);
        actor.update(frame(&[1]));
        actor
    };
    assert_eq!(send(3, 0, 256).stopped(), None);
    bad_call(&send(4, 0, 1), "no target");
    bad_call(&send(-1, 0, 1), "no target");
    bad_call(&send(0, 0, 257), "257 units");
    bad_call(&send(0, 1, 1), "odd address");
}

#[test]
fn a_state_too_long_stops_the_module() {
    let saving = |len: i32| {
        let body = format!(
            r#"{} (func (export "save") (param i32) i32.const 0 i32.const {len} call $state)
               (func (export "load") (param i32 i32) unreachable)"#,
            scripts(1, EACH_ITS_OWN)
        );
        let mut actor = made(&["state"], 1, &body);
        let saved = actor.save(0).map(|s| s.len());
        (actor, saved)
    };
    let (mut fits, saved) = saving(8192);
    assert_eq!((fits.stopped(), saved), (None, Some(8192)));
    // One that long from outside is left out.
    let mut long = frame(&[1]);
    long.states = vec![(0, vec![0; 8193])];
    fits.update(long);
    assert_eq!(fits.stopped(), None);
    let (long, saved) = saving(8193);
    assert_eq!(saved, None);
    bad_call(&long, "more than 8192");
}

#[test]
fn a_frame_brings_its_news_in_order() {
    let body = format!(
        r#"{SAY} {}
           (func (export "player_event") (param i32 i32) i32.const 112 call $say)
           (func (export "owned") (param i32 i32) i32.const 111 call $say)
           (func (export "load") (param i32 i32) i32.const 108 call $say)
           (func (export "receive") (param i32 i32) i32.const 100 call $read_state i32.const 100 local.get 1 call $log)
           (func (export "event") (param i32 i32) i32.const 101 call $say)
           (func (export "update") i32.const 117 call $say)"#,
        scripts(1, EACH_ITS_OWN)
    );
    let mut actor = made(&["log", "read_state"], 1, &body);
    actor.update(frame(&[1, 2]));
    assert_eq!(lines(&mut actor), ["p", "p", "u"]);
    let mut news = frame(&[1, 2, 3]);
    news.owners = vec![(0, 2)];
    news.states = vec![(0, vec![1]), (1, vec![1])];
    news.received = vec![(0, "r\u{1f600}".into()), (9, "y".into()), (0, "z".repeat(257))];
    news.events = vec![(Event::Interact, 0)];
    actor.update(news);
    assert_eq!(lines(&mut actor), ["p", "o", "l", "r\u{1f600}", "e", "u"]);
}

/// Logs the object's handle and the player as two digits.
const OWNED: &str = r#"(func (export "owned") (param i32 i32)
    i32.const 0 local.get 0 i32.const 48 i32.add i32.store16
    i32.const 2 local.get 1 i32.const 48 i32.add i32.store16
    i32.const 0 i32.const 2 call $log)"#;

#[test]
fn a_new_owner_is_told_once_also_when_the_module_took_the_object_itself() {
    // Two scripts on object 1, one on object 2. A delta of 1 takes object 1 for player 2; who hears of it takes
    // object 2 for player 3.
    let body = format!(
        r#"{}
           (func (export "owned") (param i32 i32)
             i32.const 0 local.get 0 i32.const 48 i32.add i32.store16
             i32.const 2 local.get 1 i32.const 48 i32.add i32.store16
             i32.const 0 i32.const 2 call $log
             local.get 0 i32.const 1 i32.eq if i32.const 2 i32.const 3 call $set_owner end)
           (func (export "update") call $time_delta f32.const 1 f32.eq if i32.const 1 i32.const 2 call $set_owner end)"#,
        scripts(
            3,
            "local.get 0 i32.const 2 i32.lt_u if (result i32) i32.const 1 else i32.const 2 end"
        )
    );
    let mut actor = made(&["log", "time_delta", "set_owner"], 2, &body);
    let mut update = |delta: f32| {
        let mut frame = frame(&[1, 2, 3]);
        frame.delta = delta;
        actor.update(frame);
        lines(&mut actor)
    };
    assert!(update(0.0).is_empty());
    assert!(update(1.0).is_empty());
    assert_eq!(update(1.0), ["12"]);
    assert_eq!(update(0.0), ["23"]);
    assert!(update(0.0).is_empty());
}

#[test]
fn when_the_master_leaves_the_new_one_is_told_for_what_nobody_took() {
    let body = format!("{} {OWNED}", scripts(2, EACH_ITS_OWN));
    let mut actor = made(&["log"], 2, &body);
    let mut taken = frame(&[1, 2, 3]);
    taken.owners = vec![(1, 3)];
    actor.update(taken);
    assert!(lines(&mut actor).is_empty());
    actor.update(frame_of(&[2, 3], 2));
    assert_eq!(lines(&mut actor), ["12"]);
}

#[test]
fn the_first_owners_are_no_news() {
    let body = format!("{} {OWNED}", scripts(1, EACH_ITS_OWN));
    for first in [frame(&[1, 2]), Frame::default()] {
        let mut actor = made(&["log"], 1, &body);
        actor.start(first);
        actor.update(frame(&[1, 2]));
        assert!(lines(&mut actor).is_empty());
        // From then on they are.
        actor.update(frame_of(&[1, 2], 2));
        assert_eq!(lines(&mut actor), ["12"]);
    }
}

/// Sends "a" to all, "b" to the owner, "c" to the others and "d" to itself when the delta is 1, and logs what it gets.
fn echoing(handle: &str) -> Actor {
    let body = format!(
        r#"(data (i32.const 8) "a\00b\00c\00d\00")
           {}
           (func $to (param i32) i32.const 0 local.get 0 local.get 0 i32.const 2 i32.mul i32.const 8 i32.add i32.const 1 call $send)
           (func (export "receive") (param i32 i32) i32.const 100 call $read_state i32.const 100 local.get 1 call $log)
           (func (export "update")
             call $time_delta f32.const 1 f32.eq if i32.const 0 call $to i32.const 1 call $to i32.const 2 call $to i32.const 3 call $to end)"#,
        scripts(1, handle)
    );
    made(&["log", "read_state", "send", "time_delta"], 1, &body)
}

#[test]
fn an_event_to_oneself_comes_back_in_the_next_frame() {
    let send = |target, name: &str| Send {
        script: 0,
        target,
        name: name.into(),
    };
    let to_others = [send(Recipient::All, "a"), send(Recipient::Others, "c")];
    let to_owner = [to_others[0].clone(), send(Recipient::Owner, "b"), to_others[1].clone()];
    // A script without an object has no owner.
    for (handle, players, owners, back, out) in [
        (EACH_ITS_OWN, &[1][..], &[][..], &["a", "b", "d"][..], &to_others[..]),
        (EACH_ITS_OWN, &[1, 2], &[(0, 2)], &["a", "d"], &to_owner[..]),
        (EACH_ITS_OWN, &[], &[], &["a", "b", "d"], &to_others[..]),
        ("i32.const 0", &[1, 2], &[(0, 2)], &["a", "b", "d"], &to_others[..]),
    ] {
        let mut actor = echoing(handle);
        let mut sending = frame(players);
        sending.delta = 1.0;
        sending.owners = owners.to_vec();
        actor.update(sending);
        assert!(lines(&mut actor).is_empty());
        assert_eq!(actor.take_sends().list, out);
        let mut next = frame(players);
        next.received = vec![(0, "e".into())];
        actor.update(next);
        assert_eq!(lines(&mut actor), [back, &["e"]].concat());
        actor.update(frame(players));
        assert!(lines(&mut actor).is_empty());
    }
}

#[test]
fn sends_have_a_limit() {
    // Sends 300 times to the target the delta names, and puts on object 1 how many came.
    let body = format!(
        r#"(data (i32.const 8) "a\00")
           (global $got (mut i32) (i32.const 0))
           {}
           (func (export "receive") (param i32 i32) global.get $got i32.const 1 i32.add global.set $got)
           (func (export "update") (local i32)
             call $time_delta f32.const 0 f32.gt if
               (loop $l
                 i32.const 0 call $time_delta i32.trunc_f32_s i32.const 8 i32.const 1 call $send
                 local.get 0 i32.const 1 i32.add local.tee 0 i32.const 300 i32.lt_u br_if $l)
             end
             i32.const 1 global.get $got f32.convert_i32_s f32.const 0 f32.const 0 call $set_local_position)"#,
        scripts(1, EACH_ITS_OWN)
    );
    let mut actor = made(&["send", "time_delta", "set_local_position"], 1, &body);
    let update = |actor: &mut Actor, delta: f32| {
        let mut frame = frame(&[1]);
        frame.delta = delta;
        actor.update(frame);
        assert_eq!(actor.stopped(), None);
        actor.scene().object(0).expect("it").local.translation[0]
    };
    update(&mut actor, 2.0);
    let sends = actor.take_sends();
    assert_eq!((sends.list.len(), sends.dropped), (256, 44));
    // Not taken, the list grows no longer.
    update(&mut actor, 2.0);
    update(&mut actor, 2.0);
    let sends = actor.take_sends();
    assert_eq!((sends.list.len(), sends.dropped), (256, 344));
    update(&mut actor, 3.0);
    assert_eq!(update(&mut actor, 0.0), 256.0);
}

#[test]
fn a_module_without_the_exports_syncs_nothing() {
    let mut actor = made(&[], 1, r#"(func (export "update"))"#);
    assert_eq!(actor.scripts(), []);
    let mut news = frame(&[1]);
    news.states = vec![(0, vec![1])];
    news.received = vec![(0, "x".into())];
    actor.update(news);
    actor.update(frame_of(&[1, 2], 2));
    assert_eq!((actor.save(0), actor.stopped()), (None, None));

    // Scripts that have none of the others.
    let mut actor = made(&[], 1, &scripts(1, EACH_ITS_OWN));
    assert_eq!(actor.scripts().first().map(|s| s.mode), Some(None));
    let mut news = frame(&[1]);
    news.states = vec![(0, vec![1])];
    news.received = vec![(0, "x".into())];
    actor.update(news);
    actor.update(frame_of(&[1, 2], 2));
    assert_eq!((actor.save(0), actor.stopped()), (None, None));

    let host = Host::new(patient()).expect("a host");
    let wrong = wasm(r#"(module (memory (export "memory") 1) (func (export "save") (param i32 i32)))"#);
    let error = host.load(&wrong, None).expect_err("refused").to_string();
    assert!(error.contains("`save`"), "{error}");
}

#[test]
fn saving_leaves_the_starts_fuel_alone() {
    let host = Host::new(Limits {
        start_fuel: 100_000,
        update_fuel: 10_000,
        ..patient()
    })
    .expect("a host");
    // `start` needs about 60,000.
    let body = format!(
        r#"{} (func (export "save") (param i32) i32.const 0 i32.const 1 call $state)
           (func (export "start") (local i32)
             (loop $l local.get 0 i32.const 1 i32.add local.tee 0 i32.const 9000 i32.lt_u br_if $l))"#,
        scripts(1, EACH_ITS_OWN)
    );
    let mut actor = actor(&host, &module(&["state"], &body), vec![at(None, [0.0; 3])]);
    assert_eq!(actor.scripts().len(), 1);
    assert!(actor.save(0).is_some());
    actor.start(Frame::default());
    assert_eq!(actor.stopped(), None);
}

#[test]
fn who_leaves_still_has_a_name_while_it_is_told() {
    // Logs the name of player 2 and whether they are valid, in `player_event` and in `update`.
    let body = r#"
        (func $who
          i32.const 2 i32.const 100 call $player_name
          i32.const 100 i32.const 2 call $player_name_length call $log
          i32.const 0 i32.const 2 i32.const 0 call $player_number i32.trunc_f32_s i32.const 48 i32.add i32.store16
          i32.const 0 i32.const 1 call $log)
        (func (export "player_event") (param i32 i32) local.get 0 if call $who end)
        (func (export "update") call $who)"#;
    let mut actor = made(&["log", "player_name", "player_name_length", "player_number"], 0, body);
    actor.start(frame(&[1, 2]));
    actor.update(frame(&[1, 2]));
    assert_eq!(lines(&mut actor), ["player 2", "1"]);
    actor.update(frame(&[1]));
    assert_eq!(lines(&mut actor), ["player 2", "0", "", "0"]);
}
