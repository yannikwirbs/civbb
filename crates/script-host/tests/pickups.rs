//! What a module reads of the things hands hold, and what it can say to them (ADR 0303).

use civbb_format::math::Transform;
use civbb_script_host::{Actor, Deed, Event, Frame, Host, Kind, Player, Property, Scene, Stop, Target, Value};

use crate::{at, module, patient};

/// An actor over object 1 with a pickup, its child, object 2, and object 3 without one.
fn with(imports: &[&str], body: &str) -> Actor {
    let host = Host::new(patient()).expect("a host");
    let loaded = host.load(&module(imports, body), None).expect("loads");
    let objects = vec![at(None, [0.0; 3]), at(Some(0), [0.0, 1.0, 0.0]), at(None, [0.0; 3])];
    let pickup = Kind::Pickup.bit();
    let scene = Scene::new(objects)
        .and_then(|s| s.with_components(vec![pickup, pickup, 0], vec![]))
        .expect("a scene");
    Actor::new(&host, &loaded, scene, 1).expect("an actor")
}

/// An actor that logs holder and hand of object `h` in `event` and in `update`.
fn watching() -> Actor {
    with(
        &["get_number", "log"],
        r#"(func $say (param i32) i32.const 0 local.get 0 i32.const 48 i32.add i32.store16
             i32.const 0 i32.const 1 call $log)
           (func $held (param i32)
             local.get 0 i32.const 23 call $get_number i32.trunc_f32_s call $say
             local.get 0 i32.const 24 call $get_number i32.trunc_f32_s call $say)
           (func (export "event") (param i32 i32) local.get 1 call $held)
           (func (export "update") i32.const 1 call $held)"#,
    )
}

/// The lines since they were last taken, one after the other.
fn said(actor: &mut Actor) -> String {
    assert_eq!(actor.stopped(), None);
    actor.take_log().lines.concat()
}

/// A frame with players 1, the local one, and 2.
fn frame() -> Frame {
    Frame {
        players: [1, 2]
            .map(|number| Player {
                number,
                local: number == 1,
                master: number == 1,
                ..Player::default()
            })
            .into(),
        ..Frame::default()
    }
}

fn to(translation: [f32; 3]) -> Transform {
    Transform {
        translation,
        ..Transform::IDENTITY
    }
}

fn get(actor: &Actor, object: u32, property: Property) -> Option<Value> {
    actor.scene().components().get(&Target::Property(object, property))
}

#[test]
fn what_a_hand_moves_is_where_the_script_reads_it_and_no_change_of_its() {
    // Logs the x of the object and of its child, both in the world.
    let read = "i32.const 1 call $position drop drop i32.trunc_f32_s call $say
                i32.const 2 call $position drop drop i32.trunc_f32_s call $say";
    let mut actor = with(
        &["position", "log"],
        &format!(
            r#"(func $say (param i32) i32.const 0 local.get 0 i32.const 48 i32.add i32.store16
                 i32.const 0 i32.const 1 call $log)
               (func (export "start") {read}) (func (export "update") {read})"#
        ),
    );
    let moved = |x: f32| Frame {
        moved: vec![(0, to([x, 0.0, 0.0])), (7, to([9.0; 3]))],
        ..frame()
    };
    actor.start(moved(3.0));
    assert_eq!(said(&mut actor), "33");
    actor.update(moved(5.0));
    assert_eq!(said(&mut actor), "55");
    assert!(actor.scene_mut().take_changed().is_empty());
}

#[test]
fn a_hand_does_not_hide_what_a_script_changed() {
    let mut actor = with(
        &["set_active"],
        r#"(func (export "start") i32.const 1 i32.const 0 call $set_active)"#,
    );
    actor.start(frame());
    actor.update(Frame {
        moved: vec![(0, to([1.0; 3]))],
        ..frame()
    });
    assert_eq!(actor.scene_mut().take_changed(), [0]);
    assert!(!actor.scene().object(0).expect("it").active);
}

#[test]
fn who_holds_is_read_and_ends_with_the_list() {
    let mut actor = watching();
    actor.update(Frame {
        owners: vec![(0, 2)],
        held: vec![(0, 2, 2)],
        events: vec![(Event::Pickup, 0)],
        ..frame()
    });
    assert_eq!(said(&mut actor), "2222");
    assert_eq!(actor.owner(0), 2);
    actor.update(Frame {
        events: vec![(Event::Drop, 0)],
        ..frame()
    });
    assert_eq!(said(&mut actor), "0000");

    // A player who is not there, a hand that is none, and of two entries the last.
    for (held, seen) in [
        (vec![(0, 3, 1)], "00"),
        (vec![(0, 1, 3)], "00"),
        (vec![(0, 1, 0)], "00"),
        (vec![(0, 1, 1), (0, 2, 2)], "22"),
    ] {
        actor.update(Frame { held, ..frame() });
        assert_eq!(said(&mut actor), seen);
    }
    // An object without a pickup, and one past the objects.
    actor.update(Frame {
        held: vec![(2, 1, 1), (9, 1, 1), (1, 1, 1)],
        ..frame()
    });
    assert_eq!(said(&mut actor), "00");
    assert_eq!(get(&actor, 2, Property::Holder), None);
    assert_eq!(get(&actor, 1, Property::Holder), Some(Value::Number(1.0)));
    assert_eq!(actor.scene_mut().components_mut().take_changes(), []);
}

#[test]
fn a_script_cannot_say_who_holds() {
    for property in [Property::Holder, Property::Hand] {
        let n = property as u32;
        let mut actor = with(
            &["set_number"],
            &format!(r#"(func (export "update") i32.const 1 i32.const {n} f32.const 1 call $set_number)"#),
        );
        actor.update(frame());
        assert!(matches!(actor.stopped(), Some(Stop::Call(_))), "{:?}", actor.stopped());
        let target = Target::Property(0, property);
        assert!(!actor.scene_mut().components_mut().set(&target, Value::Number(1.0)));
        assert_eq!(get(&actor, 0, property), Some(Value::Number(0.0)));
    }
}

#[test]
fn drop_is_a_deed() {
    let body = |object: u32| format!(r#"(func (export "update") i32.const {object} call $drop)"#);
    let mut actor = with(&["drop"], &body(1));
    actor.update(frame());
    assert_eq!(actor.stopped(), None);
    assert_eq!(actor.scene_mut().components_mut().take_deeds().list, [Deed::Drop(0)]);
    let mut actor = with(&["drop"], &body(3));
    actor.update(frame());
    assert!(matches!(actor.stopped(), Some(Stop::Call(_))), "{:?}", actor.stopped());
}
