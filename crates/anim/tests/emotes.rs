//! The generated emotes (ADR 0250), played on the generated humanoid and judged by where bones end up.

use civbb_anim::defaults::{apply, proxy};
use civbb_anim::{Controller, Instance};
use civbb_core::math::{Pose, rotate, world_poses};
use civbb_format::animator::{
    Clip, Condition, ConditionMode, InterruptionSource, Layer, LayerBlending, LayerGroup, Motion, State, StateMachine,
    Transition, TransitionDest, Unwritten,
};
use civbb_format::hierarchy::HumanBone as H;
use civbb_format::state::{Entry, EntryKind};
use civbb_format::{Caps, Document, validate};

use crate::defaults::{Run, add_mesh, bone, floor, humanoid};

const DT: f32 = 1.0 / 60.0;

/// The time step that tells a jump from a fast motion: a jump stays as large when the step shrinks.
const FINE: f32 = 1.0 / 600.0;

/// The fastest a bone may move, m/s. A flip's toes and fingertips really are that fast.
fn speed_limit(name: &str) -> f32 {
    if name == "proxy_backflip" { 16.0 } else { 6.0 }
}

/// Every emote's clip name and whether it loops.
const EMOTES: [(&str, bool); 17] = [
    ("proxy_stand_wave", false),
    ("proxy_stand_clap", true),
    ("proxy_stand_point", false),
    ("proxy_stand_cheer", true),
    ("proxy_dance", true),
    ("proxy_stand_sadkick", false),
    ("proxy_backflip", false),
    ("proxy_die", false),
    ("proxy_supine_getup", false),
    ("proxy_seated_raise_hand", true),
    ("proxy_seated_clap", true),
    ("proxy_seated_point", false),
    ("proxy_seated_drum", true),
    ("proxy_seated_laugh", false),
    ("proxy_seated_disbelief", false),
    ("proxy_seated_disapprove", false),
    ("proxy_seated_shake_fist", false),
];

fn empty(name: &str) -> Clip {
    Clip {
        name: name.into(),
        length: 0.0,
        looping: false,
        root: None,
        reference_time: 0.0,
        curves: Vec::new(),
    }
}

/// A state playing an empty clip called `name`, added to `doc`.
fn state(doc: &mut Document, name: &str, transitions: Vec<Transition>) -> State {
    doc.clips.push(empty(name));
    State {
        name: name.into(),
        motion: Some(Motion::Clip {
            clip: (doc.clips.len() - 1) as u32,
        }),
        speed: 1.0,
        speed_param: None,
        cycle_offset: 0.0,
        cycle_offset_param: None,
        time_param: None,
        unwritten: Unwritten::Hold,
        mirror: false,
        mirror_param: None,
        transitions,
        actions: Vec::new(),
    }
}

/// The humanoid with its own Action layer of `states`, the defaults merged in.
fn run(mut doc: Document, states: Vec<State>) -> Run {
    let a = doc.animator.as_mut().unwrap();
    a.groups.push(LayerGroup {
        name: "Action".into(),
        weight: 1.0,
        blending: LayerBlending::Override,
    });
    a.layers.push(Layer {
        name: "emotes".into(),
        group: (a.groups.len() - 1) as u32,
        weight: 1.0,
        blending: LayerBlending::Override,
        mask: None,
        state_machine: StateMachine {
            states,
            default_state: 0,
            entry_transitions: Vec::new(),
            any_state_transitions: Vec::new(),
            junctions: Vec::new(),
        },
    });
    assert!(apply(&mut doc));
    validate(&doc, &Caps::default(), |_| true).unwrap();
    let c = Controller::new(&doc).unwrap();
    let i = Instance::new(&c, true);
    Run { doc, c, i }
}

/// One frame's world pose of every node.
struct Frame {
    /// Seconds over the clip's length.
    t: f32,
    world: Vec<Pose>,
    nodes: Vec<(H, usize)>,
}

impl Frame {
    fn of(r: &Run, t: f32) -> Self {
        let nodes = &r.doc.hierarchy.nodes;
        let mut locals: Vec<_> = nodes.iter().map(|n| n.rest).collect();
        let mut active: Vec<_> = nodes.iter().map(|n| n.active).collect();
        r.i.write_nodes(&r.c, &mut locals, &mut active);
        let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
        let h = r.doc.avatar().unwrap().humanoid.as_ref().unwrap();
        Frame {
            t,
            world: world_poses(&parents, Pose::IDENTITY, &locals),
            nodes: h.bones.iter().map(|b| (b.bone, b.node as usize)).collect(),
        }
    }

    fn pose(&self, bone: H) -> &Pose {
        let node = self.nodes.iter().find(|n| n.0 == bone).expect("the bone").1;
        &self.world[node]
    }

    fn at(&self, bone: H) -> [f32; 3] {
        self.pose(bone).pos
    }

    /// The farthest any human bone is from where `other` has it.
    fn apart(&self, other: &Frame) -> f32 {
        (self.nodes.iter())
            .map(|&(b, _)| distance(self.at(b), other.at(b)))
            .fold(0.0, f32::max)
    }

    fn low(&self) -> f32 {
        (self.nodes.iter())
            .map(|&(b, _)| self.at(b)[1])
            .fold(f32::INFINITY, f32::min)
    }
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// The frames at 60 Hz of `name` over `lengths` times its length.
fn play(name: &str, lengths: f32) -> Vec<Frame> {
    play_at(name, lengths, DT)
}

/// The frames `dt` seconds apart of `name` over `lengths` times its length.
fn play_at(name: &str, lengths: f32, dt: f32) -> Vec<Frame> {
    play_on(humanoid(), name, lengths, dt)
}

/// [`play_at`] on the humanoid `doc`.
fn play_on(mut doc: Document, name: &str, lengths: f32, dt: f32) -> Vec<Frame> {
    let s = state(&mut doc, name, Vec::new());
    let mut r = run(doc, vec![s]);
    let length = r.doc.clips.iter().find(|c| c.name == name).unwrap().length;
    (1..=(lengths * length / dt).round() as usize)
        .map(|k| {
            r.step_by(dt);
            Frame::of(&r, k as f32 * dt / length)
        })
        .collect()
}

/// The frames of one play of `name`.
fn once(name: &str) -> Vec<Frame> {
    play(name, 1.0)
}

fn range(frames: &[Frame], value: impl Fn(&Frame) -> f32) -> (f32, f32) {
    (frames.iter().map(value)).fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)))
}

/// How often `value` changes direction, moves smaller than `by` not counted.
fn turns<'a>(frames: impl IntoIterator<Item = &'a Frame>, by: f32, value: impl Fn(&Frame) -> f32) -> usize {
    let (mut turns, mut up, mut mark) = (0, None, None);
    for v in frames.into_iter().map(value) {
        let m: f32 = *mark.get_or_insert(v);
        match up {
            None if (v - m).abs() > by => (up, mark) = (Some(v > m), Some(v)),
            None => {}
            Some(true) if v > m => mark = Some(v),
            Some(false) if v < m => mark = Some(v),
            Some(u) if (v - m).abs() > by => {
                turns += 1;
                (up, mark) = (Some(!u), Some(v));
            }
            Some(_) => {}
        }
    }
    turns
}

#[test]
fn every_emote_has_a_clip() {
    let mut doc = humanoid();
    let n = doc.clips.len();
    doc.clips.extend(EMOTES.iter().map(|(name, _)| empty(name)));
    assert!(apply(&mut doc));
    validate(&doc, &Caps::default(), |_| true).unwrap();
    for ((name, looping), clip) in EMOTES.into_iter().zip(&doc.clips[n..]) {
        assert!(proxy(name).is_some(), "{name}");
        assert!(!clip.curves.is_empty(), "{name}");
        assert_eq!(clip.looping, looping, "{name}");
        assert!(clip.length > 0.0, "{name}");
    }
}

#[test]
fn every_emote_stays_above_the_floor_and_never_jumps() {
    let floor = floor();
    let mut problems = Vec::new();
    for (name, _) in EMOTES {
        // Past the end: a loop's wrap and a held last pose.
        let frames = play_at(name, 1.5, FINE);
        let (speed, t) = (frames.windows(2))
            .map(|pair| (pair[1].apart(&pair[0]) / FINE, pair[1].t))
            .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a });
        if speed > speed_limit(name) {
            problems.push(format!("{name} moves at {speed} m/s at {t}"));
        }
        let (low, t) = (frames.iter())
            .map(|f| (f.low() - floor, f.t))
            .fold((0.0, 0.0), |a, b| if b.0 < a.0 { b } else { a });
        if low < -0.02 {
            problems.push(format!("{name} is {low} m below the floor at {t}"));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn emote_waves_the_right_hand_above_the_shoulder_and_lets_the_left_hang() {
    let frames = once("proxy_stand_wave");
    let waving = |f: &&Frame| f.t < 0.6;
    let to_and_fro = turns(frames.iter().filter(waving), 0.08, |f| f.at(H::RightHand)[0]);
    assert!(to_and_fro >= 6, "{to_and_fro} swings");
    for f in &frames {
        let shoulder = f.at(H::RightUpperArm)[1];
        if (0.15..0.55).contains(&f.t) {
            assert!(f.at(H::RightHand)[1] > shoulder + 0.05, "at {}", f.t);
        }
        assert!(f.at(H::LeftHand)[1] < f.at(H::LeftUpperArm)[1] - 0.3, "at {}", f.t);
    }
    let end = frames.last().unwrap();
    assert!(end.at(H::RightHand)[1] < end.at(H::RightUpperArm)[1] - 0.3);
}

#[test]
fn emote_claps_twice_a_cycle_before_the_chest() {
    for name in ["proxy_stand_clap", "proxy_seated_clap"] {
        let frames = once(name);
        for f in &frames {
            for hand in [H::LeftHand, H::RightHand] {
                let (hand, chest) = (f.at(hand), f.at(H::Chest));
                assert!(hand[2] > chest[2] + 0.15, "{name}: {hand:?} {chest:?}");
                assert!(hand[1] > f.at(H::Hips)[1] && hand[1] < f.at(H::Head)[1], "{name}");
            }
        }
        let apart = |f: &Frame| distance(f.at(H::LeftHand), f.at(H::RightHand));
        let (near, far) = range(&frames, apart);
        assert!(near < 0.1 && far > 0.25, "{name}: {near}..{far}");
        // Two cycles, so that the turns at the loop's ends count.
        let n = turns(&play(name, 2.0), 0.15, apart);
        assert!(n >= 7, "{name}: {n} turns in two cycles");
    }
}

/// The phalanges of the left hand and of the right one that [`humanoid`] has.
const PHALANGES: [[H; 6]; 2] = [
    [
        H::LeftIndexProximal,
        H::LeftIndexIntermediate,
        H::LeftIndexDistal,
        H::LeftMiddleProximal,
        H::LeftMiddleIntermediate,
        H::LeftMiddleDistal,
    ],
    [
        H::RightIndexProximal,
        H::RightIndexIntermediate,
        H::RightIndexDistal,
        H::RightMiddleProximal,
        H::RightMiddleIntermediate,
        H::RightMiddleDistal,
    ],
];

/// Each hand's vertices, left and right, with the bone they follow, in its space.
type Hands = [Vec<(H, [f32; 3])>; 2];

/// [`humanoid`] with arms `arms` as long, and no skin but on hands and fingers `thick` metres thick, if any, which
/// it returns.
fn clapper(arms: f32, thick: Option<f32>) -> (Document, Hands) {
    let mut doc = humanoid();
    for b in [H::LeftLowerArm, H::LeftHand, H::RightLowerArm, H::RightHand] {
        let node = bone(&doc, b).0 as usize;
        let offset = &mut doc.hierarchy.nodes[node].rest.translation;
        *offset = offset.map(|v| v * arms);
    }
    for mesh in &mut doc.meshes {
        mesh.hidden = true;
    }
    let mut skin = Hands::default();
    let Some(thick) = thick else {
        return (doc, skin);
    };
    for (side, points) in skin.iter_mut().enumerate() {
        let out = if side == 0 { 1.0 } else { -1.0 };
        let hand = [H::LeftHand, H::RightHand][side];
        for b in PHALANGES[side].into_iter().chain([hand]) {
            let (long, wide) = if b == hand { (0.08, 0.05) } else { (0.03, 0.016) };
            let grid: Vec<[f32; 3]> = (0..75)
                .map(|i| {
                    let (x, y, z) = (i % 5, i / 5 % 3, i / 15);
                    [
                        out * long * x as f32 / 4.0,
                        thick * (y as f32 / 2.0 - 0.5),
                        wide * (z as f32 / 4.0 - 0.5),
                    ]
                })
                .collect();
            let (node, at) = bone(&doc, b);
            add_mesh(&mut doc, node, at, &grid);
            points.extend(grid.into_iter().map(|p| (b, p)));
        }
    }
    (doc, skin)
}

/// The room between the hands' skin: the avatar's left is at positive x. Without skin, between the wrists.
fn gap(f: &Frame, skin: &Hands) -> f32 {
    if skin[0].is_empty() {
        return f.at(H::LeftHand)[0] - f.at(H::RightHand)[0];
    }
    let x = |&(b, p): &(H, [f32; 3])| f.at(b)[0] + rotate(f.pose(b).rot, p)[0];
    let left = skin[0].iter().map(x).fold(f32::INFINITY, f32::min);
    let right = skin[1].iter().map(x).fold(f32::NEG_INFINITY, f32::max);
    left - right
}

#[test]
fn emote_claps_until_the_hands_touch() {
    let thin = Some(0.02);
    for name in ["proxy_stand_clap", "proxy_seated_clap"] {
        for (arms, thick) in [(1.0, thin), (1.0, Some(0.04)), (0.8, thin), (1.15, thin), (1.0, None)] {
            let (doc, skin) = clapper(arms, thick);
            let (elbow, wrist) = (bone(&doc, H::LeftLowerArm).1, bone(&doc, H::LeftHand).1);
            let frames = play_on(doc, name, 1.0, DT);
            let (closest, _) = range(&frames, |f| gap(f, &skin));
            let case = format!("{name}, arms {arms}, hands {thick:?}");
            if thick.is_none() {
                let apart = 0.12 * distance(elbow, wrist);
                assert!((closest - apart).abs() < 0.01, "{case}: wrists {closest}, not {apart}");
                continue;
            }
            assert!((-0.003..0.01).contains(&closest), "{case}: {closest}");
            // The hands are flat: no finger bends by more than 20 degrees at its middle joint.
            for f in &frames {
                for finger in PHALANGES.as_flattened().chunks(3) {
                    let [a, b, c] = [0, 1, 2].map(|k| f.at(finger[k]));
                    let near = std::array::from_fn::<f32, 3, _>(|k| b[k] - a[k]);
                    let far = std::array::from_fn::<f32, 3, _>(|k| c[k] - b[k]);
                    let cos = (0..3).map(|k| near[k] * far[k]).sum::<f32>() / distance(a, b) / distance(b, c);
                    assert!(cos > 0.94, "{case}: {:?} bends, cos {cos}", finger[0]);
                }
            }
            // A quarter of the loop in, the hands are apart.
            let apart = gap(&frames[frames.len() / 4 - 1], &skin);
            assert!(apart > 0.1, "{case}: only {apart} apart");
        }
    }
}

#[test]
fn emote_points_far_ahead_at_shoulder_height() {
    for name in ["proxy_stand_point", "proxy_seated_point"] {
        let frames = once(name);
        let out = |f: &&Frame| {
            let (hand, shoulder) = (f.at(H::RightHand), f.at(H::RightUpperArm));
            hand[2] > shoulder[2] + 0.4 && (hand[1] - shoulder[1]).abs() < 0.1
        };
        let share = frames.iter().filter(out).count() as f32 / frames.len() as f32;
        assert!(share > 0.4, "{name}: {share}");
        // The index finger out, the middle finger curled.
        let mid = &frames[frames.len() / 2];
        let reach = |b| distance(mid.at(H::RightHand), mid.at(b));
        assert!(
            reach(H::RightIndexDistal) > reach(H::RightMiddleDistal) + 0.02,
            "{name}"
        );
        assert!(
            frames[0].apart(frames.last().unwrap()) < 0.05,
            "{name} ends as it began"
        );
    }
}

#[test]
fn emote_cheers_with_both_hands_pumping_above_the_head() {
    let frames = once("proxy_stand_cheer");
    for hand in [H::LeftHand, H::RightHand] {
        let (low, high) = range(&frames, |f| f.at(hand)[1] - f.at(H::Head)[1]);
        assert!(low > 0.0 && high - low > 0.15, "{hand:?} {low}..{high}");
    }
}

#[test]
fn emote_dances_on_its_feet_and_closes_the_loop() {
    let frames = play("proxy_dance", 2.0);
    let (low, high) = range(&frames, |f| f.at(H::Hips)[1]);
    assert!(high - low > 0.03, "hips {low}..{high}");
    for hand in [H::LeftHand, H::RightHand] {
        let (low, high) = range(&frames, |f| f.at(hand)[1]);
        assert!(high - low > 0.2, "{hand:?} {low}..{high}");
    }
    let n = turns(&frames, 0.02, |f| f.at(H::Hips)[1]);
    assert!(n >= 28, "eight beats a loop: {n} turns");
    for f in &frames {
        assert!(f.low() < floor() + 0.02, "a foot on the floor at {}", f.t);
    }
    let half = frames.len() / 2;
    assert!(frames[5].apart(&frames[half + 5]) < 0.02, "the loop closes");
}

#[test]
fn emote_sadkick_hangs_the_head_and_swings_a_foot_near_the_floor() {
    let frames = once("proxy_stand_sadkick");
    let stood = &frames[0];
    let mid = &frames[frames.len() * 2 / 5];
    assert!(mid.at(H::Head)[1] < stood.at(H::Head)[1] - 0.03);
    assert!(mid.at(H::Head)[2] > stood.at(H::Head)[2] + 0.1, "head down");
    let ahead = |f: &Frame| f.at(H::RightFoot)[2] - f.at(H::LeftFoot)[2];
    let (behind, front) = range(&frames, ahead);
    assert!(behind < -0.15 && front > 0.25, "{behind}..{front}");
    let (_, high) = range(&frames, |f| f.at(H::RightFoot)[1] - f.at(H::LeftFoot)[1]);
    assert!(high < 0.2, "near the floor: {high}");
}

/// The body's forward lean in the plane it turns in, radians.
fn lean(f: &Frame) -> f32 {
    let (head, hips) = (f.at(H::Head), f.at(H::Hips));
    (head[2] - hips[2]).atan2(head[1] - hips[1])
}

#[test]
fn emote_backflip_leaves_the_floor_and_turns_over_backwards() {
    use std::f32::consts::{PI, TAU};
    let frames = once("proxy_backflip");
    let stood = frames[0].at(H::Hips)[1];
    assert!(
        frames.iter().any(|f| f.t < 0.3 && f.at(H::Hips)[1] < 0.8 * stood),
        "squat"
    );
    let (_, air) = range(&frames, Frame::low);
    assert!(air > floor() + 0.2, "off the floor: {air}");
    let mid = &frames[(frames.len() as f32 * 0.48) as usize];
    assert!(mid.at(H::Head)[1] < mid.at(H::Hips)[1] - 0.2, "head below the hips");
    let mut turned = 0.0;
    for pair in frames.windows(2) {
        turned += (lean(&pair[1]) - lean(&pair[0]) + PI).rem_euclid(TAU) - PI;
    }
    assert!((turned + TAU).abs() < 0.2, "one turn backwards: {turned}");
    for f in frames.iter().filter(|f| f.t > 0.8) {
        assert!(
            (f.at(H::Hips)[1] - stood).abs() < 0.03 && lean(f).abs() < 0.15,
            "at {}",
            f.t
        );
    }
}

#[test]
fn emote_die_ends_on_the_back_and_getup_starts_there() {
    let die = play("proxy_die", 1.5);
    let end = die.last().unwrap();
    for bone in [H::Head, H::Hips, H::LeftFoot, H::RightFoot] {
        assert!(end.at(bone)[1] < 0.35, "{bone:?} {:?}", end.at(bone));
    }
    assert!(end.at(H::Head)[2] < end.at(H::Hips)[2] - 0.4, "on the back");
    assert!(end.apart(&die[die.len() * 2 / 3]) < 0.01, "and stays");
    let up = once("proxy_supine_getup");
    assert!(
        up[0].apart(end) < 0.05,
        "getup begins where die ends: {}",
        up[0].apart(end)
    );
    let stood = once("proxy_stand_wave").remove(0);
    for f in up.iter().filter(|f| f.t > 0.76) {
        for bone in [H::Head, H::Hips, H::LeftFoot] {
            assert!(distance(f.at(bone), stood.at(bone)) < 0.05, "{bone:?} at {}", f.t);
        }
    }
}

#[test]
fn seated_emotes_keep_hips_and_feet_on_the_chair() {
    let sit = once("proxy_sit").remove(30);
    for (name, _) in EMOTES.iter().filter(|e| e.0.starts_with("proxy_seated_")) {
        for f in once(name) {
            for bone in [H::Hips, H::LeftFoot, H::RightFoot] {
                let moved = distance(f.at(bone), sit.at(bone));
                assert!(moved < 0.02, "{name}: {bone:?} moved {moved} at {}", f.t);
            }
        }
    }
}

#[test]
fn emote_raises_the_right_hand_and_drums_with_both() {
    for f in once("proxy_seated_raise_hand") {
        assert!(f.at(H::RightHand)[1] > f.at(H::Head)[1] + 0.1, "at {}", f.t);
    }
    let drum = play("proxy_seated_drum", 2.0);
    for hand in [H::LeftHand, H::RightHand] {
        let (low, high) = range(&drum, |f| f.at(hand)[1] - f.at(H::Hips)[1]);
        assert!(low > 0.0 && high - low > 0.1, "{hand:?} {low}..{high}");
        assert!(drum.iter().all(|f| f.at(hand)[2] > f.at(H::Hips)[2] + 0.15));
    }
    // In turn: the heights go against each other.
    let height = |f: &Frame, hand| f.at(hand)[1];
    let (low, high) = range(&drum, |f| height(f, H::LeftHand) + height(f, H::RightHand));
    assert!(high - low < 0.05, "in turn: {low}..{high}");
}

/// Where the face looks, sideways.
fn facing(f: &Frame) -> f32 {
    rotate(f.pose(H::Head).rot, [0.0, 0.0, 1.0])[0]
}

#[test]
fn emote_laughs_and_shakes_its_head() {
    let laugh = once("proxy_seated_laugh");
    for bone in [H::Head, H::Chest] {
        let n = turns(&laugh, 0.005, |f| rotate(f.pose(bone).rot, [0.0, 1.0, 0.0])[2]);
        // The corpus rig's rest axes differ per bone, so any swing of the bone's up axis counts.
        let m = turns(&laugh, 0.005, |f| f.at(H::Head)[2]);
        assert!(n.max(m) >= 8, "{bone:?} {n} {m}");
    }
    for name in ["proxy_seated_disbelief", "proxy_seated_disapprove"] {
        let frames = once(name);
        let (left, right) = range(&frames, facing);
        assert!(left < -0.2 && right > 0.2, "{name}: {left}..{right}");
        assert!(turns(&frames, 0.2, facing) >= 3, "{name}");
    }
}

#[test]
fn emote_opens_the_hands_raises_a_finger_and_shakes_a_fist() {
    let spread = |f: &Frame| distance(f.at(H::LeftHand), f.at(H::RightHand));
    let frames = once("proxy_seated_disbelief");
    let mid = &frames[frames.len() / 2];
    assert!(spread(mid) > 0.75, "hands to the sides: {}", spread(mid));
    for name in ["proxy_seated_disapprove", "proxy_seated_shake_fist"] {
        let frames = once(name);
        for f in frames.iter().filter(|f| (0.25..0.75).contains(&f.t)) {
            let (hand, elbow) = (f.at(H::RightHand), f.at(H::RightLowerArm));
            assert!(hand[1] > elbow[1] + 0.08, "{name}: forearm raised at {}", f.t);
            assert!(f.at(H::LeftHand)[1] < f.at(H::LeftUpperArm)[1] - 0.2, "{name}");
        }
    }
    let fist = once("proxy_seated_shake_fist");
    let n = turns(&fist, 0.02, |f| f.at(H::RightHand)[2]);
    assert!(n >= 8, "shakes: {n}");
    let mid = &fist[fist.len() / 2];
    let reach = |b| distance(mid.at(H::RightHand), mid.at(b));
    assert!(
        reach(H::RightIndexDistal) < 0.12,
        "curled: {}",
        reach(H::RightIndexDistal)
    );
    // Disapproving, the index finger is out and points up, not towards the face.
    let frames = once("proxy_seated_disapprove");
    let mid = &frames[frames.len() / 2];
    let reach = |b| distance(mid.at(H::RightHand), mid.at(b));
    assert!(reach(H::RightIndexDistal) > reach(H::RightMiddleDistal) + 0.02);
    let (from, to) = (mid.at(H::RightIndexProximal), mid.at(H::RightIndexDistal));
    let along: [f32; 3] = std::array::from_fn(|k| (to[k] - from[k]) / distance(from, to));
    assert!(along[1] > 0.8 && along[0] < 0.1, "index towards {along:?}");
}

#[test]
fn an_emote_state_hands_over_without_a_jump() {
    let mut doc = humanoid();
    let go = doc.state.entries.len() as u32;
    doc.state.entries.push(Entry::new("go", EntryKind::Bool, 0.0));
    let to = |dest, conditions: Vec<Condition>, exit: Option<f32>| Transition {
        dest: TransitionDest::State { state: dest },
        conditions,
        has_exit_time: exit.is_some(),
        exit_time: exit.unwrap_or(0.0),
        fixed_duration: true,
        duration: 0.25,
        offset: 0.0,
        interruption: InterruptionSource::None,
        ordered_interruption: true,
        can_transition_to_self: false,
    };
    let start = Condition {
        param: go,
        mode: ConditionMode::If,
        threshold: 0.0,
    };
    let idle = state(&mut doc, "proxy_stand_still", vec![to(1, vec![start], None)]);
    let flip = state(&mut doc, "proxy_backflip", vec![to(0, Vec::new(), Some(0.8))]);
    let mut r = run(doc, vec![idle, flip]);
    r.step(10);
    r.i.params[go as usize] = 1.0;
    r.step(1);
    r.i.params[go as usize] = 0.0;
    let action = r.doc.animator.as_ref().unwrap().layers.len() - 1;
    let action = (r.doc.animator.as_ref().unwrap().layers.iter())
        .position(|l| l.name == "emotes")
        .unwrap_or(action);
    let mut last = Frame::of(&r, 0.0);
    // The flip lasts 2 s: it hands back from 1.6 s on.
    for k in 1..(3.2 / FINE) as usize {
        r.step_by(FINE);
        let f = Frame::of(&r, k as f32 * FINE);
        let speed = f.apart(&last) / FINE;
        assert!(speed < speed_limit("proxy_backflip"), "{speed} m/s at {} s", f.t);
        if f.t > 1.6 {
            assert!(lean(&f).abs() < 0.2, "the body turns at {} s: {}", f.t, lean(&f));
        }
        last = f;
    }
    assert_eq!(r.i.layer(action).unwrap().current, 0, "back to idle");
}

fn transition(dest: u32, conditions: Vec<Condition>, exit: Option<f32>) -> Transition {
    Transition {
        dest: TransitionDest::State { state: dest },
        conditions,
        has_exit_time: exit.is_some(),
        exit_time: exit.unwrap_or(0.0),
        fixed_duration: true,
        duration: 0.25,
        offset: 0.0,
        interruption: InterruptionSource::None,
        ordered_interruption: true,
        can_transition_to_self: false,
    }
}

/// A bool parameter called `name` and the condition that it is set.
fn switch(doc: &mut Document, name: &str) -> Condition {
    let param = doc.state.entries.len() as u32;
    doc.state.entries.push(Entry::new(name, EntryKind::Bool, 0.0));
    Condition {
        param,
        mode: ConditionMode::If,
        threshold: 0.0,
    }
}

/// The SDK's emote layer passes through two states on its way back to the waiting one (#367).
#[test]
fn the_next_emote_starts_soon_after_the_last() {
    let standing = ["proxy_stand_still", "proxy_stand_wave", "proxy_stand_point"];
    let seated = ["proxy_sit", "proxy_seated_point", "proxy_seated_laugh"];
    // The last at 20 frames a second: a slow frame must not hold the layer up either.
    for ([still, first, second], dt) in [(standing, DT), (seated, DT), (standing, 0.05)] {
        let mut doc = humanoid();
        let (a, b) = (switch(&mut doc, "a"), switch(&mut doc, "b"));
        let (pa, pb) = (a.param as usize, b.param as usize);
        let waits = vec![transition(1, vec![a], None), transition(2, vec![b], None)];
        let states = vec![
            state(&mut doc, still, waits),
            state(&mut doc, first, vec![transition(3, Vec::new(), Some(0.8))]),
            state(&mut doc, second, vec![transition(3, Vec::new(), Some(0.8))]),
            state(&mut doc, still, vec![transition(4, Vec::new(), Some(1.0))]),
            state(&mut doc, still, vec![transition(0, Vec::new(), Some(1.0))]),
        ];
        let mut r = run(doc, states);
        let layers = &r.doc.animator.as_ref().unwrap().layers;
        let layer = layers.iter().position(|l| l.name == "emotes").unwrap();
        let current = |r: &Run| r.i.layer(layer).unwrap().current;
        let wait = |r: &mut Run, seconds: f32| (0..(seconds / dt).round() as usize).for_each(|_| r.step_by(dt));
        wait(&mut r, 0.2);
        r.i.params[pa] = 1.0;
        wait(&mut r, 0.5);
        r.i.params[pa] = 0.0;
        assert_eq!(current(&r), 1, "{first}");
        let mut frames = 0;
        while current(&r) == 1 {
            r.step_by(dt);
            frames += 1;
            assert!(frames < 600, "{first} does not end");
        }
        r.i.params[pb] = 1.0;
        let mut frames = 0;
        while current(&r) != 2 {
            r.step_by(dt);
            frames += 1;
            assert!(frames < 900, "{second} does not start");
        }
        let waited = frames as f32 * dt;
        assert!(waited < 1.0, "{second}: {waited} s after {first}, {dt} s a frame");
    }
}

#[test]
fn a_standing_state_that_waits_keeps_breathing() {
    let mut doc = humanoid();
    let go = switch(&mut doc, "go");
    let waits = vec![transition(1, vec![go], Some(1.0))];
    let states = vec![
        state(&mut doc, "proxy_stand_still", waits),
        state(&mut doc, "proxy_stand_wave", vec![transition(0, Vec::new(), Some(0.8))]),
    ];
    assert_eq!(first_length(&run(doc, states)), 8.0);
}

/// The length of the clip the emote layer's first state plays.
fn first_length(r: &Run) -> f32 {
    let layers = &r.doc.animator.as_ref().unwrap().layers;
    let layer = layers.iter().find(|l| l.name == "emotes").unwrap();
    let Some(Motion::Clip { clip }) = layer.state_machine.states[0].motion else {
        panic!("the state plays a clip");
    };
    r.doc.clips[clip as usize].length
}

/// An exit time above 1 is asked once: a short clip would reach it during the fade in and never leave (ADR 0318).
#[test]
fn a_state_left_after_more_than_a_cycle_keeps_the_long_clip() {
    let mut doc = humanoid();
    let states = vec![
        state(
            &mut doc,
            "proxy_stand_still",
            vec![transition(1, Vec::new(), Some(1.5))],
        ),
        state(&mut doc, "proxy_stand_wave", Vec::new()),
    ];
    assert_eq!(first_length(&run(doc, states)), 8.0);
}

/// An avatar need not have skin on its legs: standing, its lowest skin is the hips, which must not go to the floor.
#[test]
fn die_starts_standing_without_skin_on_the_legs() {
    let mut doc = humanoid();
    let h = doc.avatar().unwrap().humanoid.as_ref().unwrap();
    let legs: Vec<u32> = (h.bones.iter())
        .filter(|b| {
            ["Leg", "Foot", "Toes"]
                .iter()
                .any(|n| format!("{:?}", b.bone).contains(n))
        })
        .map(|b| b.node)
        .collect();
    for mesh in &mut doc.meshes {
        let skin = mesh.skin.as_mut().unwrap();
        let off = skin.joints.len() as u16;
        skin.joints.push(0);
        skin.inverse_bind.push(skin.inverse_bind[0]);
        for (joints, weights) in skin.vertex_joints.iter_mut().zip(&mut skin.vertex_weights) {
            let strongest = (0..4).fold(0, |a, k| if weights[k] > weights[a] { k } else { a });
            if legs.contains(&skin.joints[usize::from(joints[strongest])]) {
                (*joints, *weights) = ([off; 4], [1.0, 0.0, 0.0, 0.0]);
            }
        }
    }
    let clip = state(&mut doc, "proxy_die", Vec::new());
    let mut r = run(doc, vec![clip]);
    r.step_by(FINE);
    let first = Frame::of(&r, 0.0);
    assert!((first.low() - floor()).abs() < 0.02, "{}", first.low() - floor());
}
