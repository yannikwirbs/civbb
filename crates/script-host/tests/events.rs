//! What a player does to an object reaches the module's `event`.

use civbb_script_host::{Event, Frame, Host, Stop};

use crate::{actor, at, module, patient};

fn frame(events: &[(Event, u32)]) -> Frame {
    Frame {
        events: events.to_vec(),
        ..Frame::default()
    }
}

#[test]
fn events_come_in_order_before_the_update() {
    let host = Host::new(patient()).expect("a host");
    // Each event makes the object's x ten times itself plus the event's number + 1; the update adds a half.
    let body = r#"
        (func (export "event") (param i32 i32) (local $x f32)
          local.get 1 call $local_position drop drop local.set $x
          local.get 1
          local.get $x f32.const 10 f32.mul local.get 0 i32.const 1 i32.add f32.convert_i32_s f32.add
          f32.const 0 f32.const 0 call $set_local_position)
        (func (export "update") (local $x f32)
          i32.const 2 call $local_position drop drop local.set $x
          i32.const 2 local.get $x f32.const 0.5 f32.add f32.const 0 f32.const 0 call $set_local_position)"#;
    let wasm = module(&["local_position", "set_local_position"], body);
    let mut actor = actor(&host, &wasm, vec![at(None, [0.0; 3]), at(None, [0.0; 3])]);
    let all = [
        (Event::Interact, 1),
        (Event::Pickup, 1),
        (Event::Drop, 1),
        (Event::PickupUseDown, 1),
        (Event::PickupUseUp, 1),
        (Event::Pickup, 0),
        // No such object: not the module's fault.
        (Event::Pickup, 2),
        (Event::Pickup, u32::MAX),
    ];
    actor.update(frame(&all));
    assert_eq!(actor.stopped(), None);
    let x = |i| actor.scene().object(i).expect("it").local.translation[0];
    assert_eq!((x(0), x(1)), (2.0, 12345.5));
}

#[test]
fn events_share_the_limits_of_the_update() {
    let limits = civbb_script_host::Limits {
        update_fuel: 10_000,
        ..patient()
    };
    let host = Host::new(limits).expect("a host");
    // About 4,000 of fuel each.
    let body = r#"(func (export "event") (param i32 i32) (local i32)
        (loop $l local.get 2 i32.const 1 i32.add local.tee 2 i32.const 600 i32.lt_u br_if $l))"#;
    let mut actor = actor(&host, &module(&[], body), vec![at(None, [0.0; 3])]);
    for _ in 0..10 {
        actor.update(frame(&[(Event::Interact, 0)]));
    }
    assert_eq!(actor.stopped(), None);
    actor.update(frame(&[(Event::Interact, 0); 10]));
    assert_eq!(actor.stopped(), Some(&Stop::Fuel));
}

#[test]
fn wants_says_which_events_an_object_has() {
    let host = Host::new(patient()).expect("a host");
    let objects = || vec![at(None, [0.0; 3]), at(None, [0.0; 3])];
    // The handle's bits, so that both objects answer differently.
    let body = r#"(func (export "wants") (param i32) (result i32) local.get 0 i32.const 8 i32.mul)"#;
    let mut asked = actor(&host, &module(&[], body), objects());
    assert_eq!(
        (asked.wants(0), asked.wants(1), asked.wants(2), asked.wants(u32::MAX)),
        (8, 16, 0, 0)
    );
    assert_eq!(asked.stopped(), None);

    let mut without = actor(&host, &module(&[], ""), objects());
    assert_eq!(without.wants(0), 0);
    assert_eq!(without.stopped(), None);

    let body = r#"(func (export "wants") (param i32) (result i32) unreachable)"#;
    let mut trapping = actor(&host, &module(&[], body), objects());
    assert_eq!(trapping.wants(0), 0);
    assert!(
        matches!(trapping.stopped(), Some(Stop::Trap(_))),
        "{:?}",
        trapping.stopped()
    );
}

#[test]
fn wants_leaves_the_start_its_fuel() {
    let limits = civbb_script_host::Limits {
        update_fuel: 1_000,
        ..patient()
    };
    let host = Host::new(limits).expect("a host");
    // `start` needs more than an update's fuel.
    let body = r#"(func (export "start") (local i32)
            (loop $l local.get 0 i32.const 1 i32.add local.tee 0 i32.const 1000 i32.lt_u br_if $l))
        (func (export "wants") (param i32) (result i32) i32.const 1)"#;
    let mut actor = actor(&host, &module(&[], body), vec![at(None, [0.0; 3])]);
    assert_eq!(actor.wants(0), 1);
    actor.start(frame(&[]));
    assert_eq!(actor.stopped(), None);
}

#[test]
fn a_module_without_events_ignores_them() {
    let host = Host::new(patient()).expect("a host");
    let mut actor = actor(&host, &module(&[], ""), vec![at(None, [0.0; 3])]);
    actor.update(frame(&[(Event::Interact, 0)]));
    assert_eq!(actor.stopped(), None);
}
