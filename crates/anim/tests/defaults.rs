//! Built-in locomotion (ADR 0108) on the generated humanoid: proxy names, the merged layers, and the poses they
//! play judged by where bones end up (feet on the floor, legs alternating, crouched, prone, seated, floor poses).

use civbb_anim::defaults::{Hand, Kind, POSE, Style, apply, proxy, sitting};
use civbb_anim::frames::derive;
use civbb_anim::muscle::find;
use civbb_anim::{Controller, Instance};
use civbb_core::math::{Pose, transform_point, world_matrices, world_poses};
use civbb_format::animator::{
    Action, Animator, BlendTree, BlendTreeKind, BodyPart, ChildMotion, Clip, Condition, ConditionMode, Curve,
    HumanoidProperty, InterruptionSource, Key, Layer, LayerBlending, LayerGroup, Mask, Motion, NodeProperty, State,
    StateMachine, Target, Transition, TransitionDest, Unwritten,
};
use civbb_format::hierarchy::{BoneNode, HumanBone, Node};
use civbb_format::math::Transform;
use civbb_format::mesh::{Mesh, Skin, Submesh};
use civbb_format::state::{Entry, EntryKind, Platform};
use civbb_format::{Caps, Document, validate};

const DT: f32 = 1.0 / 60.0;

/// The lean corpus avatar with index and middle fingers, muscle frames and an FX layer only.
pub(crate) fn humanoid() -> Document {
    use HumanBone as H;
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    let fingers = [
        (
            H::LeftHand,
            1.0,
            [H::LeftIndexProximal, H::LeftIndexIntermediate, H::LeftIndexDistal],
            0.02,
        ),
        (
            H::LeftHand,
            1.0,
            [H::LeftMiddleProximal, H::LeftMiddleIntermediate, H::LeftMiddleDistal],
            -0.02,
        ),
        (
            H::RightHand,
            -1.0,
            [H::RightIndexProximal, H::RightIndexIntermediate, H::RightIndexDistal],
            0.02,
        ),
        (
            H::RightHand,
            -1.0,
            [H::RightMiddleProximal, H::RightMiddleIntermediate, H::RightMiddleDistal],
            -0.02,
        ),
    ];
    let mut bones = Vec::new();
    for (hand, side, phalanges, z) in fingers {
        let h = doc.avatar().unwrap().humanoid.as_ref().unwrap();
        let mut parent = h.node(hand).unwrap();
        for (k, bone) in phalanges.into_iter().map(Some).chain([None]).enumerate() {
            let offset = if k == 0 {
                [side * 0.08, 0.0, z]
            } else {
                [side * 0.03, 0.0, 0.0]
            };
            doc.hierarchy.nodes.push(Node {
                name: format!("{bone:?}{parent}"),
                parent: Some(parent),
                rest: Transform {
                    translation: offset,
                    ..Transform::default()
                },
                active: true,
            });
            parent = (doc.hierarchy.nodes.len() - 1) as u32;
            if let Some(bone) = bone {
                bones.push(BoneNode { bone, node: parent });
            }
        }
    }
    let hierarchy = doc.hierarchy.clone();
    let h = doc.avatar_mut().unwrap().humanoid.as_mut().unwrap();
    h.bones.extend(bones);
    h.muscle_frames = derive(&hierarchy, h);
    doc
}

pub(crate) struct Run {
    pub(crate) doc: Document,
    pub(crate) c: Controller,
    pub(crate) i: Instance,
}

impl Run {
    pub(crate) fn new() -> Self {
        Self::of(humanoid())
    }

    /// `doc`, a humanoid, with the built-in defaults.
    pub(crate) fn of(mut doc: Document) -> Self {
        assert!(apply(&mut doc));
        validate(&doc, &Caps::default(), |_| true).unwrap();
        let c = Controller::new(&doc).unwrap();
        let i = Instance::new(&c, true);
        Run { doc, c, i }
    }

    pub(crate) fn set(&mut self, p: Platform, v: f32) {
        self.i.set_platform(&self.c, p, v);
    }

    pub(crate) fn step(&mut self, frames: usize) {
        for _ in 0..frames {
            self.i.update(&self.c, DT);
        }
    }

    /// One frame of `dt` seconds.
    pub(crate) fn step_by(&mut self, dt: f32) {
        self.i.update(&self.c, dt);
    }

    /// World position of `bone` in the current pose.
    pub(crate) fn at(&self, bone: HumanBone) -> [f32; 3] {
        let nodes = &self.doc.hierarchy.nodes;
        let mut locals: Vec<_> = nodes.iter().map(|n| n.rest).collect();
        let mut active: Vec<_> = nodes.iter().map(|n| n.active).collect();
        self.i.write_nodes(&self.c, &mut locals, &mut active);
        let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
        let world = world_poses(&parents, Pose::IDENTITY, &locals);
        let h = self.doc.avatar().unwrap().humanoid.as_ref().unwrap();
        world[h.node(bone).unwrap() as usize].pos
    }

    /// The lowest human bone's height.
    pub(crate) fn low(&self) -> f32 {
        let h = self.doc.avatar().unwrap().humanoid.as_ref().unwrap();
        h.bones.iter().map(|b| self.at(b.bone)[1]).fold(f32::INFINITY, f32::min)
    }

    /// The lowest vertex of the shown body skin: those whose strongest joint is a human bone outside the arms.
    pub(crate) fn skin_low(&self) -> f32 {
        let nodes = &self.doc.hierarchy.nodes;
        let mut locals: Vec<_> = nodes.iter().map(|n| n.rest).collect();
        let mut active: Vec<_> = nodes.iter().map(|n| n.active).collect();
        self.i.write_nodes(&self.c, &mut locals, &mut active);
        let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
        let world = world_matrices(&parents, Pose::IDENTITY, &locals);
        let h = self.doc.avatar().unwrap().humanoid.as_ref().unwrap();
        let body: Vec<u32> = (h.bones.iter())
            .filter(|b| {
                let name = format!("{:?}", b.bone);
                !["Shoulder", "Arm", "Hand", "Thumb", "Index", "Middle", "Ring", "Little"]
                    .iter()
                    .any(|part| name.contains(part))
            })
            .map(|b| b.node)
            .collect();
        let mut low = f32::INFINITY;
        for mesh in self.doc.meshes.iter().filter(|m| !m.hidden && active[m.node as usize]) {
            let skin = mesh.skin.as_ref().unwrap();
            for ((p, joints), weights) in mesh.positions.iter().zip(&skin.vertex_joints).zip(&skin.vertex_weights) {
                let strongest = (0..4).fold(0, |a, k| if weights[k] > weights[a] { k } else { a });
                if !body.contains(&skin.joints[usize::from(joints[strongest])]) {
                    continue;
                }
                let y: f32 = (0..4)
                    .map(|k| {
                        let j = usize::from(joints[k]);
                        let at = transform_point(&skin.inverse_bind[j], *p);
                        weights[k] * transform_point(&world[skin.joints[j] as usize], at)[1]
                    })
                    .sum();
                low = low.min(y);
            }
        }
        low
    }
}

/// The node of `bone`, and where it rests.
pub(crate) fn bone(doc: &Document, bone: HumanBone) -> (u32, [f32; 3]) {
    let nodes = &doc.hierarchy.nodes;
    let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
    let rest: Vec<_> = nodes.iter().map(|n| n.rest).collect();
    let world = world_poses(&parents, Pose::IDENTITY, &rest);
    let node = doc.avatar().unwrap().humanoid.as_ref().unwrap().node(bone).unwrap();
    (node, world[node as usize].pos)
}

/// Adds a mesh of `corners` around `at` that follows `node`, which rests at `at`.
pub(crate) fn add_mesh(doc: &mut Document, node: u32, at: [f32; 3], corners: &[[f32; 3]]) {
    let mut inverse = [0.0; 16];
    for k in 0..4 {
        inverse[k * 5] = 1.0;
    }
    inverse[12..15].copy_from_slice(&at.map(|v| -v));
    let n = corners.len();
    let indices: Vec<u32> = (2..n as u32).flat_map(|k| [0, k - 1, k]).collect();
    let body = doc.meshes[0].node;
    doc.meshes.push(Mesh {
        name: format!("Added_{}", doc.meshes.len()),
        node: body,
        positions: corners.iter().map(|c| std::array::from_fn(|k| at[k] + c[k])).collect(),
        normals: vec![[0.0, 1.0, 0.0]; n],
        submeshes: vec![Submesh {
            first_index: 0,
            index_count: indices.len() as u32,
            material: 0,
        }],
        indices,
        skin: Some(Skin {
            joints: vec![node],
            inverse_bind: vec![inverse],
            vertex_joints: vec![[0; 4]; n],
            vertex_weights: vec![[1.0, 0.0, 0.0, 0.0]; n],
        }),
        ..Mesh::default()
    });
}

/// The corners of a box reaching `half` from its middle on each axis.
fn cube(half: f32) -> Vec<[f32; 3]> {
    (0..8)
        .map(|i| std::array::from_fn(|k| if i & (1 << k) == 0 { -half } else { half }))
        .collect()
}

/// The rest pose's lowest human bone: the floor every grounded pose keeps.
pub(crate) fn floor() -> f32 {
    let doc = humanoid();
    let nodes = &doc.hierarchy.nodes;
    let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
    let world = world_poses(
        &parents,
        Pose::IDENTITY,
        &nodes.iter().map(|n| n.rest).collect::<Vec<_>>(),
    );
    let h = doc.avatar().unwrap().humanoid.as_ref().unwrap();
    h.bones
        .iter()
        .map(|b| world[b.node as usize].pos[1])
        .fold(f32::INFINITY, f32::min)
}

#[test]
fn proxy_names_map_to_generated_clips() {
    let gait = |style, forward, right| Some(Kind::Gait { style, forward, right });
    let d = std::f32::consts::FRAC_1_SQRT_2;
    assert_eq!(proxy("proxy_stand_still"), Some(Kind::Idle { breaths: 2 }));
    assert_eq!(proxy("proxy_stand_still3"), Some(Kind::Idle { breaths: 2 }));
    assert_eq!(proxy("proxy_idle 1"), Some(Kind::Idle { breaths: 2 }));
    assert_eq!(proxy("proxy_walk_forward"), gait(Style::Walk, 1.0, 0.0));
    assert_eq!(proxy("proxy_walk_backward"), gait(Style::Walk, -1.0, 0.0));
    assert_eq!(proxy("proxy_strafe_right_135"), gait(Style::Walk, -d, d));
    assert_eq!(proxy("proxy_run_strafe_right_45"), gait(Style::Run, d, d));
    assert_eq!(proxy("proxy_sprint_forward"), gait(Style::Sprint, 1.0, 0.0));
    assert_eq!(proxy("proxy_crouch_still"), gait(Style::Crouch, 0.0, 0.0));
    assert_eq!(proxy("proxy_crouch_walk_right"), gait(Style::Crouch, 0.0, 1.0));
    assert_eq!(proxy("proxy_low_crawl_still"), gait(Style::Crawl, 0.0, 0.0));
    assert_eq!(proxy("proxy_low_crawl_forward"), gait(Style::Crawl, 1.0, 0.0));
    assert_eq!(proxy("proxy_fall_long"), Some(Kind::Fall));
    assert_eq!(proxy("proxy_landing"), Some(Kind::Land { deep: true }));
    assert_eq!(proxy("proxy_afk"), Some(Kind::Afk));
    assert_eq!(proxy("proxy_sit"), Some(Kind::Sit));
    assert_eq!(proxy("proxy_hands_idle2"), Some(Kind::Hands(Hand::Idle)));
    assert_eq!(proxy("proxy_hands_thumbs_up"), Some(Kind::Hands(Hand::ThumbsUp)));
    // Other names are not proxies.
    assert_eq!(proxy("proxy_moonwalk"), None);
    assert_eq!(proxy("walk_forward"), None);
}

#[test]
fn empty_proxy_clips_are_filled_and_others_kept() {
    let mut doc = humanoid();
    let empty = |name: &str| Clip {
        name: name.into(),
        length: 0.0,
        looping: false,
        root: None,
        reference_time: 0.0,
        curves: Vec::new(),
    };
    doc.clips.push(empty("proxy_hands_fist"));
    doc.clips.push(empty("proxy_moonwalk"));
    let mut own = doc.clips[0].clone();
    own.name = "proxy_walk_forward".into();
    let kept = own.clone();
    doc.clips.push(own);
    let n = doc.clips.len();
    apply(&mut doc);
    let fist = &doc.clips[n - 3];
    let index = find("LeftHand.Index.2 Stretched").unwrap();
    let curl = fist.curves.iter().find(|c| {
        c.target
            == Target::Humanoid {
                property: civbb_anim::muscle::property(index),
            }
    });
    assert_eq!(curl.unwrap().keys[0].value, -1.0, "a fist curls the fingers");
    assert!(!fist.curves.iter().any(|c| matches!(
        c.target,
        Target::Humanoid {
            property: HumanoidProperty::Body { .. }
        }
    )));
    assert!(doc.clips[n - 2].curves.is_empty(), "unknown names stay empty");
    assert_eq!(doc.clips[n - 1], kept, "a creator's own clip under a proxy name stays");
}

#[test]
fn layers_are_added_only_to_empty_groups() {
    let mut doc = humanoid();
    let fx = doc.animator.as_ref().unwrap().layers.len();
    assert!(apply(&mut doc));
    let a = doc.animator.as_ref().unwrap();
    let names: Vec<_> = a.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names.len(), fx + 4);
    assert_eq!(names[..3], ["civbb/locomotion", "civbb/hand_left", "civbb/hand_right"]);
    assert_eq!(a.groups[a.layers[0].group as usize].name, "Base");
    assert_eq!(a.groups[a.layers[1].group as usize].name, "Gesture");
    let action = names.iter().position(|n| *n == "civbb/action").unwrap();
    assert_eq!(a.groups[a.layers[action].group as usize].name, "Action");
    validate(&doc, &Caps::default(), |_| true).unwrap();
    // A second merge finds both groups filled and only proxies to fill.
    let before = doc.clone();
    assert!(!apply(&mut doc));
    assert_eq!(doc, before);
}

#[test]
fn idle_stands_on_the_floor_with_the_arms_down() {
    let mut r = Run::new();
    r.step(30);
    assert!(
        (r.low() - floor()).abs() < 0.01,
        "lowest bone {} floor {}",
        r.low(),
        floor()
    );
    for (hand, shoulder) in [
        (HumanBone::LeftHand, HumanBone::LeftUpperArm),
        (HumanBone::RightHand, HumanBone::RightUpperArm),
    ] {
        assert!(r.at(hand)[1] < r.at(shoulder)[1] - 0.3, "{hand:?} hangs");
    }
}

#[test]
fn walking_alternates_the_feet_on_the_floor_and_swings_the_arms_against_them() {
    let mut r = Run::new();
    r.set(Platform::VelocityZ, 2.0);
    r.set(Platform::VelocityMagnitude, 2.0);
    r.step(30);
    let (mut ahead, mut behind, mut against) = (0.0f32, 0.0f32, 0.0f32);
    for _ in 0..60 {
        r.step(1);
        let feet = r.at(HumanBone::LeftFoot)[2] - r.at(HumanBone::RightFoot)[2];
        let hands = r.at(HumanBone::LeftHand)[2] - r.at(HumanBone::RightHand)[2];
        ahead = ahead.max(feet);
        behind = behind.min(feet);
        against += feet * hands;
        assert!(
            (r.low() - floor()).abs() < 0.02,
            "lowest bone {} floor {}",
            r.low(),
            floor()
        );
    }
    assert!(ahead > 0.25 && behind < -0.25, "stride {behind}..{ahead}");
    assert!(against < 0.0, "arms swing with the legs");
}

#[test]
fn strafing_steps_the_legs_apart_without_crossing() {
    let mut r = Run::new();
    r.set(Platform::VelocityX, 2.0);
    r.set(Platform::VelocityMagnitude, 2.0);
    r.step(30);
    let (mut widest, mut narrowest) = (0.0f32, f32::INFINITY);
    for _ in 0..60 {
        r.step(1);
        let apart = r.at(HumanBone::LeftFoot)[0] - r.at(HumanBone::RightFoot)[0];
        widest = widest.max(apart);
        narrowest = narrowest.min(apart);
    }
    assert!(widest > 0.35, "legs step out: {widest}");
    assert!(narrowest > 0.1, "legs do not cross: {narrowest}");
}

#[test]
fn crouching_lowers_the_hips_and_bends_the_knees_forward() {
    let mut r = Run::new();
    let standing = r.at(HumanBone::Hips)[1];
    r.set(Platform::Upright, 0.55);
    r.step(60);
    let hips = r.at(HumanBone::Hips);
    assert!(hips[1] < 0.8 * standing, "hips {} standing {standing}", hips[1]);
    assert!(r.at(HumanBone::LeftLowerLeg)[2] > hips[2] + 0.2, "knees forward");
    assert!((r.low() - floor()).abs() < 0.01);
}

#[test]
fn prone_lies_face_down_with_the_head_forward() {
    let mut r = Run::new();
    r.set(Platform::Upright, 0.25);
    r.step(60);
    let (head, hips) = (r.at(HumanBone::Head), r.at(HumanBone::Hips));
    assert!(head[1] < 0.35 && hips[1] < 0.35, "head {head:?} hips {hips:?}");
    assert!(head[2] > hips[2] + 0.4, "head ahead of the hips: {head:?} {hips:?}");
    assert!((r.low() - floor()).abs() < 0.01);
}

#[test]
fn falling_and_landing_follow_grounded() {
    let mut r = Run::new();
    r.set(Platform::Grounded, 0.0);
    r.step(30);
    assert_eq!(r.i.layer(0).unwrap().current, 3);
    r.set(Platform::Grounded, 1.0);
    r.step(30);
    assert_eq!(r.i.layer(0).unwrap().current, 0);
}

#[test]
fn afk_and_sitting_play_on_the_action_layer() {
    let mut r = Run::new();
    r.step(10);
    let head = r.at(HumanBone::Head);
    r.set(Platform::Afk, 1.0);
    r.step(60);
    assert!(r.at(HumanBone::Head)[1] < head[1] - 0.018, "the head drops");
    r.set(Platform::Afk, 0.0);
    r.step(60);
    assert!((r.at(HumanBone::Head)[1] - head[1]).abs() < 0.01, "and comes back");
    r.set(Platform::Seated, 1.0);
    r.step(60);
    let (knee, hips) = (r.at(HumanBone::LeftLowerLeg), r.at(HumanBone::Hips));
    assert!(
        knee[2] > hips[2] + 0.3 && (knee[1] - hips[1]).abs() < 0.15,
        "knee {knee:?} hips {hips:?}"
    );
}

#[test]
fn floor_poses_play_on_the_pose_entry_and_stay_on_the_floor() {
    let mut r = Run::new();
    let pose = r.doc.state.find(POSE).expect("the pose entry") as usize;
    r.step(10);
    let (head, standing) = (r.at(HumanBone::Head), r.at(HumanBone::Hips)[1]);
    // Sitting: hips down near the floor, knees ahead of them.
    r.i.params[pose] = 1.0;
    r.step(60);
    let (knee, hips) = (r.at(HumanBone::LeftLowerLeg), r.at(HumanBone::Hips));
    assert!(hips[1] < 0.4 * standing, "hips {hips:?} standing {standing}");
    assert!(knee[2] > hips[2] + 0.2, "knee {knee:?} hips {hips:?}");
    assert!(r.skin_low().abs() < 0.01, "{}", r.skin_low());
    // Lying on the back: head and hips low, the head behind the hips (avatars face +Z).
    r.i.params[pose] = 2.0;
    r.step(60);
    let (h, hips) = (r.at(HumanBone::Head), r.at(HumanBone::Hips));
    assert!(h[1] < 0.35 && hips[1] < 0.35, "head {h:?} hips {hips:?}");
    assert!(h[2] < hips[2] - 0.4, "head behind the hips: {h:?} {hips:?}");
    assert!(r.skin_low().abs() < 0.01, "{}", r.skin_low());
    r.i.params[pose] = 0.0;
    r.step(60);
    assert!((r.at(HumanBone::Head)[1] - head[1]).abs() < 0.01, "and stands again");
}

#[test]
fn gestures_pose_each_hand_and_the_fist_follows_its_weight() {
    let mut r = Run::new();
    let slot = |r: &Run, name: &str| {
        let m = find(name).unwrap();
        let targets = &r.c.bound.bindings.targets;
        let slot = targets
            .iter()
            .position(|t| *t == civbb_anim::Target::Muscle(m))
            .unwrap();
        r.i.pose()[slot]
    };
    let (left, right) = ("LeftHand.Index.2 Stretched", "RightHand.Index.2 Stretched");
    r.step(10);
    let idle = slot(&r, left);
    assert!(idle > 0.0 && slot(&r, right) == idle, "relaxed hands");
    r.set(Platform::GestureLeft, 1.0);
    r.set(Platform::GestureLeftWeight, 0.5);
    r.step(30);
    assert!(
        (slot(&r, left) - (idle - 1.0) / 2.0).abs() < 1e-4,
        "half a fist: {}",
        slot(&r, left)
    );
    assert_eq!(slot(&r, right), idle, "the other hand stays");
    r.set(Platform::GestureLeftWeight, 1.0);
    r.set(Platform::GestureRight, 3.0);
    r.step(30);
    assert_eq!(slot(&r, left), -1.0);
    assert_eq!(slot(&r, right), 1.0, "pointing");
    assert_eq!(slot(&r, "RightHand.Middle.2 Stretched"), -1.0);
}

#[test]
fn the_sit_height_is_the_hips_height_in_the_playing_sit_pose() {
    // Also with a root that is scaled, which the poser leaves out.
    for scale in [1.0, 2.0] {
        let mut doc = humanoid();
        doc.hierarchy.nodes[0].rest.scale = [scale; 3];
        let fitted = sitting(&doc).expect("a humanoid");
        // The generated avatar's hips are 0.95 m up.
        assert!((fitted.rest_hips - 0.95 * scale).abs() < 1e-4, "{fitted:?}");
        let mut r = Run::of(doc);
        r.set(Platform::Seated, 1.0);
        r.step(60);
        let hips = r.at(HumanBone::Hips)[1];
        assert!((hips - fitted.hips).abs() < 0.01, "{hips} {fitted:?} at {scale}");
        assert!(fitted.hips < fitted.rest_hips - 0.1 * scale, "{fitted:?}");
    }
    assert_eq!(sitting(&civbb_corpus::world()), None);
}

/// Where hips and feet are in idle, on a chair and sitting and lying on the floor.
fn places(doc: Document) -> Vec<[f32; 3]> {
    let mut r = Run::of(doc);
    let pose = r.doc.state.find(POSE).expect("the pose entry") as usize;
    let mut places = Vec::new();
    for (seated, floor_pose) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (0.0, 2.0)] {
        r.set(Platform::Seated, seated);
        r.i.params[pose] = floor_pose;
        r.step(60);
        places.extend([HumanBone::Hips, HumanBone::Head, HumanBone::LeftFoot].map(|b| r.at(b)));
    }
    places
}

fn assert_same(a: &[[f32; 3]], b: &[[f32; 3]]) {
    for (i, (a, b)) in a.iter().zip(b).enumerate() {
        assert!((a[1] - b[1]).abs() < 0.01, "pose {} bone {}: {a:?} {b:?}", i / 3, i % 3);
    }
}

#[test]
fn fingers_that_hang_low_do_not_lift_a_pose() {
    let mut doc = humanoid();
    let (tip, _) = bone(&doc, HumanBone::LeftIndexDistal);
    // Along the hand, so down where the arm hangs, as a wing's feather mapped as a finger is.
    doc.hierarchy.nodes[tip as usize].rest.translation[0] += 1.2;
    assert_same(&places(doc), &places(humanoid()));
}

#[test]
fn floor_poses_rest_on_the_skin() {
    let mut thick = humanoid();
    let (chest, at) = bone(&thick, HumanBone::Chest);
    add_mesh(&mut thick, chest, at, &cube(0.3));
    for doc in [humanoid(), thick] {
        let mut r = Run::of(doc);
        let pose = r.doc.state.find(POSE).expect("the pose entry") as usize;
        for floor_pose in [1.0, 2.0] {
            r.i.params[pose] = floor_pose;
            r.step(60);
            assert!(r.skin_low().abs() < 0.01, "pose {floor_pose}: {}", r.skin_low());
        }
    }
}

#[test]
fn skin_on_arms_hair_and_strays_does_not_lift_a_pose() {
    let mut doc = humanoid();
    let strip: Vec<[f32; 3]> = (0..40)
        .map(|i| [(i % 2) as f32 * 0.02, -0.04 * i as f32, -0.04 * i as f32])
        .collect();
    let (head, at) = bone(&doc, HumanBone::Head);
    doc.hierarchy.nodes.push(Node {
        name: "Hair".into(),
        parent: Some(head),
        rest: Transform::default(),
        active: true,
    });
    let hair = (doc.hierarchy.nodes.len() - 1) as u32;
    add_mesh(&mut doc, hair, at, &strip);
    let (hand, at) = bone(&doc, HumanBone::LeftHand);
    add_mesh(&mut doc, hand, at, &strip);
    // One vertex of the body mesh far behind the chest: below the back when lying.
    let (chest, at) = bone(&doc, HumanBone::Chest);
    let body = &mut doc.meshes[0];
    let skin = body.skin.as_mut().unwrap();
    let joint = skin.joints.iter().position(|&j| j == chest).expect("a chest joint");
    skin.vertex_joints.push([joint as u16, 0, 0, 0]);
    skin.vertex_weights.push([1.0, 0.0, 0.0, 0.0]);
    body.positions.push([at[0], at[1], at[2] - 1.0]);
    body.normals.push([0.0, 0.0, -1.0]);
    body.uv0.push([0.0; 2]);
    assert_same(&places(doc), &places(humanoid()));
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

/// The humanoid with an Action layer as the platform's own is: at weight 0 on the seat, where its `Sit` only plays the
/// sitting clip, and up for a seated emote.
fn own_action_layer() -> Document {
    let mut doc = humanoid();
    let mut entry = |name: &str, kind| {
        let i = doc.state.entries.len() as u32;
        doc.state.entries.push(Entry::new(name, kind, 0.0));
        i
    };
    let seated = entry(Platform::Seated.name(), Platform::Seated.kind());
    let emote = entry("emote", EntryKind::Bool);
    let when = |param, mode| Condition {
        param,
        mode,
        threshold: 0.0,
    };
    let mut motion = |name: &str| {
        doc.clips.push(Clip {
            name: name.into(),
            length: 0.0,
            looping: false,
            root: None,
            reference_time: 0.0,
            curves: Vec::new(),
        });
        Motion::Clip {
            clip: (doc.clips.len() - 1) as u32,
        }
    };
    let (sit, point) = (motion("proxy_sit"), motion("proxy_seated_point"));
    let a = doc.animator.get_or_insert_with(Animator::default);
    let group = a.groups.len() as u32;
    a.groups.push(LayerGroup {
        name: "Action".into(),
        weight: 0.0,
        blending: LayerBlending::Override,
    });
    let state = |name: &str, motion: Option<Motion>, weight: Option<f32>, transitions| State {
        name: name.into(),
        motion,
        speed: 1.0,
        speed_param: None,
        cycle_offset: 0.0,
        cycle_offset_param: None,
        time_param: None,
        unwritten: Unwritten::Hold,
        mirror: false,
        mirror_param: None,
        transitions,
        actions: (weight.into_iter())
            .map(|goal| Action::GroupWeight {
                group,
                goal,
                duration: 0.25,
            })
            .collect(),
    };
    let states = vec![
        state(
            "Wait",
            None,
            None,
            vec![transition(1, vec![when(seated, ConditionMode::If)], None)],
        ),
        state(
            "Sit",
            Some(sit.clone()),
            None,
            vec![
                transition(0, vec![when(seated, ConditionMode::IfNot)], None),
                transition(2, vec![when(emote, ConditionMode::If)], None),
            ],
        ),
        state(
            "Prepare Sitting",
            Some(sit.clone()),
            Some(1.0),
            vec![transition(3, Vec::new(), Some(0.5))],
        ),
        state("Point", Some(point), None, vec![transition(4, Vec::new(), Some(0.8))]),
        state(
            "BlendOut Sit",
            Some(sit),
            Some(0.0),
            vec![transition(1, Vec::new(), Some(0.5))],
        ),
    ];
    a.layers.push(Layer {
        name: "own".into(),
        group,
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
    doc
}

#[test]
fn an_avatar_with_an_action_layer_of_its_own_sits() {
    let mut r = Run::of(own_action_layer());
    let names: Vec<_> = (r.doc.animator.as_ref().unwrap().layers.iter())
        .map(|l| l.name.as_str())
        .collect();
    let at = |name| names.iter().position(|n| *n == name).expect(name);
    assert!(at("civbb/locomotion") < at("civbb/sitting"));
    assert!(at("civbb/sitting") < at("civbb/hand_left") && at("civbb/sitting") < at("own"));
    assert!(!names.contains(&"civbb/action"));
    let mut twice = r.doc.clone();
    assert!(!apply(&mut twice));
    assert_eq!(twice, r.doc);

    let fitted = sitting(&own_action_layer()).expect("a humanoid");
    r.step(30);
    let standing = r.at(HumanBone::Hips)[1];
    r.set(Platform::Seated, 1.0);
    r.step(60);
    let (hips, hand) = (r.at(HumanBone::Hips)[1], r.at(HumanBone::RightHand));
    assert!((hips - fitted.hips).abs() < 0.01, "{hips} {fitted:?}");
    let emote = r.doc.state.find("emote").unwrap() as usize;
    r.i.params[emote] = 1.0;
    r.step(1);
    r.i.params[emote] = 0.0;
    r.step(50);
    let pointing = r.at(HumanBone::RightHand);
    assert!(pointing[1] > hand[1] + 0.2, "the emote plays: {hand:?} {pointing:?}");
    assert!((r.at(HumanBone::Hips)[1] - fitted.hips).abs() < 0.01, "on the seat");
    r.step(400);
    let after = r.at(HumanBone::RightHand);
    assert!((after[2] - hand[2]).abs() < 0.01, "and sits again: {hand:?} {after:?}");
    assert!((r.at(HumanBone::Hips)[1] - fitted.hips).abs() < 0.01);
    r.set(Platform::Seated, 0.0);
    r.step(60);
    assert!((r.at(HumanBone::Hips)[1] - standing).abs() < 0.01, "stands up");
}

#[test]
fn floor_poses_hand_over_without_standing_up() {
    // Seated and the floor pose, from and to.
    let floor_sit = (0.0, 1.0);
    let lying = (0.0, 2.0);
    for (from, to) in [
        (floor_sit, lying),
        (lying, floor_sit),
        (floor_sit, (1.0, 1.0)),
        (lying, (1.0, 2.0)),
    ] {
        let mut r = Run::new();
        let pose = r.doc.state.find(POSE).expect("the pose entry") as usize;
        r.i.params[pose] = from.1;
        r.step(60);
        let before = r.at(HumanBone::Head)[1];
        r.set(Platform::Seated, to.0);
        r.i.params[pose] = to.1;
        let heads: Vec<f32> = (0..60)
            .map(|_| {
                r.step(1);
                r.at(HumanBone::Head)[1]
            })
            .collect();
        let most = before.max(heads[59]) + 0.01;
        let high = heads.iter().copied().fold(0.0, f32::max);
        assert!(high <= most, "{from:?} to {to:?}: {high} over {most}");
        assert!((heads[59] - before).abs() > 0.1, "{from:?} to {to:?} changes the pose");
    }
}

/// A document's weights, bind matrices and human scale are only checked for being finite.
#[test]
fn skin_with_absurd_weights_rests_on_the_bones() {
    // With the last human scale the bound on the skin's height overflows to infinity, as the height does.
    for (weight, human_scale, bind_y) in [(1e30, 0.0, None), (3e38, 0.0, None), (3e38, 1e37, Some(-10.0))] {
        let mut doc = humanoid();
        if human_scale > 0.0 {
            doc.avatar_mut().unwrap().humanoid.as_mut().unwrap().human_scale = human_scale;
        }
        for mesh in &mut doc.meshes {
            let skin = mesh.skin.as_mut().unwrap();
            for weights in &mut skin.vertex_weights {
                *weights = weights.map(|w| if w > 0.0 { weight } else { 0.0 });
            }
            for bind in &mut skin.inverse_bind {
                bind[13] = bind_y.unwrap_or(bind[13]);
            }
        }
        apply(&mut doc);
        for name in ["civbb/floor_sit", "civbb/lie"] {
            let clip = doc.clips.iter().find(|c| c.name == name).expect(name);
            let far =
                (clip.curves.iter().flat_map(|c| &c.keys)).find(|k| !k.value.is_finite() || k.value.abs() >= 10.0);
            let case = format!("weights of {weight}, human scale {human_scale}");
            assert_eq!(far, None, "{name} with {case}");
        }
    }
}

/// Where every human bone is, and how far the node `prop` is from the origin along x.
fn bones(r: &Run) -> Vec<[f32; 3]> {
    let h = r.doc.avatar().unwrap().humanoid.as_ref().unwrap();
    h.bones.iter().map(|b| r.at(b.bone)).collect()
}

/// [`humanoid`] with an FX layer that plays `motion`, which may name two clips: 0 an empty `proxy_hands_idle`, 1 one
/// that moves a plain node, returned, by 1 m.
fn fx_layer(mask: Option<Mask>, motion: impl Fn(Motion, Motion, u32) -> Motion) -> (Document, u32) {
    let mut doc = humanoid();
    // Between the two children of a blend tree.
    let half = doc.state.entries.len() as u32;
    doc.state.entries.push(Entry::new("half", EntryKind::Float, 1.0));
    doc.hierarchy.nodes.push(Node {
        name: "Prop".into(),
        parent: Some(0),
        rest: Transform::default(),
        active: true,
    });
    let prop = (doc.hierarchy.nodes.len() - 1) as u32;
    let key = |time| Key {
        time,
        value: 1.0,
        in_tangent: 0.0,
        out_tangent: 0.0,
    };
    let moves = Curve {
        target: Target::Node {
            node: prop,
            property: NodeProperty::Translation { component: 0 },
        },
        keys: vec![key(0.0), key(1.0)],
    };
    let [empty, node] = [("proxy_hands_idle", Vec::new()), ("prop", vec![moves])].map(|(name, curves)| {
        doc.clips.push(Clip {
            name: name.into(),
            length: 1.0,
            looping: true,
            root: None,
            reference_time: 0.0,
            curves,
        });
        Motion::Clip {
            clip: (doc.clips.len() - 1) as u32,
        }
    });
    let a = doc.animator.get_or_insert_with(Animator::default);
    let group = a.groups.iter().position(|g| g.name == "FX").expect("an FX group") as u32;
    a.layers.push(Layer {
        name: "hands".into(),
        group,
        weight: 1.0,
        blending: LayerBlending::Override,
        mask,
        state_machine: StateMachine {
            states: vec![State {
                name: "Hands".into(),
                motion: Some(motion(empty, node, half)),
                speed: 1.0,
                speed_param: None,
                cycle_offset: 0.0,
                cycle_offset_param: None,
                time_param: None,
                unwritten: Unwritten::Hold,
                mirror: false,
                mirror_param: None,
                transitions: Vec::new(),
                actions: Vec::new(),
            }],
            default_state: 0,
            entry_transitions: Vec::new(),
            any_state_transitions: Vec::new(),
            junctions: Vec::new(),
        },
    });
    (doc, prop)
}

/// A layer with muscles writes the whole human pose, and `apply` gives an empty hand clip muscles after the importer
/// has looked for them.
#[test]
fn a_filled_clip_in_fx_moves_no_muscle() {
    let postures = |doc: Document| {
        let mut r = Run::of(doc);
        let mut all = Vec::new();
        for (upright, seated) in [(0.55, 0.0), (1.0, 1.0)] {
            r.set(Platform::Upright, upright);
            r.set(Platform::Seated, seated);
            r.step(60);
            all.extend(bones(&r));
        }
        (r, all)
    };
    let (_, without) = postures(humanoid());
    let clip: fn(Motion, Motion, u32) -> Motion = |empty, _, _| empty;
    // Both clips of a blend tree at once.
    let tree: fn(Motion, Motion, u32) -> Motion = |empty, node, param| {
        let child = |motion, threshold| ChildMotion {
            motion,
            threshold,
            position: [0.0; 2],
            direct_param: None,
            time_scale: 1.0,
            cycle_offset: 0.0,
            mirror: false,
        };
        Motion::BlendTree(Box::new(BlendTree {
            kind: BlendTreeKind::Simple1D { param },
            children: vec![child(empty, 0.0), child(node, 2.0)],
            normalize: false,
        }))
    };
    for (what, motion) in [("a clip", clip), ("a blend tree", tree)] {
        let (doc, prop) = fx_layer(None, motion);
        let (r, with) = postures(doc);
        for (a, b) in with.iter().zip(&without) {
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-4), "{what}: {a:?} {b:?}");
        }
        if what == "a blend tree" {
            let mut locals: Vec<_> = r.doc.hierarchy.nodes.iter().map(|n| n.rest).collect();
            let mut active: Vec<_> = r.doc.hierarchy.nodes.iter().map(|n| n.active).collect();
            r.i.write_nodes(&r.c, &mut locals, &mut active);
            assert!(locals[prop as usize].translation[0] > 0.4, "the node still moves");
        }
        let mut twice = r.doc.clone();
        assert!(!apply(&mut twice));
        assert_eq!(twice, r.doc);
    }
    // A layer with a mask keeps it.
    let mask = Mask {
        body_parts: vec![BodyPart::LeftFingers],
        transforms: None,
    };
    let nothing = Mask::default();
    // What the first FX layer and the one with the filled clip have before, and the latter after: as in VRChat, a mask
    // of the author's on the first layer leaves FX alone, and without one no later layer's mask lets muscles through.
    // One that passes nothing is the importer's.
    for (first, before, after) in [
        (None, Some(&mask), Some(&nothing)),
        (Some(&mask), None, None),
        (Some(&nothing), None, Some(&nothing)),
    ] {
        let (mut doc, _) = fx_layer(before.cloned(), clip);
        let a = doc.animator.as_mut().unwrap();
        let fx = a.layers.iter().position(|l| a.groups[l.group as usize].name == "FX");
        a.layers[fx.unwrap()].mask = first.cloned();
        apply(&mut doc);
        let layers = &doc.animator.as_ref().unwrap().layers;
        let hands = layers.iter().find(|l| l.name == "hands").expect("the layer");
        assert_eq!(hands.mask.as_ref(), after, "first {first:?}, before {before:?}");
    }
}
