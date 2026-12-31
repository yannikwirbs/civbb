//! Modules that break the limits are stopped, each for the reason meant.

use std::time::{Duration, Instant};

use civbb_script_host::{Actor, Frame, Host, Limits, Scene, Stop};

use crate::{actor, at, module, patient, wasm};

const FOREVER: &str = "(loop $l br $l)";

fn update(body: &str) -> Vec<u8> {
    module(&[], &format!(r#"(func (export "update") {body})"#))
}

/// Runs one update of a module with these imports over one object and says why it was stopped.
fn stop_of(host: &Host, wasm: &[u8]) -> Option<Stop> {
    let mut actor = actor(host, wasm, vec![at(None, [0.0; 3])]);
    actor.update(Frame::default());
    actor.stopped().cloned()
}

#[test]
fn one_that_loops_forever_is_stopped() {
    let host = Host::new(patient()).unwrap();
    let mut looping = actor(&host, &update(FOREVER), vec![]);
    let goes_on = module(
        &["set_local_position"],
        r#"(func (export "update") i32.const 1 f32.const 1 f32.const 1 f32.const 1 call $set_local_position)"#,
    );
    let mut other = actor(&host, &goes_on, vec![at(None, [0.0; 3])]);
    looping.update(Frame::default());
    assert_eq!(looping.stopped(), Some(&Stop::Fuel));
    let since = Instant::now();
    for _ in 0..10_000 {
        looping.update(Frame::default());
    }
    assert!(since.elapsed() < Duration::from_secs(1));
    other.update(Frame::default());
    assert_eq!(other.stopped(), None);
    assert_eq!(other.scene_mut().take_changed(), [0]);
}

#[test]
fn fuel_is_set_anew_for_every_update() {
    let host = Host::new(Limits {
        update_fuel: 10_000,
        ..patient()
    })
    .unwrap();
    let counted =
        update("(local i32) (loop $l local.get 0 i32.const 1 i32.add local.tee 0 i32.const 1000 i32.lt_u br_if $l)");
    let mut actor = actor(&host, &counted, vec![]);
    for _ in 0..100 {
        actor.update(Frame::default());
    }
    assert_eq!(actor.stopped(), None);
}

#[test]
fn one_that_stays_in_cheap_heavy_instructions_is_stopped_by_time() {
    let host = Host::new(Limits {
        update_fuel: u64::MAX / 2,
        slack: Duration::ZERO,
        ..Limits::default()
    })
    .unwrap();
    let filling = wasm(
        r#"(module (memory (export "memory") 256)
             (func (export "update") (loop $l i32.const 0 i32.const 7 i32.const 16777216 memory.fill br $l)))"#,
    );
    let mut actor = actor(&host, &filling, vec![]);
    let since = Instant::now();
    actor.update(Frame::default());
    assert_eq!(actor.stopped(), Some(&Stop::Time));
    assert!(since.elapsed() < Duration::from_secs(1), "{:?}", since.elapsed());
}

#[test]
fn one_that_is_late_in_every_call_is_stopped_once_its_slack_is_used() {
    let host = Host::new(Limits {
        update_fuel: u64::MAX / 2,
        update_time: Duration::ZERO,
        slack: Duration::from_millis(500),
        ..Limits::default()
    })
    .unwrap();
    // The epoch is looked at before a fill, not after it: an update has to outlast a tick between the first and the last.
    let fills = "i32.const 0 i32.const 7 i32.const 16777216 memory.fill ".repeat(16);
    let filling = wasm(&format!(
        r#"(module (memory (export "memory") 256) (func (export "update") {fills}))"#
    ));
    let mut actor = actor(&host, &filling, vec![]);
    let since = Instant::now();
    let mut updates = 0;
    while actor.stopped().is_none() && since.elapsed() < Duration::from_secs(20) {
        actor.update(Frame::default());
        updates += 1;
    }
    assert_eq!(actor.stopped(), Some(&Stop::Time));
    assert!(updates > 1, "{updates} updates");
    assert!(since.elapsed() >= Duration::from_millis(400), "{:?}", since.elapsed());
}

#[test]
fn quick_calls_between_its_late_updates_give_it_no_time_back() {
    let host = Host::new(Limits {
        update_fuel: u64::MAX / 2,
        update_time: Duration::from_millis(5),
        ..Limits::default()
    })
    .unwrap();
    let fills = "i32.const 0 i32.const 7 i32.const 16777216 memory.fill ".repeat(16);
    let filling = wasm(&format!(
        r#"(module (memory (export "memory") 256) (func (export "update") {fills})
             (func (export "wants") (param i32) (result i32) i32.const 0))"#
    ));
    let mut actor = actor(&host, &filling, vec![at(None, [0.0; 3])]);
    let since = Instant::now();
    while actor.stopped().is_none() && since.elapsed() < Duration::from_secs(20) {
        actor.update(Frame::default());
        // Were each to give back its 5 ms, these would refill the whole slack.
        for _ in 0..500 {
            actor.wants(0);
        }
    }
    assert_eq!(actor.stopped(), Some(&Stop::Time));
}

#[test]
fn one_that_asks_for_too_much_memory_is_stopped() {
    let host = Host::new(patient()).unwrap();
    let refused = |text: &str| host.load(&wasm(text), None).unwrap_err().to_string();
    let declared = refused(r#"(module (memory (export "memory") 257))"#);
    assert!(declared.contains("bytes of memory"), "{declared}");
    let table = refused(r#"(module (memory (export "memory") 1) (table 10001 funcref))"#);
    assert!(table.contains("elements"), "{table}");

    assert_eq!(
        stop_of(&host, &update("i32.const 256 memory.grow drop")),
        Some(Stop::Memory)
    );
    assert_eq!(
        stop_of(
            &host,
            &update("i32.const 255 memory.grow i32.const 1 i32.ne if unreachable end")
        ),
        None
    );
    let grown = module(
        &[],
        r#"(table 1 funcref) (func (export "update") ref.null func i32.const 10000 table.grow drop)"#,
    );
    assert_eq!(stop_of(&host, &grown), Some(Stop::Memory));
    // Past the module's own maximum, growing fails as Wasm says and the module goes on.
    let own = wasm(
        r#"(module (memory (export "memory") 1 2)
             (func (export "update") i32.const 1000 memory.grow i32.const -1 i32.ne if unreachable end))"#,
    );
    assert_eq!(stop_of(&host, &own), None);
}

#[test]
fn endless_recursion_is_stopped() {
    let host = Host::new(patient()).unwrap();
    let recursing = module(&[], r#"(func $f call $f) (export "update" (func $f))"#);
    assert_eq!(stop_of(&host, &recursing), Some(Stop::Stack));
}

#[test]
fn unreachable_and_null_handles_are_stopped() {
    let host = Host::new(patient()).unwrap();
    let trap = stop_of(&host, &update("unreachable"));
    assert!(
        matches!(&trap, Some(Stop::Trap(text)) if text.contains("unreachable")),
        "{trap:?}"
    );
    for handle in [0, 2, -1, 1 << 20] {
        let body = format!(r#"(func (export "update") i32.const {handle} i32.const 0 call $set_active)"#);
        let stop = stop_of(&host, &module(&["set_active"], &body));
        assert_eq!(
            stop,
            Some(Stop::Call(format!("set_active: handle {handle} names no object")))
        );
    }
}

#[test]
fn a_start_section_and_start_run_under_the_limits_of_start() {
    let host = Host::new(Limits {
        start_fuel: 100_000,
        ..patient()
    })
    .unwrap();
    let section = module(&[], &format!("(func $f {FOREVER}) (start $f)"));
    let loaded = host.load(&section, None).unwrap();
    let error = Actor::new(&host, &loaded, Scene::default(), 0)
        .err()
        .expect("stopped")
        .to_string();
    assert!(error.contains("out of fuel"), "{error}");

    let started = module(&[], &format!(r#"(func (export "start") {FOREVER})"#));
    let mut actor = actor(&host, &started, vec![]);
    actor.start(Frame::default());
    assert_eq!(actor.stopped(), Some(&Stop::Fuel));

    let writes = module(
        &["set_local_position"],
        "(func $f i32.const 1 f32.const 1 f32.const 0 f32.const 0 call $set_local_position) (start $f)",
    );
    let actor = crate::actor(&host, &writes, vec![at(None, [0.0; 3])]);
    assert_eq!(actor.scene().object(0).unwrap().local.translation, [1.0, 0.0, 0.0]);
}

#[test]
fn an_actor_can_move_to_another_thread() {
    fn send<T: Send>() {}
    send::<Actor>();
}
