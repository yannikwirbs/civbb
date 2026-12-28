//! Chain solver behaviour in closed form or by property (ADR 0049; the SDK replay is `vrc_physbone.rs`): rest,
//! gravity by version, falloff, spring, stiffness, limits, colliders, immobile, frame rates, multi-child roots, grab,
//! pose, the reported parameters, and mirrored, uneven and zero node scales (ADR 0192).

use civbb_core::math::{
    IDENTITY, Pose, conj, euler_to_quat, length, mul, normalize, rotate, sub, transform_point, world_matrices,
};
use civbb_dynamics::rig::{MAX_TOTAL, eval};
use civbb_dynamics::{Rig, State};
use civbb_format::Document;
use civbb_format::dynamics::*;
use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::math::{Transform, Vec3};

pub(crate) fn node(name: &str, parent: Option<u32>, t: Vec3) -> Node {
    Node {
        name: name.into(),
        parent,
        rest: Transform {
            translation: t,
            ..Transform::IDENTITY
        },
        active: true,
    }
}

pub(crate) fn g(v: f32) -> Graded {
    Graded::constant(v)
}

/// Pull 0.5, everything else off.
pub(crate) fn chain(root: u32) -> Chain {
    Chain {
        root,
        ignore: Vec::new(),
        endpoint: [0.0; 3],
        multi_child: MultiChild::First,
        version: Version::V1_1,
        integration: Integration::Simplified,
        pull: g(0.5),
        spring: g(0.0),
        stiffness: g(0.0),
        gravity: g(0.0),
        gravity_falloff: g(0.0),
        immobile: g(0.0),
        immobile_type: ImmobileType::AllMotion,
        limit: Limit::None,
        radius: g(0.0),
        colliders: Vec::new(),
        max_stretch: g(0.0),
        max_squish: g(0.0),
        allow_grab: true,
        grab_filter: None,
        allow_posing: true,
        pose_filter: None,
        touch: Default::default(),
        outputs: Default::default(),
    }
}

/// Root, Base at (0, 1, 0), then `bones` 0.1 m bones along +X, chain rooted at Base.
pub(crate) fn avatar(bones: usize, c: Chain) -> Document {
    let mut nodes = vec![node("Root", None, [0.0; 3]), node("Base", Some(0), [0.0, 1.0, 0.0])];
    for i in 0..bones {
        nodes.push(node(&format!("B{i}"), Some(nodes.len() as u32 - 1), [0.1, 0.0, 0.0]));
    }
    Document {
        hierarchy: Hierarchy { nodes },
        dynamics: Dynamics {
            chains: vec![Chain { root: 1, ..c }],
            colliders: Vec::new(),
            global: Vec::new(),
            shared: Vec::new(),
        },
        ..Document::default()
    }
}

/// Runs `seconds` at `hz` with the avatar at `origin(t)`; returns the last frame's local pose.
fn run(a: &Document, s: &mut State, rig: &Rig, seconds: f32, hz: f32, origin: impl Fn(f32) -> Vec3) -> Vec<Transform> {
    let frames = (seconds * hz).round() as u32;
    let mut locals = Vec::new();
    for f in 0..=frames {
        locals = a.hierarchy.nodes.iter().map(|n| n.rest).collect();
        let o = Pose {
            pos: origin(f as f32 / hz),
            ..Pose::IDENTITY
        };
        s.step(rig, o, &mut locals, if f == 0 { 0.0 } else { 1.0 / hz });
    }
    locals
}

pub(crate) fn world(a: &Document, locals: &[Transform]) -> Vec<Pose> {
    let mut w: Vec<Pose> = Vec::new();
    for (i, n) in a.hierarchy.nodes.iter().enumerate() {
        let p = n.parent.map_or(Pose::IDENTITY, |p| w[p as usize]);
        w.push(p.then(&locals[i]));
    }
    w
}

/// Degrees below horizontal of the bone from node `from` to node `to`.
fn droop(a: &Document, locals: &[Transform], from: usize, to: usize) -> f32 {
    let w = world(a, locals);
    let d = normalize(sub(w[to].pos, w[from].pos));
    (-d[1]).asin().to_degrees()
}

fn settle(c: Chain, bones: usize, hz: f32) -> f32 {
    let a = avatar(bones, c);
    let rig = Rig::new(&a);
    let mut s = State::new(&rig);
    let l = run(&a, &mut s, &rig, 5.0, hz, |_| [0.0; 3]);
    droop(&a, &l, 1, 2)
}

#[test]
fn without_forces_the_chain_holds_its_rest_pose() {
    let a = avatar(
        3,
        Chain {
            spring: g(0.8),
            endpoint: [0.1, 0.0, 0.0],
            ..chain(1)
        },
    );
    let rig = Rig::new(&a);
    assert_eq!(rig.len(), 5, "base, three bones, one tip");
    let mut s = State::new(&rig);
    let l = run(&a, &mut s, &rig, 2.0, 60.0, |_| [0.0; 3]);
    for (got, rest) in l.iter().zip(&a.hierarchy.nodes) {
        assert!(
            sub(got.translation, rest.rest.translation)
                .iter()
                .all(|x| x.abs() < 1e-6)
        );
        assert!((got.rotation[3] - 1.0).abs() < 1e-6, "{:?}", got.rotation);
    }
}

#[test]
fn gravity_bends_the_rest_direction_in_version_1_1_and_balances_pull_in_1_0() {
    // Version 1.1: the rest direction turns to normalize(lerp(rest, down, gravity)), tan = gravity / (1 - gravity),
    // whatever the pull or frame rate. Version 1.0: gravity is a force of `gravity` bone lengths per step against
    // the pull's share of the gap, tan = gravity / pull.
    for (gravity, pull) in [(0.25f32, 0.5f32), (0.5, 0.2), (-0.25, 0.5)] {
        for hz in [60.0, 144.0] {
            let sag = |version| {
                settle(
                    Chain {
                        gravity: g(gravity),
                        pull: g(pull),
                        version,
                        ..chain(1)
                    },
                    1,
                    hz,
                )
            };
            let v11 = (gravity / (1.0 - gravity.abs())).atan().to_degrees();
            let v10 = (gravity / pull).atan().to_degrees();
            assert!(
                (sag(Version::V1_1) - v11).abs() < 0.1,
                "{gravity} {pull} {hz}: {}",
                sag(Version::V1_1)
            );
            assert!(
                (sag(Version::V1_0) - v10).abs() < 0.1,
                "{gravity} {pull} {hz}: {}",
                sag(Version::V1_0)
            );
        }
    }
    // Without pull nothing moves, whatever the gravity.
    let frozen = settle(
        Chain {
            gravity: g(1.0),
            pull: g(0.0),
            ..chain(1)
        },
        1,
        60.0,
    );
    assert!(frozen.abs() < 1e-4, "{frozen}");
}

#[test]
fn gravity_falloff_removes_gravity_at_the_rest_direction() {
    let sag = |falloff| {
        settle(
            Chain {
                gravity: g(0.5),
                gravity_falloff: g(falloff),
                ..chain(1)
            },
            1,
            60.0,
        )
    };
    let (none, half, full) = (sag(0.0), sag(0.5), sag(1.0));
    assert!(full.abs() < 1e-3, "{full}");
    assert!(none > half && half > 0.0, "{none} {half}");
}

#[test]
fn spring_keeps_momentum_and_overshoots_while_zero_spring_does_not() {
    let peak = |spring| {
        let a = avatar(
            1,
            Chain {
                gravity: g(0.5),
                spring: g(spring),
                ..chain(1)
            },
        );
        let rig = Rig::new(&a);
        let mut s = State::new(&rig);
        let mut peak = 0.0f32;
        for f in 0..300 {
            let mut l: Vec<Transform> = a.hierarchy.nodes.iter().map(|n| n.rest).collect();
            s.step(&rig, Pose::IDENTITY, &mut l, if f == 0 { 0.0 } else { 1.0 / 60.0 });
            peak = peak.max(droop(&a, &l, 1, 2));
        }
        peak
    };
    let equilibrium = 45.0;
    assert!(peak(0.0) < equilibrium + 0.01, "{}", peak(0.0));
    assert!(peak(0.9) > equilibrium + 2.0, "{}", peak(0.9));
}

#[test]
fn full_stiffness_holds_the_animated_pose_with_advanced_integration_only() {
    let stiff = |integration| {
        settle(
            Chain {
                gravity: g(1.0),
                stiffness: g(1.0),
                integration,
                ..chain(1)
            },
            1,
            60.0,
        )
    };
    assert!(stiff(Integration::Advanced).abs() < 1e-3);
    assert!(stiff(Integration::Simplified) > 80.0, "simplified ignores stiffness");
}

#[test]
fn immobile_cancels_the_avatars_own_motion() {
    // The avatar slides along +Z at 3 m/s; without immobile the bone trails behind (its tip lags in -Z).
    let lag = |immobile| {
        let a = avatar(
            1,
            Chain {
                immobile: g(immobile),
                pull: g(0.2),
                ..chain(1)
            },
        );
        let rig = Rig::new(&a);
        let mut s = State::new(&rig);
        let l = run(&a, &mut s, &rig, 0.5, 60.0, |t| [0.0, 0.0, 3.0 * t]);
        let w = world(&a, &l);
        sub(w[2].pos, w[1].pos)[2]
    };
    assert!(lag(1.0).abs() < 1e-5);
    assert!(lag(0.0) < -0.005, "{}", lag(0.0));
    assert!(lag(0.5) < 0.0 && lag(0.5) > lag(0.0));
}

#[test]
fn frame_rate_does_not_change_the_motion_much() {
    let tip = |hz| {
        let a = avatar(
            3,
            Chain {
                gravity: g(0.3),
                pull: g(0.3),
                spring: g(0.6),
                ..chain(1)
            },
        );
        let rig = Rig::new(&a);
        let mut s = State::new(&rig);
        let l = run(&a, &mut s, &rig, 0.25, hz, |_| [0.0; 3]);
        world(&a, &l)[4].pos
    };
    let (slow, fast) = (tip(60.0), tip(144.0));
    // Mid-swing after a quarter second, within 5 % of the 0.3 m chain.
    assert!(length(sub(slow, fast)) < 0.015, "{slow:?} {fast:?}");
}

#[test]
fn multi_child_roots_ignore_first_or_average() {
    let rooted = |mode| {
        let mut a = avatar(
            1,
            Chain {
                gravity: g(0.5),
                multi_child: mode,
                ..chain(1)
            },
        );
        a.hierarchy.nodes.push(node("Other", Some(1), [0.0, 0.0, 0.1]));
        let rig = Rig::new(&a);
        let mut s = State::new(&rig);
        let l = run(&a, &mut s, &rig, 3.0, 60.0, |_| [0.0; 3]);
        (l[1].rotation, droop(&a, &l, 1, 2), droop(&a, &l, 1, 3))
    };
    let (rot, ..) = rooted(MultiChild::Ignore);
    assert_eq!(rot, [0.0, 0.0, 0.0, 1.0], "the root stays");
    let (_, first, other) = rooted(MultiChild::First);
    assert!((first - 45.0).abs() < 0.3, "the root aims at its first child: {first}");
    // The other child (along +Z) lies on the axis the root turns about for the first, so it stays level.
    assert!(other.abs() < 0.01, "{other}");
    let (_, a, b) = rooted(MultiChild::Average);
    // Averaging the two children's swings droops both, each less than alone.
    assert!(a > 1.0 && a < first && b > 1.0 && b < first, "{a} {b}");
}

#[test]
fn grab_moves_the_chain_and_pose_keeps_the_shape() {
    let c = Chain {
        endpoint: [0.1, 0.0, 0.0],
        max_stretch: g(0.5),
        ..chain(1)
    };
    let a = avatar(2, c.clone());
    let rig = Rig::new(&a);
    let mut s = State::new(&rig);
    run(&a, &mut s, &rig, 0.1, 60.0, |_| [0.0; 3]);
    assert!(!s.grab(&rig, 0, 0, [0.0; 3]), "the root is pinned");
    // Hold the tip (particle 3) straight above the base: the chain stands up.
    assert!(s.grab(&rig, 0, 3, [0.0, 1.3, 0.0]));
    let l = run(&a, &mut s, &rig, 0.2, 60.0, |_| [0.0; 3]);
    assert!((droop(&a, &l, 1, 2) + 90.0).abs() < 0.5);
    let p = s.params(&rig, 0);
    assert!(p.is_grabbed && !p.is_posed);
    assert!(
        (p.angle - 0.5).abs() < 0.01,
        "the tip bone points 90 degrees from rest: {}",
        p.angle
    );

    // Out of reach: the grabbed bone stretches to its max, 1.5 times its length.
    s.grab(&rig, 0, 3, [0.0, 2.0, 0.0]);
    let l = run(&a, &mut s, &rig, 0.2, 60.0, |_| [0.0; 3]);
    assert!((s.params(&rig, 0).stretch - 1.0).abs() < 1e-3);
    let w = world(&a, &l);
    assert!(
        (w[3].pos[1] - 1.2).abs() < 1e-4,
        "the two bones stand straight: {:?}",
        w[3].pos
    );

    // Posed, it keeps the shape; unposed, it falls back to rest.
    s.grab(&rig, 0, 3, [0.0, 1.3, 0.0]);
    run(&a, &mut s, &rig, 0.2, 60.0, |_| [0.0; 3]);
    s.release(&rig, 0, true);
    let l = run(&a, &mut s, &rig, 2.0, 60.0, |_| [0.0; 3]);
    assert!((droop(&a, &l, 1, 2) + 90.0).abs() < 0.5);
    assert!(s.params(&rig, 0).is_posed);
    s.unpose(0);
    let l = run(&a, &mut s, &rig, 3.0, 60.0, |_| [0.0; 3]);
    assert!(droop(&a, &l, 1, 2).abs() < 0.1);

    // Without posing a release lets go; without grabbing nothing holds.
    let mut a = avatar(
        2,
        Chain {
            allow_posing: false,
            ..c.clone()
        },
    );
    let rig = Rig::new(&a);
    let mut s = State::new(&rig);
    run(&a, &mut s, &rig, 0.1, 60.0, |_| [0.0; 3]);
    s.grab(&rig, 0, 3, [0.0, 1.3, 0.0]);
    run(&a, &mut s, &rig, 0.2, 60.0, |_| [0.0; 3]);
    s.release(&rig, 0, true);
    let l = run(&a, &mut s, &rig, 3.0, 60.0, |_| [0.0; 3]);
    assert!(droop(&a, &l, 1, 2).abs() < 0.1 && !s.params(&rig, 0).is_posed);
    a.dynamics.chains[0].allow_grab = false;
    let rig = Rig::new(&a);
    let mut s = State::new(&rig);
    assert!(!s.grab(&rig, 0, 3, [0.0; 3]));
}

#[test]
fn graded_values_follow_their_curve_over_depth() {
    let v = Graded {
        value: 2.0,
        curve: vec![[0.0, 1.0], [0.5, 0.5], [1.0, 0.0]],
    };
    for (d, want) in [(0.0, 2.0), (0.25, 1.5), (0.5, 1.0), (0.75, 0.5), (1.0, 0.0), (2.0, 0.0)] {
        assert!((eval(&v, d) - want).abs() < 1e-6, "{d}");
    }
    assert_eq!(eval(&g(0.3), 0.7), 0.3);
    // An overflow between two finite points, times 0: a limit of this panicked.
    let overflow = Graded {
        value: 0.0,
        curve: vec![[0.0, -3e38], [1.0, 3e38]],
    };
    assert_eq!(eval(&overflow, 0.5), 0.0);
    // Out-of-range values from untrusted content are clamped when compiled.
    let rig = Rig::new(&avatar(
        1,
        Chain {
            pull: g(7.0),
            gravity: g(-3.0),
            ..chain(1)
        },
    ));
    assert_eq!((rig.pull[1], rig.gravity[1]), (1.0, -1.0));
}

#[test]
fn the_bloated_corpus_avatar_stays_finite() {
    let a = civbb_corpus::generate(&civbb_corpus::bloated());
    let rig = Rig::new(&a);
    assert_eq!(rig.chains.len(), a.dynamics.chains.len());
    assert!(rig.len() > 4 * rig.chains.len(), "{} particles", rig.len());
    let mut s = State::new(&rig);
    // Walking, then a hitch, then turning on the spot.
    let mut l = Vec::new();
    for f in 0..240 {
        l = a.hierarchy.nodes.iter().map(|n| n.rest).collect();
        let t = f as f32 / 90.0;
        let o = Pose {
            pos: [0.0, 0.0, 1.4 * t],
            rot: [0.0, (t * 0.5).sin(), 0.0, (t * 0.5).cos()],
            scale: 1.0,
        };
        s.step(&rig, o, &mut l, if f == 120 { 0.5 } else { 1.0 / 90.0 });
    }
    assert!(
        l.iter()
            .all(|t| t.rotation.iter().chain(&t.translation).all(|x| x.is_finite()))
    );
    for c in 0..rig.chains.len() {
        let p = s.params(&rig, c);
        assert!([p.angle, p.stretch, p.squish].iter().all(|x| (0.0..=1.0).contains(x)));
    }
}

/// One horizontal bone pulled straight down (gravity 1 bends its rest direction there), with a limit or colliders.
fn hang(c: Chain, colliders: Vec<Collider>) -> (f32, f32) {
    let mut a = avatar(1, Chain { gravity: g(1.0), ..c });
    a.dynamics.colliders = colliders;
    let rig = Rig::new(&a);
    let mut s = State::new(&rig);
    let l = run(&a, &mut s, &rig, 3.0, 60.0, |_| [0.0; 3]);
    (droop(&a, &l, 1, 2), s.params(&rig, 0).squish)
}

fn limited(limit: Limit) -> f32 {
    hang(
        Chain {
            gravity: g(1.0),
            limit,
            ..chain(1)
        },
        Vec::new(),
    )
    .0
}

#[test]
fn limits_bound_the_bone_around_its_rest_direction() {
    // The limit frame is the parent's rotation swung so Y runs along the bone (+X here): frame X is world -Y, frame
    // Z is world Z. Turned 90 degrees about the bone, frame X becomes world -Z.
    let turned = [0.0, 90.0, 0.0];
    assert!((limited(Limit::None) - 90.0).abs() < 0.5);
    let angle = Limit::Angle {
        max_angle: g(30.0),
        rotation: [0.0; 3],
    };
    assert!((limited(angle) - 30.0).abs() < 0.1);
    // A hinge turns about frame X: about the vertical, gravity cannot move the bone; about -Z, it droops to the max.
    let hinge = |rotation| Limit::Hinge {
        max_angle: g(30.0),
        rotation,
    };
    assert!(limited(hinge([0.0; 3])).abs() < 0.1);
    assert!((limited(hinge(turned)) - 30.0).abs() < 0.1);
    // Polar: pitch (about frame X) limits travel along frame Z, yaw travel along frame X.
    let polar = |rotation| Limit::Polar {
        max_pitch: g(20.0),
        max_yaw: g(60.0),
        rotation,
    };
    assert!((limited(polar([0.0; 3])) - 60.0).abs() < 0.1);
    assert!((limited(polar(turned)) - 20.0).abs() < 0.1);
    // Rotation tilts the cone: its axis 40 degrees down, 10 wide, so a bone pulled level rests at 30.
    let tilted = Chain {
        gravity: g(0.0),
        pull: g(1.0),
        limit: Limit::Angle {
            max_angle: g(10.0),
            rotation: [0.0, 0.0, -40.0],
        },
        ..chain(1)
    };
    let a = avatar(1, tilted);
    let rig = Rig::new(&a);
    let mut s = State::new(&rig);
    let l = run(&a, &mut s, &rig, 1.0, 60.0, |_| [0.0; 3]);
    assert!((droop(&a, &l, 1, 2) - 30.0).abs() < 0.1);
}

fn collider(shape: Shape, position: Vec3, rotation: [f32; 4], inside: bool) -> Collider {
    Collider {
        node: 0,
        shape,
        position,
        rotation,
        inside,
    }
}

#[test]
fn colliders_push_bones_out_or_keep_them_in() {
    // Each step pushes the bone out by its depth at its closest point, then the bone keeps its length (ADR 0049).
    let with = |radius: f32, col: Collider| {
        hang(
            Chain {
                pull: g(0.2),
                radius: g(radius),
                colliders: vec![0],
                ..chain(1)
            },
            vec![col],
        )
    };
    const I: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    // A floor at y = 0.95 under the bone (base at y = 1, length 0.1) with a 0.02 bone radius: the bone touches at
    // asin(0.3) = 17.46 degrees, but each step's pull sinks it before the push and the length step after it, so it
    // rests lower, as the SDK's does (`collider_plane` in vrc_physbone.rs).
    let floor = collider(Shape::Plane, [0.0, 0.95, 0.0], I, false);
    let rest = with(0.02, floor).0;
    assert!(rest > 17.46 && rest < 35.0, "{rest}");
    // A ball of radius 0.03 at (0.05, 0.94), 50 degrees down and 0.078 from the base: the bone's middle touches it at
    // 50 - asin(0.03 / 0.078) = 27.4 degrees and rests a little past that. (A ball the tip runs into head-on is
    // passed: pushes along the bone are undone by the length step, as in the SDK.)
    let ball = collider(Shape::Sphere { radius: 0.03 }, [0.05, 0.94, 0.0], I, false);
    let rest = with(0.0, ball).0;
    assert!(rest > 27.4 && rest < 35.0, "{rest}");
    // The same circle across a capsule lying along Z through that point.
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let rod = collider(
        Shape::Capsule {
            radius: 0.03,
            height: 0.5,
        },
        [0.05, 0.94, 0.0],
        [h, 0.0, 0.0, h],
        false,
    );
    let on_rod = with(0.0, rod).0;
    assert!((on_rod - rest).abs() < 1e-3, "{on_rod} {rest}");
    // Inside a ball of radius 0.12 around (0.1, 1.0), the tip reaches the ball's edge where 0.01 (2 - 2 cos t) =
    // 0.0144, t = 73.7 degrees, and rests a little past it (pull, then push, then length).
    let cage = collider(Shape::Sphere { radius: 0.12 }, [0.1, 1.0, 0.0], I, true);
    let held = with(0.0, cage).0;
    assert!(held > 0.28f32.acos().to_degrees() && held < 80.0, "{held}");
}

/// Chains may name the same nodes over and over; together they get a bounded number of particles, each at least its root.
#[test]
fn overlapping_chains_share_a_bounded_number_of_particles() {
    let mut a = avatar(255, chain(1));
    a.dynamics.chains = vec![a.dynamics.chains[0].clone(); 100];
    let rig = Rig::new(&a);
    assert_eq!(rig.chains[0].count, 256);
    assert_eq!(rig.chains[99].count, 1);
    assert_eq!(rig.len(), MAX_TOTAL + 100 - MAX_TOTAL / 256);
    run(&a, &mut State::new(&rig), &rig, 0.05, 60.0, |_| [0.0; 3]);
}

/// With nothing acting on it a chain stays at rest, so no node may turn.
#[test]
fn a_chain_under_a_mirrored_node_rests() {
    for mirror in [[1.0, 1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0; 3]] {
        let mut a = avatar(3, chain(1));
        a.hierarchy.nodes[0].rest.scale = mirror;
        let rig = Rig::new(&a);
        let l = run(&a, &mut State::new(&rig), &rig, 0.2, 60.0, |_| [0.0; 3]);
        for (k, l) in l.iter().enumerate() {
            assert!(
                l.rotation[3].abs() > 0.999_999,
                "{mirror:?}: node {k}: {:?}",
                l.rotation
            );
        }
    }
}

/// Where every node is drawn in the world, then the point `endpoint` of the last.
fn drawn(a: &Document, locals: &[Transform], origin: Pose, endpoint: Vec3) -> Vec<Vec3> {
    let parents: Vec<_> = a.hierarchy.nodes.iter().map(|n| n.parent).collect();
    let w = world_matrices(&parents, origin, locals);
    let mut out: Vec<Vec3> = w.iter().map(|m| [m[12], m[13], m[14]]).collect();
    out.push(transform_point(&w[w.len() - 1], endpoint));
    out
}

/// A part mirrored by a node's scale swings, collides, bends, is held and posed as the mirror image of the part.
#[test]
fn a_mirrored_chain_moves_as_the_mirror_image() {
    const TIP: Vec3 = [0.02, 0.08, 0.03];
    let limit = Limit::Polar {
        max_pitch: g(50.0),
        max_yaw: g(35.0),
        rotation: [20.0, 10.0, -15.0],
    };
    // The mirrored part's motion over 2 s at 90 Hz, seen in the mirror when `mirrored`.
    let motion = |c: &Chain, root: u32, side: ([f32; 4], Vec3), mirrored: bool| -> Vec<Vec3> {
        let flip = |v: Vec3| if mirrored { [-v[0], v[1], v[2]] } else { v };
        let mut a = avatar(4, chain(1));
        for (n, (at, turn)) in a.hierarchy.nodes.iter_mut().zip([
            ([0.0, 1.0, 0.0], [0.0; 3]),
            ([0.0; 3], [0.0; 3]),
            ([0.2, 0.1, 0.05], [10.0, 30.0, 20.0]),
            ([0.1, 0.02, 0.0], [0.0, 15.0, -25.0]),
            ([0.08, -0.03, 0.04], [5.0, 0.0, 30.0]),
            ([0.0, 0.1, 0.0], [0.0, 40.0, 0.0]),
        ]) {
            n.rest.translation = at;
            n.rest.rotation = euler_to_quat(turn);
        }
        (a.hierarchy.nodes[1].rest.rotation, a.hierarchy.nodes[1].rest.scale) = side;
        a.dynamics.chains[0] = Chain { root, ..c.clone() };
        let on_side = |shape, position, turn| Collider {
            node: 1,
            ..collider(shape, position, euler_to_quat(turn), false)
        };
        a.dynamics.colliders = vec![
            on_side(Shape::Plane, [0.0, -0.12, 0.0], [10.0, 0.0, 15.0]),
            on_side(
                Shape::Capsule {
                    radius: 0.04,
                    height: 0.3,
                },
                [0.33, 0.02, 0.1],
                [70.0, 20.0, 0.0],
            ),
        ];
        let rig = Rig::new(&a);
        let mut s = State::new(&rig);
        let mut seen = Vec::new();
        for f in 0..180 {
            let t = f as f32 / 90.0;
            let [x, y, z, w] = euler_to_quat([10.0 * (3.0 * t).sin(), 60.0 * t, 0.0]);
            let origin = Pose {
                pos: flip([0.3 * (5.0 * t).sin(), 0.1 * t, 0.5 * t]),
                rot: if mirrored { [x, -y, -z, w] } else { [x, y, z, w] },
                scale: 1.0,
            };
            if f == 90 {
                assert!(s.grab(&rig, 0, 3, flip([0.4, 1.3, 0.6])));
            } else if f == 120 {
                s.release(&rig, 0, true);
            }
            let mut locals: Vec<Transform> = a.hierarchy.nodes.iter().map(|n| n.rest).collect();
            s.step(&rig, origin, &mut locals, if f == 0 { 0.0 } else { 1.0 / 90.0 });
            seen.extend(drawn(&a, &locals, origin, TIP).into_iter().map(flip));
        }
        seen
    };
    let base = Chain {
        endpoint: TIP,
        pull: g(0.2),
        spring: g(0.6),
        gravity: g(0.4),
        gravity_falloff: g(0.5),
        immobile: g(0.3),
        radius: g(0.01),
        colliders: vec![0, 1],
        max_stretch: g(0.3),
        ..chain(1)
    };
    let chains = [
        base.clone(),
        Chain {
            integration: Integration::Advanced,
            stiffness: g(0.2),
            limit,
            ..base.clone()
        },
        Chain {
            version: Version::V1_0,
            immobile_type: ImmobileType::World,
            ..base
        },
    ];
    // Three ways to write the same mirror image.
    let mirrors = [
        (IDENTITY, [-1.0, 1.0, 1.0]),
        (euler_to_quat([0.0, 0.0, 180.0]), [1.0, -1.0, 1.0]),
        (euler_to_quat([180.0, 0.0, 0.0]), [-1.0; 3]),
    ];
    for (i, c) in chains.iter().enumerate() {
        // Below the mirrored node, and starting at it.
        for root in [2, 1] {
            let want = motion(c, root, (IDENTITY, [1.0; 3]), false);
            for mirror in mirrors {
                let got = motion(c, root, mirror, true);
                let off = got.iter().zip(&want).map(|(a, b)| length(sub(*a, *b)));
                let off = off.fold(0.0, f32::max);
                assert!(off < 1e-4, "chain {i}, root {root}, {mirror:?}: {off} m");
            }
        }
    }
}

/// Below a node scaled by axis the bones are drawn where the solver turned them: hanging straight down.
#[test]
fn a_chain_under_a_stretched_node_hangs_straight_down() {
    let mut a = avatar(
        3,
        Chain {
            gravity: g(1.0),
            endpoint: [0.1, 0.0, 0.0],
            ..chain(1)
        },
    );
    a.hierarchy.nodes[0].rest.scale = [1.0, 3.0, 0.5];
    a.hierarchy.nodes[0].rest.rotation = euler_to_quat([30.0, 0.0, 50.0]);
    a.hierarchy.nodes[1].rest.rotation = euler_to_quat([20.0, 30.0, 40.0]);
    a.hierarchy.nodes[3].rest.scale = [1.5, 1.0, 0.8];
    let rig = Rig::new(&a);
    let l = run(&a, &mut State::new(&rig), &rig, 3.0, 60.0, |_| [0.0; 3]);
    let at = drawn(&a, &l, Pose::IDENTITY, [0.1, 0.0, 0.0]);
    for k in 2..at.len() {
        let d = normalize(sub(at[k], at[k - 1]));
        assert!(d[1] < -0.9999, "bone {k} points to {d:?}");
    }
}

/// Animations hide a part by scaling it to 0: when it comes back, each bone starts at rest again, whichever node was
/// scaled and wherever the avatar went meanwhile.
#[test]
fn a_chain_recovers_after_a_scale_of_zero() {
    for (hidden, pull) in [(0, 0.5), (0, 0.0), (1, 0.0), (3, 0.0)] {
        for zero in [[0.0; 3], [0.0, 1.0, 1.0], [1e-9; 3]] {
            let c = Chain {
                immobile: g(0.2),
                spring: g(0.5),
                pull: g(pull),
                ..chain(1)
            };
            let a = avatar(4, c);
            let rig = Rig::new(&a);
            let mut s = State::new(&rig);
            let mut locals = Vec::new();
            for f in 0..125 {
                locals = a.hierarchy.nodes.iter().map(|n| n.rest).collect();
                if (60..120).contains(&f) {
                    locals[hidden].scale = zero;
                }
                // Walks only while hidden.
                let origin = Pose {
                    pos: [(f as f32 - 60.0).clamp(0.0, 50.0) * 0.02, 0.0, 0.0],
                    rot: IDENTITY,
                    scale: 1.0,
                };
                s.step(&rig, origin, &mut locals, 1.0 / 60.0);
            }
            let first = if pull > 0.0 || hidden == 0 { 1 } else { hidden + 1 };
            for (l, n) in locals.iter().zip(&a.hierarchy.nodes).skip(first) {
                let moved = length(sub(l.translation, n.rest.translation));
                let turned = mul(l.rotation, conj(n.rest.rotation));
                assert!(
                    moved < 1e-4 && rotate(turned, [1.0, 0.0, 0.0])[0] > 0.999,
                    "{} with {hidden} at {zero:?}, pull {pull}: {l:?}",
                    n.name
                );
            }
        }
    }
}
