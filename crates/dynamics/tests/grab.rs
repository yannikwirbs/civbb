//! Which bone is near a point or a line, and how far a chain reaches (ADR 0266).

use civbb_core::math::Pose;
use civbb_dynamics::{Rig, State};
use civbb_format::dynamics::Chain;
use civbb_format::math::Vec3;

use crate::solver::{avatar, chain, world};

/// The particle a grab at `at` takes on a chain of three bones along +X from (0, 1, 0), and the gap to it.
fn near(c: Chain, at: Vec3) -> Option<(u32, f32)> {
    let a = avatar(3, c);
    let rig = Rig::new(&a);
    let mut s = State::new(&rig);
    let mut locals: Vec<_> = a.hierarchy.nodes.iter().map(|n| n.rest).collect();
    assert_eq!(s.nearest(&rig, &[], 0, at, at), None, "before the first step");
    assert_eq!(s.span(&rig, 0), None, "before the first step");
    s.step(&rig, Pose::IDENTITY, &mut locals, 0.0);
    let world = world(&a, &locals);
    assert_eq!(s.nearest(&rig, &world, 1, at, at), None, "no such chain");
    let (root, long) = s.span(&rig, 0).expect("stepped");
    assert!(root == [0.0, 1.0, 0.0] && (long - 0.3).abs() < 1e-4, "{root:?} {long}");
    s.nearest(&rig, &world, 0, at, at).map(|n| (n.particle, n.gap))
}

#[test]
fn the_nearer_end_of_the_nearest_bone_is_found_and_never_a_pinned_one() {
    let found = |at| near(chain(1), at).expect("a bone").0;
    assert_eq!(found([0.28, 1.02, 0.0]), 3);
    assert_eq!(found([0.12, 1.0, 0.0]), 1);
    assert_eq!(found([0.18, 1.0, 0.0]), 2);
    // Next to the root, which is pinned: the child end of its bone.
    assert_eq!(found([0.0, 1.05, 0.0]), 1);
    let (_, gap) = near(chain(1), [0.25, 1.05, 0.0]).expect("a bone");
    assert!((gap - 0.05).abs() < 1e-4, "{gap}");
    let refusing = Chain {
        allow_grab: false,
        ..chain(1)
    };
    assert_eq!(near(refusing, [0.2, 1.0, 0.0]), None);
}
