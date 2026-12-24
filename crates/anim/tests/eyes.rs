//! Automatic blinking and eye look (ADR 0168): the schedule, whom the eyes follow, and how the bones and shapes move.

use civbb_anim::eyes::{BLINK, CONE, Eyes, Head, PAUSE, PICK, REACH, State};
use civbb_anim::frames::derive;
use civbb_anim::muscle::{find, property};
use civbb_anim::{Controller, Instance, Target};
use civbb_core::math::{Pose, conj, euler_to_quat, mul, rotate, world_poses};
use civbb_format::animator::{
    Animator, Clip, Curve, HumanoidProperty, Key, Layer, LayerBlending, LayerGroup, Motion, State as Plays,
    StateMachine, Target as CurveTarget, Unwritten,
};
use civbb_format::math::{Transform, Vec3};
use civbb_format::{Document, validate};

const DT: f32 = 1.0 / 90.0;

/// The lean avatar with eyes; its head bone's axes are turned at rest, as those of real avatars are.
fn avatar(by_shapes: bool) -> (Document, [usize; 2]) {
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    let eyes = civbb_corpus::eyes::add(&mut doc, by_shapes).map(|n| n as usize);
    let head = doc.hierarchy.nodes[eyes[0]].parent.expect("the eyes hang on the head") as usize;
    doc.hierarchy.nodes[head].rest.rotation = euler_to_quat([20.0, 130.0, -40.0]);
    validate(&doc, &Default::default(), |_| true).expect("a valid avatar");
    (doc, eyes)
}

fn locals(doc: &Document) -> Vec<Transform> {
    doc.hierarchy.nodes.iter().map(|n| n.rest).collect()
}

fn world(doc: &Document, origin: Pose, locals: &[Transform]) -> Vec<Pose> {
    let parents: Vec<_> = doc.hierarchy.nodes.iter().map(|n| n.parent).collect();
    world_poses(&parents, origin, locals)
}

/// The point `distance` metres from `at` in its direction `left` and `up` degrees off ahead.
fn point(at: &Pose, left: f32, up: f32, distance: f32) -> Vec3 {
    let ((sy, cy), (sp, cp)) = (left.to_radians().sin_cos(), up.to_radians().sin_cos());
    Pose { scale: 1.0, ..*at }.point([sy * cp, sp, cy * cp].map(|c| c * distance))
}

fn close(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() < 0.05, "{what}: {got} for {want}");
}

/// When each blink within `seconds` started, checking that every one closes the lids.
fn blinks(seed: u64, dt: f32, seconds: f32) -> Vec<f32> {
    let (doc, _) = avatar(true);
    let eyes = Eyes::new(&doc, None).expect("a face with eyes");
    let mut state = State::new(seed);
    let (mut starts, mut most, mut before) = (Vec::new(), 1.0f32, 0.0);
    for frame in 0..(seconds / dt) as u32 {
        state.advance(dt, &eyes, (seed, None, &[]), &[]);
        let closed = state.closed();
        if before == 0.0 && closed > 0.0 {
            assert_eq!(most, 1.0, "the blink before {} closed the lids", frame as f32 * dt);
            starts.push(frame as f32 * dt);
            most = 0.0;
        }
        (most, before) = (most.max(closed), closed);
    }
    starts
}

#[test]
fn lids_close_on_a_schedule_of_the_avatars_own() {
    let length: f32 = BLINK.iter().sum();
    for dt in [1.0 / 144.0, DT, 1.0 / 30.0] {
        let starts = blinks(7, dt, 120.0);
        assert!(starts[0] <= PAUSE[1] + dt, "the first after {}", starts[0]);
        assert!(starts.len() >= 19, "{} blinks in two minutes", starts.len());
        for pair in starts.windows(2) {
            let pause = pair[1] - pair[0] - length;
            assert!(pause > PAUSE[0] - 2.0 * dt && pause < PAUSE[1] + 3.0 * dt, "{pause} s");
        }
    }
    assert_eq!(blinks(7, DT, 30.0), blinks(7, DT, 30.0), "the same seed");
    let mut first: Vec<f32> = (0..40).map(|seed| blinks(seed, DT, 7.0)[0]).collect();
    first.sort_by(f32::total_cmp);
    first.dedup();
    assert!(first.len() > 30, "40 avatars begin at {} times", first.len());
}

#[test]
fn eyes_follow_the_nearest_head_in_view() {
    let (doc, _) = avatar(false);
    let (eyes, head) = (Eyes::new(&doc, None).expect("eyes"), Head::new(&doc).expect("a head"));
    let origin = Pose {
        pos: [3.0, 0.0, -2.0],
        rot: euler_to_quat([0.0, 70.0, 0.0]),
        scale: 1.4,
    };
    let world = world(&doc, origin, &locals(&doc));
    let at = head.place(&world).expect("a place");
    let viewpoint = origin.point(doc.avatar().expect("an avatar").viewpoint);
    for (p, v) in at.pos.iter().zip(viewpoint) {
        close(*p, v, "the eyes are at the viewpoint");
    }
    let mut state = State::new(1);
    let mut look = |heads: &[(u64, Vec3)]| {
        for _ in 0..((PICK[1] + 0.5) / DT) as u32 {
            state.advance(DT, &eyes, (1, Some(&head), &world), heads);
        }
        state.look()
    };
    let far = (2, point(&at, -20.0, 5.0, REACH - 0.5));
    let near = (3, point(&at, 25.0, -10.0, 1.0));
    let own = (1, point(&at, 3.0, 3.0, 0.1));
    let [left, up] = look(&[own, far, near]);
    close(left, 25.0, "towards the nearer head");
    close(up, -10.0, "towards the nearer head");
    let [left, up] = look(&[own, far]);
    close(left, -20.0, "towards the other once that one left");
    close(up, 5.0, "towards the other once that one left");
    let beside = (2, point(&at, CONE + 15.0, 0.0, 1.0));
    let behind = (3, point(&at, 180.0, 0.0, 1.0));
    let distant = (4, point(&at, 0.0, 10.0, REACH * 1.5));
    let [left, up] = look(&[own, beside, behind, distant]);
    close(left, 0.0, "ahead with nobody in view");
    close(up, 0.0, "ahead with nobody in view");
}

/// Eyes that have looked at a head `left` and `up` degrees off ahead for a while, between two blinks.
fn looking(doc: &Document, eyes: &Eyes, left: f32, up: f32) -> State {
    let head = Head::new(doc).expect("a head");
    let world = world(doc, Pose::IDENTITY, &locals(doc));
    let other = point(&head.place(&world).expect("a place"), left, up, 2.0);
    let mut state = State::new(1);
    for frame in 0.. {
        state.advance(DT, eyes, (1, Some(&head), &world), &[(2, other)]);
        if frame > 90 && state.closed() == 0.0 {
            break;
        }
    }
    state
}

#[test]
fn eye_bones_turn_through_the_range_maps() {
    let (doc, bones) = avatar(false);
    let eyes = Eyes::new(&doc, None).expect("eyes");
    let rest = world(&doc, Pose::IDENTITY, &locals(&doc));
    // Of 30 degrees: 20 outwards, 10 inwards, 8 up, 12 down. Beyond 30 the eyes stay at the full angle.
    for (left, up, want) in [
        (15.0, 0.0, [[10.0, 0.0], [5.0, 0.0]]),
        (-15.0, 0.0, [[-5.0, 0.0], [-10.0, 0.0]]),
        (0.0, 15.0, [[0.0, 4.0], [0.0, 4.0]]),
        (0.0, -15.0, [[0.0, -6.0], [0.0, -6.0]]),
        (35.0, 0.0, [[20.0, 0.0], [10.0, 0.0]]),
    ] {
        let mut turned = locals(&doc);
        looking(&doc, &eyes, left, up).turn(&eyes, &mut turned);
        let turned = world(&doc, Pose::IDENTITY, &turned);
        for (&n, want) in bones.iter().zip(want) {
            let [x, y, z] = rotate(mul(turned[n].rot, conj(rest[n].rot)), [0.0, 0.0, 1.0]);
            close(x.atan2(z).to_degrees(), want[0], "to the left");
            close(y.asin().to_degrees(), want[1], "up");
        }
    }
    // An animation that turns an eye keeps it.
    let state = looking(&doc, &eyes, 15.0, 0.0);
    let mut animated = locals(&doc);
    let eye = &mut animated[bones[0]].rotation;
    *eye = mul(*eye, euler_to_quat([0.0, 12.0, 0.0]));
    let before = animated.clone();
    state.turn(&eyes, &mut animated);
    for (a, b) in (animated[bones[0]].rotation.iter()).zip(before[bones[0]].rotation) {
        assert!((a - b).abs() < 1e-6, "the animated eye moved");
    }
    assert_ne!(animated[bones[1]], before[bones[1]], "the other eye looks");
}

/// A layer in a group of its own that plays clip `clip`.
fn layer(clip: u32) -> Layer {
    Layer {
        name: format!("l{clip}"),
        group: clip,
        weight: 1.0,
        blending: LayerBlending::Override,
        mask: None,
        state_machine: StateMachine {
            states: vec![Plays {
                name: "s".into(),
                motion: Some(Motion::Clip { clip }),
                speed: 1.0,
                speed_param: None,
                cycle_offset: 0.0,
                cycle_offset_param: None,
                time_param: None,
                unwritten: Unwritten::Rest,
                mirror: false,
                mirror_param: None,
                transitions: Vec::new(),
                actions: Vec::new(),
            }],
            ..StateMachine::default()
        },
    }
}

/// A clip that holds one value.
fn clip(property: HumanoidProperty, value: f32) -> Clip {
    Clip {
        name: "c".into(),
        length: 1.0,
        looping: true,
        root: None,
        reference_time: 0.0,
        curves: vec![Curve {
            target: CurveTarget::Humanoid { property },
            keys: vec![Key {
                time: 0.0,
                value,
                in_tangent: 0.0,
                out_tangent: 0.0,
            }],
        }],
    }
}

/// A layer that animates one muscle writes the others at 0 and the body at rest (ADR 0194): eyes a layer below turned are
/// back at rest, which leaves them to the eye look.
#[test]
fn a_layer_that_only_moves_an_arm_leaves_the_eyes_to_the_eye_look() {
    let (mut doc, [left, _]) = avatar(false);
    let hierarchy = doc.hierarchy.clone();
    let humanoid = doc.avatar_mut().and_then(|r| r.humanoid.as_mut()).expect("a humanoid");
    humanoid.muscle_frames = derive(&hierarchy, humanoid);
    let muscle = |name| property(find(name).expect("a muscle"));
    let mut below = clip(muscle("Left Eye Down-Up"), 0.8);
    below
        .curves
        .extend(clip(HumanoidProperty::Body { component: 1 }, 0.3).curves);
    doc.clips = vec![below, clip(muscle("Left Arm Down-Up"), 0.5)];
    // Whether the eye look moves the eye, and the body's height.
    let play = |doc: &mut Document, layers: u32| {
        doc.animator = Some(Animator {
            groups: (0..layers)
                .map(|g| LayerGroup {
                    name: format!("g{g}"),
                    weight: 1.0,
                    blending: LayerBlending::Override,
                })
                .collect(),
            layers: (0..layers).map(layer).collect(),
        });
        let c = Controller::new(doc).expect("an animator");
        let eyes = Eyes::new(doc, Some(&c)).expect("eyes");
        let state = looking(doc, &eyes, 15.0, 0.0);
        let mut i = Instance::new(&c, true);
        i.update(&c, DT);
        let mut animated = locals(doc);
        i.write_nodes(&c, &mut animated, &mut vec![true; doc.hierarchy.nodes.len()]);
        let before = animated[left].rotation;
        state.turn(&eyes, &mut animated);
        let body = c.bound.bindings.targets.iter().position(|t| *t == Target::Body(1));
        let body = body.expect("a slot for the body's height");
        let moved = (animated[left].rotation.iter().zip(before)).any(|(a, b)| (a - b).abs() > 1e-3);
        (moved, i.pose()[body], c.bound.bindings.defaults[body])
    };
    let (moved, height, rest) = play(&mut doc, 1);
    assert!(!moved, "the animation holds the eye");
    assert!(height == 0.3 && rest != 0.3, "{height}, at rest {rest}");
    let (moved, height, rest) = play(&mut doc, 2);
    assert!(moved, "the eye looks");
    assert_eq!(height, rest);
}

#[test]
fn shapes_move_unless_the_animation_holds_them() {
    let (doc, _) = avatar(true);
    let eyes = Eyes::new(&doc, None).expect("eyes");
    let rest: Vec<Vec<f32>> = (doc.meshes.iter()).map(|m| vec![0.0; m.blend_shapes.len()]).collect();
    let blink = rest[0].len() - 5;
    let mut state = looking(&doc, &eyes, 15.0, -30.0);
    let mut weights = rest.clone();
    state.shapes(&eyes, &rest, &mut weights);
    for (w, want) in weights[0][blink..].iter().zip([0.0, 0.0, 1.0, 0.5, 0.0]) {
        close(*w, want, "blink, up, down, left, right");
    }
    while state.closed() < 1.0 {
        state.advance(DT, &eyes, (1, None, &[]), &[]);
    }
    let shut = |animated: f32| {
        let mut weights = rest.clone();
        weights[0][blink] = animated;
        state.shapes(&eyes, &rest, &mut weights);
        weights[0][blink]
    };
    assert_eq!(shut(0.0), 1.0, "the lids are closed");
    assert_eq!(shut(0.4), 0.4, "an animation that holds them half open wins");
    let little = shut(0.02);
    assert!(little > 0.7 && little < 1.0, "it takes over gradually: {little}");
}
