//! Hands on chains (ADR 0256): the avatar's own global colliders and other avatars' visitors.

use civbb_core::math::Pose;
use civbb_dynamics::{Reach, Rig, State, placed};
use civbb_format::Document;
use civbb_format::dynamics::*;
use civbb_format::hierarchy::Hierarchy;
use civbb_format::math::{Transform, Vec3};

use crate::solver::{chain, g, node, world};

/// Root, Base at (0, 1, 0), three 0.1 m bones hanging below it and a Hand node at the root; `hand` is a sphere of
/// radius 0.05 on `on`, placed in the world at `at` when the avatar rests.
fn avatar(c: Chain, on: u32, at: Vec3) -> Document {
    let mut nodes = vec![node("Root", None, [0.0; 3]), node("Base", Some(0), [0.0, 1.0, 0.0])];
    for i in 0..3 {
        nodes.push(node(&format!("B{i}"), Some(nodes.len() as u32 - 1), [0.0, -0.1, 0.0]));
    }
    nodes.push(node("Hand", Some(0), [0.0; 3]));
    let base = [0.0, [0.0, 1.0, 0.9, 0.8, 0.7, 0.0][on as usize], 0.0];
    let hand = Collider {
        node: on,
        shape: Shape::Sphere { radius: 0.05 },
        position: std::array::from_fn(|k| at[k] - base[k]),
        rotation: [0.0, 0.0, 0.0, 1.0],
        inside: false,
    };
    Document {
        hierarchy: Hierarchy { nodes },
        dynamics: Dynamics {
            chains: vec![Chain {
                root: 1,
                radius: g(0.01),
                ..c
            }],
            colliders: Vec::new(),
            global: vec![hand],
            shared: Vec::new(),
        },
        ..Document::default()
    }
}

/// One frame at 90 Hz.
fn frame(a: &Document, rig: &Rig, s: &mut State) -> Vec<Transform> {
    let mut locals: Vec<Transform> = a.hierarchy.nodes.iter().map(|n| n.rest).collect();
    s.step(rig, Pose::IDENTITY, &mut locals, 1.0 / 90.0);
    locals
}

/// The x of the chain's tip.
fn tip(a: &Document, locals: &[Transform]) -> f32 {
    world(a, locals)[4].pos[0]
}

fn taking(own: bool, others: bool) -> Chain {
    Chain {
        touch: Touch { own, others },
        ..chain(1)
    }
}

/// The chain's tip after two seconds beside the avatar's own hand.
fn own(c: Chain, on: u32) -> f32 {
    settled(&avatar(c, on, [0.03, 0.75, 0.0]))
}

/// The chain's tip after two seconds.
fn settled(a: &Document) -> f32 {
    let rig = Rig::new(a);
    let mut s = State::new(&rig);
    let l = (0..180).map(|_| frame(a, &rig, &mut s)).last().expect("frames");
    tip(a, &l)
}

#[test]
fn an_own_hand_pushes_only_a_chain_that_takes_it_and_does_not_carry_it() {
    assert!(own(taking(true, false), 5) < -0.02);
    assert_eq!(own(taking(false, true), 5), 0.0);
    // On an ancestor of the chain's root, on the root, on a bone it drives.
    for on in [0, 1, 3] {
        assert_eq!(own(taking(true, true), on), 0.0, "node {on}");
    }
}

fn hand(x: f32) -> Reach {
    let at = [x, 0.75, 0.0];
    Reach {
        a: at,
        b: at,
        radius: 0.02,
    }
}

/// The chain's tip in each frame with the visitor at `x(frame)`, and the local poses of the last.
fn visited(c: Chain, frames: usize, x: impl Fn(usize) -> Option<f32>) -> (Vec<f32>, Vec<Transform>) {
    let a = avatar(c, 5, [2.0, 2.0, 2.0]);
    let rig = Rig::new(&a);
    let mut s = State::new(&rig);
    let mut tips = Vec::new();
    let mut locals = Vec::new();
    for f in 0..frames {
        s.visit(x(f).map(|x| ((7, 0), hand(x))));
        locals = frame(&a, &rig, &mut s);
        tips.push(tip(&a, &locals));
    }
    (tips, locals)
}

#[test]
fn a_hand_sweeping_through_pushes_the_chain_which_comes_back() {
    // 0.9 m/s, from 0.15 m on one side to the other, then gone.
    let sweep = |f: usize| (f < 30).then_some(0.15 - 0.01 * f as f32);
    let (tips, _) = visited(taking(false, true), 300, sweep);
    let least = tips.iter().copied().fold(0.0f32, f32::min);
    assert!(least < -0.03, "pushed ahead of the hand: {least}");
    assert!(tips[299].abs() < 1e-3, "and back: {}", tips[299]);
    let (tips, _) = visited(taking(true, false), 300, sweep);
    assert!(tips.iter().all(|x| *x == 0.0), "it takes no others");
}

#[test]
fn a_hand_that_is_not_near_or_jumps_changes_no_bit() {
    let none = visited(taking(false, true), 60, |_| None);
    let far = visited(taking(false, true), 60, |f| Some(3.0 + 0.001 * f as f32));
    // From 3 m on one side to 2 m on the other in one frame.
    let jump = visited(taking(false, true), 60, |f| Some(if f < 30 { 3.0 } else { -2.0 }));
    assert_eq!(far, none);
    assert_eq!(jump, none);
}

#[test]
fn hands_are_placed_where_their_nodes_are() {
    let a = avatar(taking(false, false), 5, [0.1, 0.5, 0.0]);
    let at: Vec<Pose> = world(&a, &a.hierarchy.nodes.iter().map(|n| n.rest).collect::<Vec<_>>());
    let got: Vec<Reach> = placed(&a.dynamics.global, &at, None).collect();
    assert_eq!(got.len(), 1);
    assert_eq!(
        (got[0].a, got[0].b, got[0].radius),
        ([0.1, 0.5, 0.0], [0.1, 0.5, 0.0], 0.05)
    );
}

/// The hand's sphere as the author's global collider instead.
fn shared(c: Chain, on: u32, own: bool) -> Document {
    let mut a = avatar(c, on, [0.03, 0.75, 0.0]);
    a.dynamics.colliders = std::mem::take(&mut a.dynamics.global);
    a.dynamics.shared = vec![Shared {
        collider: 0,
        touch: Touch { own, others: false },
    }];
    a
}

#[test]
fn an_authors_global_collider_pushes_the_avatars_own_chains_that_take_it() {
    assert!(settled(&shared(taking(true, false), 5, true)) < -0.02);
    assert_eq!(settled(&shared(taking(false, true), 5, true)), 0.0);
    assert_eq!(settled(&shared(taking(true, true), 5, false)), 0.0);
    // One the chain names counts once.
    let named = Chain {
        colliders: vec![0],
        ..taking(true, false)
    };
    let both = shared(named.clone(), 5, true);
    assert_eq!(Rig::new(&both).chains[0].colliders, [0]);
    let mut listed = shared(named, 5, true);
    listed.dynamics.shared.clear();
    assert_eq!(settled(&both).to_bits(), settled(&listed).to_bits());
    for on in [0, 1, 3] {
        assert_eq!(settled(&shared(taking(true, true), on, true)), 0.0, "node {on}");
    }
}
