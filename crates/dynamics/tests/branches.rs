//! A bone in the middle of a chain with several children (ADR 0267): with `MultiChild::Ignore` it turns with its parent only, and
//! each child sags for itself.

use civbb_core::math::{Pose, length, normalize, sub};
use civbb_dynamics::{Rig, State};
use civbb_format::Document;
use civbb_format::dynamics::*;
use civbb_format::hierarchy::Hierarchy;

use crate::solver::{chain, g, node, world};

/// Root, Base at (0, 1, 0) and from there along +X: A, Fork, and at the fork two bones of two nodes each.
fn forked(multi_child: MultiChild) -> Document {
    let bone = [0.1, 0.0, 0.0];
    let nodes = vec![
        node("Root", None, [0.0; 3]),
        node("Base", Some(0), [0.0, 1.0, 0.0]),
        node("A", Some(1), bone),
        node("Fork", Some(2), bone),
        node("Left", Some(3), [0.05, 0.0, 0.1]),
        node("LeftTip", Some(4), bone),
        node("Right", Some(3), [0.05, 0.0, -0.1]),
        node("RightTip", Some(6), bone),
    ];
    let c = Chain {
        multi_child,
        gravity: g(0.3),
        ..chain(1)
    };
    Document {
        hierarchy: Hierarchy { nodes },
        dynamics: Dynamics {
            chains: vec![c],
            ..Dynamics::default()
        },
        ..Document::default()
    }
}

/// The nodes in the world after five seconds, and whether the fork turned against its parent.
fn settled(a: &Document) -> (Vec<Pose>, bool) {
    let rig = Rig::new(a);
    let mut s = State::new(&rig);
    let rest: Vec<_> = a.hierarchy.nodes.iter().map(|n| n.rest).collect();
    let mut locals = rest.clone();
    for _ in 0..300 {
        locals.clone_from(&rest);
        s.step(&rig, Pose::IDENTITY, &mut locals, 1.0 / 60.0);
    }
    let same: f32 = locals[3]
        .rotation
        .iter()
        .zip(rest[3].rotation)
        .map(|(a, b)| a * b)
        .sum();
    // Half a degree; what is left without a turn is rounding.
    (world(a, &locals), same.abs() < 0.25f32.to_radians().cos())
}

/// How far the bone between two nodes points down, 0 to 1.
fn down(w: &[Pose], from: usize, to: usize) -> f32 {
    -normalize(sub(w[to].pos, w[from].pos))[1]
}

#[test]
fn a_forking_bone_does_not_turn_and_its_children_sag_from_it() {
    let (w, turned) = settled(&forked(MultiChild::Ignore));
    assert!(!turned);
    // The bones before it sag, and both after it further than it does.
    assert!(down(&w, 1, 2) > 0.1, "{}", down(&w, 1, 2));
    for (from, to) in [(4, 5), (6, 7)] {
        assert!(down(&w, from, to) > down(&w, 2, 3) + 0.05, "{from}");
        assert!((length(sub(w[to].pos, w[from].pos)) - 0.1).abs() < 1e-4);
    }
    assert!((w[5].pos[1] - w[7].pos[1]).abs() < 1e-4, "both alike");
}

#[test]
fn with_the_other_modes_it_turns_with_its_children() {
    for mode in [MultiChild::First, MultiChild::Average] {
        assert!(settled(&forked(mode)).1, "{mode:?}");
    }
}

#[test]
fn a_hand_holds_a_branch_and_not_the_bone_that_is_fixed_to_the_fork() {
    let a = forked(MultiChild::Ignore);
    let rig = Rig::new(&a);
    let mut s = State::new(&rig);
    let rest: Vec<_> = a.hierarchy.nodes.iter().map(|n| n.rest).collect();
    s.step(&rig, Pose::IDENTITY, &mut rest.clone(), 0.0);
    // Particles count from Base: 3 is Left, 4 its tip.
    let left = [0.25, 1.0, 0.1];
    let near = s.nearest(&rig, &world(&a, &rest), 0, left, left).expect("a bone");
    assert_eq!(near.particle, 4);
    assert!(!s.grab(&rig, 0, 3, left));
    assert!(s.grab(&rig, 0, 4, [0.25, 1.1, 0.1]));
    let mut locals = rest;
    s.step(&rig, Pose::IDENTITY, &mut locals, 1.0 / 60.0);
    let w = world(&a, &locals);
    // Straight up from where the fork holds it, as far as the bone is long.
    assert!(
        length(sub(w[5].pos, [w[4].pos[0], w[4].pos[1] + 0.1, w[4].pos[2]])) < 0.02,
        "{:?}",
        w[5].pos
    );
}
