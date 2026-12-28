//! What a module does to the scene, and what it reads back.

use civbb_format::math::Transform;
use civbb_script_host::{Frame, Host, Input, MAX_DEPTH, Object, Scene};

use crate::{actor, at, module, patient};

fn frame(delta: f32) -> Frame {
    Frame {
        delta,
        ..Frame::default()
    }
}

fn close(a: &[f32], b: &[f32]) {
    assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4), "{a:?} is not {b:?}");
}

#[test]
fn a_module_moves_an_object() {
    let wasm = module(
        &["set_local_position", "local_position", "time_delta"],
        r#"(func (export "start") i32.const 1 f32.const 1 f32.const 2 f32.const 3 call $set_local_position)
           (func (export "update") (local $x f32) (local $y f32) (local $z f32)
             i32.const 1 call $local_position local.set $z local.set $y local.set $x
             i32.const 1 local.get $x call $time_delta f32.add local.get $y local.get $z call $set_local_position
             i32.const 1 local.get $x call $time_delta f32.add local.get $y local.get $z call $set_local_position)"#,
    );
    let host = Host::new(patient()).unwrap();
    let mut actor = actor(&host, &wasm, vec![at(None, [0.0; 3]), at(Some(0), [0.0, 1.0, 0.0])]);
    actor.start(Frame::default());
    assert_eq!(actor.scene_mut().take_changed(), [0]);
    for _ in 0..10 {
        actor.update(frame(0.5));
        assert_eq!(actor.scene_mut().take_changed(), [0]);
    }
    assert_eq!(actor.stopped(), None);
    assert_eq!(actor.scene().object(0).unwrap().local.translation, [6.0, 2.0, 3.0]);
    assert_eq!(actor.scene().position(1), Some([6.0, 3.0, 3.0]));
}

#[test]
fn what_is_set_is_read_back_at_once() {
    // What is read goes to objects 3 (local) and 4 (world), where the test can see it.
    let wasm = module(
        &[
            "set_local_position",
            "local_position",
            "set_local_rotation",
            "local_rotation",
            "position",
        ],
        r#"(func (export "update") (local $x f32) (local $y f32) (local $z f32) (local $w f32)
             i32.const 1 f32.const 0.1 f32.const -0.0 f32.const 1e-40 call $set_local_position
             i32.const 1 call $local_position local.set $z local.set $y local.set $x
             i32.const 3 local.get $x local.get $y local.get $z call $set_local_position
             i32.const 3 f32.const 0.1 f32.const 0.2 f32.const 0.3 f32.const 0.4 call $set_local_rotation
             i32.const 3 call $local_rotation local.set $w local.set $z local.set $y local.set $x
             i32.const 4 local.get $x local.get $y local.get $z local.get $w call $set_local_rotation
             i32.const 2 call $position local.set $z local.set $y local.set $x
             i32.const 4 local.get $x local.get $y local.get $z call $set_local_position)"#,
    );
    let host = Host::new(patient()).unwrap();
    let objects = vec![
        at(None, [5.0; 3]),
        at(Some(0), [1.0, 0.0, 0.0]),
        at(None, [0.0; 3]),
        at(None, [0.0; 3]),
    ];
    let mut actor = actor(&host, &wasm, objects);
    actor.update(Frame::default());
    assert_eq!(actor.stopped(), None);
    let local = |i| actor.scene().object(i).unwrap().local;
    assert_eq!(
        local(2).translation.map(f32::to_bits),
        [0.1f32, -0.0, 1e-40].map(f32::to_bits)
    );
    assert_eq!(local(3).rotation, [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(local(3).translation, [1.1, -0.0, 1e-40]);
}

#[test]
fn world_values_go_through_turned_and_scaled_parents() {
    // Sets world position and rotation under a parent, reads them back into objects 3 and 4.
    let wasm = module(
        &[
            "set_position",
            "position",
            "set_rotation",
            "rotation",
            "set_local_position",
            "set_local_rotation",
            "point_to_world",
            "point_to_local",
            "vector_to_world",
            "vector_to_local",
        ],
        r#"(func (export "update") (local $x f32) (local $y f32) (local $z f32) (local $w f32)
             i32.const 2 f32.const 1 f32.const 2 f32.const 3 call $set_position
             i32.const 2 call $position local.set $z local.set $y local.set $x
             i32.const 3 local.get $x local.get $y local.get $z call $set_local_position
             i32.const 2 f32.const 0 f32.const 0 f32.const 1 f32.const 0 call $set_rotation
             i32.const 2 call $rotation local.set $w local.set $z local.set $y local.set $x
             i32.const 3 local.get $x local.get $y local.get $z local.get $w call $set_local_rotation
             i32.const 2 i32.const 2 f32.const 4 f32.const 5 f32.const 6 call $point_to_world call $point_to_local
             local.set $z local.set $y local.set $x
             i32.const 4 local.get $x local.get $y local.get $z call $set_local_position
             i32.const 1 f32.const 1 f32.const 0 f32.const 0 call $vector_to_world
             local.set $z local.set $y local.set $x
             i32.const 5 local.get $x local.get $y local.get $z call $set_local_position
             i32.const 1 local.get $x local.get $y local.get $z call $vector_to_local
             local.set $z local.set $y local.set $x
             i32.const 6 local.get $x local.get $y local.get $z call $set_local_position)"#,
    );
    let host = Host::new(patient()).unwrap();
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let parent = Object {
        parent: None,
        local: Transform {
            translation: [10.0, 0.0, 0.0],
            rotation: [0.0, half, 0.0, half],
            scale: [2.0, 3.0, 4.0],
        },
        active: true,
    };
    let mut objects = vec![parent, at(Some(0), [0.0; 3])];
    objects.extend((0..4).map(|_| at(None, [0.0; 3])));
    let mut actor = actor(&host, &wasm, objects);
    actor.update(Frame::default());
    assert_eq!(actor.stopped(), None);
    let local = |i| actor.scene().object(i).unwrap().local;
    close(&local(2).translation, &[1.0, 2.0, 3.0]);
    close(&local(2).rotation, &[0.0, 0.0, 1.0, 0.0]);
    close(&local(3).translation, &[4.0, 5.0, 6.0]);
    // A quarter turn about y takes x to -z; the scale comes first, the translation not at all.
    close(&local(4).translation, &[0.0, 0.0, -2.0]);
    close(&local(5).translation, &[1.0, 0.0, 0.0]);
}

#[test]
fn input_time_activity_and_math_reach_the_module() {
    let wasm = module(
        &[
            "key",
            "button",
            "axis",
            "time_since_load",
            "active",
            "set_active",
            "active_in_scene",
            "parent",
            "random",
            "math_atan2",
            "math_pow",
            "set_local_position",
            "set_local_scale",
        ],
        r#"(data (i32.const 0) "J\00u\00m\00p\00")
           (func (export "update")
             i32.const 1 i32.const 32 call $key f32.convert_i32_s
             i32.const 0 i32.const 4 call $button f32.convert_i32_s
             i32.const 0 i32.const 4 call $axis call $set_local_position
             i32.const 1 i32.const 0 call $set_active
             i32.const 2 i32.const 2 call $active f32.convert_i32_s
             i32.const 2 call $active_in_scene f32.convert_i32_s
             i32.const 2 call $parent f32.convert_i32_s call $set_local_position
             i32.const 2 f64.const 1 f64.const 0 call $math_atan2 f32.demote_f64
             f64.const 2 f64.const 10 call $math_pow f32.demote_f64
             call $time_since_load call $set_local_scale
             i32.const 3 call $random f32.convert_i32_u call $random f32.convert_i32_u f32.const 0
             call $set_local_position)"#,
    );
    let host = Host::new(patient()).unwrap();
    let objects = || vec![at(None, [0.0; 3]), at(Some(0), [0.0; 3]), at(None, [0.0; 3])];
    let input = Input {
        keys: [(32, 3)].into(),
        buttons: [("Jump".into(), 0xfc)].into(),
        axes: [("Jump".into(), -0.5)].into(),
    };
    let run = || {
        let mut actor = actor(&host, &wasm, objects());
        actor.update(Frame {
            delta: 0.1,
            since_load: 7.0,
            input: input.clone(),
            events: Vec::new(),
        });
        assert_eq!(actor.stopped(), None);
        actor
    };
    let actor = run();
    let local = |i| actor.scene().object(i).unwrap().local;
    assert_eq!(local(0).translation, [3.0, 4.0, -0.5]);
    assert_eq!(local(1).translation, [1.0, 0.0, 1.0]);
    assert_eq!(local(1).scale, [std::f32::consts::FRAC_PI_2, 1024.0, 7.0]);
    let drawn = local(2).translation;
    assert_ne!(drawn[0], drawn[1]);
    assert_eq!(
        run().scene().object(2).unwrap().local.translation,
        drawn,
        "the seed decides"
    );
}

#[test]
fn values_that_are_no_numbers_are_not_taken() {
    let wasm = module(
        &[
            "set_local_position",
            "set_local_rotation",
            "set_local_scale",
            "set_position",
            "set_rotation",
        ],
        r#"(func (export "update")
             i32.const 2 f32.const nan f32.const 0 f32.const 0 call $set_local_position
             i32.const 2 f32.const 0 f32.const inf f32.const 0 call $set_local_scale
             i32.const 2 f32.const 0 f32.const 0 f32.const 0 f32.const -inf call $set_local_rotation
             i32.const 2 f32.const 0 f32.const 0 f32.const 0 f32.const 0 call $set_local_rotation
             i32.const 2 f32.const 0 f32.const 0 f32.const nan call $set_position
             i32.const 2 f32.const nan f32.const 0 f32.const 0 f32.const 1 call $set_rotation)"#,
    );
    let host = Host::new(patient()).unwrap();
    // A parent of scale 0 would turn any position into 0.
    let parent = Object {
        local: Transform {
            scale: [0.0; 3],
            ..Transform::IDENTITY
        },
        ..at(None, [0.0; 3])
    };
    let mut actor = actor(&host, &wasm, vec![parent, at(Some(0), [1.0, 2.0, 3.0])]);
    let before = actor.scene().object(1).unwrap().local;
    actor.update(Frame::default());
    assert_eq!(actor.stopped(), None);
    assert_eq!(actor.scene().object(1).unwrap().local, before);
    assert!(actor.scene_mut().take_changed().is_empty());
    actor.scene_mut().set_local(
        1,
        Transform {
            translation: [f32::NAN; 3],
            rotation: [0.0; 4],
            scale: [f32::INFINITY; 3],
        },
    );
    assert_eq!(actor.scene().object(1).unwrap().local, before);
}

#[test]
fn a_scene_checks_its_parents() {
    let error = |objects| Scene::new(objects).unwrap_err().to_string();
    assert!(error(vec![at(Some(0), [0.0; 3])]).contains("does not come before"));
    assert!(
        error(vec![at(None, [0.0; 3]), at(Some(2), [0.0; 3]), at(None, [0.0; 3])]).contains("does not come before")
    );
    let chain = |n: usize| {
        (0..n)
            .map(|i| at((i > 0).then(|| i as u32 - 1), [1.0, 0.0, 0.0]))
            .collect()
    };
    assert_eq!(
        Scene::new(chain(MAX_DEPTH)).unwrap().position(127),
        Some([128.0, 0.0, 0.0])
    );
    assert!(error(chain(MAX_DEPTH + 1)).contains("deep"));
}
