//! Standing still (ADR 0334): the generated idle, in a proxy clip and in our own Base layer, and the walk beside it.

use civbb_format::Document;
use civbb_format::animator::{
    BlendTree, BlendTreeKind, ChildMotion, Clip, Layer, LayerBlending, LayerGroup, Motion, State, StateMachine,
    Unwritten,
};
use civbb_format::hierarchy::HumanBone as H;
use civbb_format::state::{Entry, Platform};

use crate::defaults::{Run, humanoid};

/// An empty clip called `name`, added to `doc`.
fn empty(doc: &mut Document, name: &str) -> Motion {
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
}

/// [`humanoid`] with a Base layer of its own that stands on an empty `proxy_stand_still`.
fn own_base_layer() -> Document {
    let mut doc = humanoid();
    let motion = empty(&mut doc, "proxy_stand_still");
    with_base(doc, motion)
}

/// As [`own_base_layer`], standing and walking on one blend tree by speed, as the SDK's own Base layer and real
/// avatars have it: `proxy_stand_still` at 0, walking at 1.56 and running at 3.4 m/s.
fn own_standing_tree() -> Document {
    let mut doc = humanoid();
    let speed = Platform::VelocityMagnitude;
    let param = doc.state.entries.len() as u32;
    doc.state.entries.push(Entry::new(speed.name(), speed.kind(), 0.0));
    let children = [
        ("proxy_stand_still", 0.0),
        ("proxy_walk_forward", 1.56),
        ("proxy_run_forward", 3.4),
    ];
    let children = children.map(|(name, threshold)| ChildMotion {
        motion: empty(&mut doc, name),
        threshold,
        position: [0.0; 2],
        direct_param: None,
        time_scale: 1.0,
        cycle_offset: 0.0,
        mirror: false,
    });
    let tree = Motion::BlendTree(Box::new(BlendTree {
        kind: BlendTreeKind::Simple1D { param },
        children: children.into(),
        normalize: false,
    }));
    with_base(doc, tree)
}

/// `doc` with a Base layer that plays `motion`.
fn with_base(mut doc: Document, motion: Motion) -> Document {
    let a = doc.animator.as_mut().expect("the FX layer");
    a.groups.push(LayerGroup {
        name: "Base".into(),
        weight: 1.0,
        blending: LayerBlending::Override,
    });
    let idle = State {
        name: "Idle".into(),
        motion: Some(motion),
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
    };
    a.layers.insert(
        0,
        Layer {
            name: "own".into(),
            group: (a.groups.len() - 1) as u32,
            weight: 1.0,
            blending: LayerBlending::Override,
            mask: None,
            state_machine: StateMachine {
                states: vec![idle],
                default_state: 0,
                entry_transitions: Vec::new(),
                any_state_transitions: Vec::new(),
                junctions: Vec::new(),
            },
        },
    );
    doc
}

#[test]
fn the_idle_moves_chest_and_head_and_leaves_the_feet() {
    for (case, doc) in [
        ("a proxy clip", own_base_layer()),
        ("a blend tree", own_standing_tree()),
        ("our Base layer", humanoid()),
    ] {
        let mut r = Run::of(doc);
        let bones: Vec<H> = (r.doc.avatar().and_then(|a| a.humanoid.as_ref()).expect("a humanoid"))
            .bones
            .iter()
            .map(|b| b.bone)
            .collect();
        r.step(60);
        let at = |r: &Run| bones.iter().map(|&b| r.at(b)).collect::<Vec<_>>();
        let mut frames = vec![at(&r)];
        // One loop.
        for _ in 0..480 {
            r.step(1);
            frames.push(at(&r));
        }
        let of = |b: H| bones.iter().position(|&x| x == b).expect("the bone");
        // How far the bone gets from where it starts, and how wide it moves sideways.
        let moves = |b: H| {
            let (i, start) = (of(b), &frames[0]);
            (frames.iter())
                .flat_map(|f| f[i].iter().zip(&start[i]).map(|(a, z)| (a - z).abs()))
                .fold(0.0, f32::max)
        };
        let wide = |b: H| {
            let (low, high) =
                (frames.iter().map(|f| f[of(b)][0])).fold((f32::MAX, f32::MIN), |(a, z), x| (a.min(x), z.max(x)));
            high - low
        };
        let height = frames[0][of(H::Head)][1];
        let head = wide(H::Head) / height;
        assert!(
            (0.01..0.03).contains(&head),
            "{case}: the head sways {head} of the height"
        );
        assert!(moves(H::Chest) > 0.003, "{case}: the chest moves {}", moves(H::Chest));
        use H::*;
        for b in [
            Hips,
            LeftLowerLeg,
            RightLowerLeg,
            LeftFoot,
            RightFoot,
            LeftToes,
            RightToes,
        ] {
            if bones.contains(&b) {
                assert!(moves(b) < 1e-4, "{case}: {b:?} moves {}", moves(b));
            }
        }
        for (a, z) in frames[0].iter().zip(&frames[480]) {
            assert!(
                (0..3).all(|k| (a[k] - z[k]).abs() < 1e-3),
                "{case}: the loop ends at {z:?}, not {a:?}"
            );
        }
    }
}

/// How often the feet pass each other in `seconds` of a walk at `speed` m/s.
fn steps(doc: Document, speed: f32, seconds: usize) -> usize {
    let mut r = Run::of(doc);
    r.set(Platform::VelocityZ, speed);
    r.set(Platform::VelocityMagnitude, speed);
    r.step(60);
    let mut left_ahead = Vec::new();
    for _ in 0..60 * seconds {
        r.step(1);
        left_ahead.push(r.at(H::LeftFoot)[2] > r.at(H::RightFoot)[2]);
    }
    left_ahead.windows(2).filter(|w| w[0] != w[1]).count()
}

#[test]
fn walking_slowly_keeps_the_pace() {
    // A clip in the standing tree would share the walk's cycle and slow it: 17 without an idle there.
    assert_eq!(steps(humanoid(), 1.0, 8), 17);
    // Where the avatar's own tree has the idle as a child it does share it, and is half as long for that.
    assert_eq!([0.3, 1.0].map(|v| steps(own_standing_tree(), v, 32)), [19, 32]);
}

/// A headset's head is never still, and each return to the idle starts it anew.
#[test]
fn a_swaying_head_does_not_interrupt_the_idle() {
    let mut r = Run::of(humanoid());
    r.step(60);
    let still = r.i.layer(0).expect("the Base layer").current;
    for speed in [0.3, 0.02].repeat(30) {
        r.set(Platform::VelocityMagnitude, speed);
        r.step(5);
        assert_eq!(r.i.layer(0).expect("the Base layer").current, still, "at {speed} m/s");
    }
    r.set(Platform::VelocityMagnitude, 1.0);
    r.step(30);
    assert_ne!(r.i.layer(0).expect("the Base layer").current, still, "walking");
    r.set(Platform::VelocityMagnitude, 0.3);
    r.step(60);
    assert_ne!(r.i.layer(0).expect("the Base layer").current, still, "slowing down");
    r.set(Platform::VelocityMagnitude, 0.1);
    r.step(60);
    assert_eq!(r.i.layer(0).expect("the Base layer").current, still, "stopped");
}
