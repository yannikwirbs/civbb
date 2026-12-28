//! Hands push other avatars' bones (ADR 0256): who is let, the palm of an avatar without hand colliders, bounds against
//! a hostile one, and islands in any order.

use std::sync::Arc;

use bevy_ecs::entity::Entity;
use civbb_client::frame::{self, Runtime};
use civbb_client::island::{Island, Model};
use civbb_client::package::Package;
use civbb_client::player::Player;
use civbb_client::safety::{Safety, Who};
use civbb_core::math::Pose;
use civbb_format::Document;
use civbb_format::dynamics::*;
use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::math::{Transform, Vec3};
use civbb_protocol::thing::Part;

fn node(parent: Option<u32>, t: Vec3, i: usize) -> Node {
    Node {
        name: format!("n{i}"),
        parent,
        rest: Transform {
            translation: t,
            ..Transform::IDENTITY
        },
        active: true,
    }
}

/// A sphere of radius `radius` at `at`, on the root.
fn sphere(at: Vec3, radius: f32) -> Collider {
    Collider {
        node: 0,
        shape: Shape::Sphere { radius },
        position: at,
        rotation: [0.0, 0.0, 0.0, 1.0],
        inside: false,
    }
}

/// Where a hand is beside [`hanging`]'s chain.
const BESIDE: Vec3 = [0.03, 0.75, 0.0];

/// Root, Base at (0, 1, 0) and three 0.1 m bones hanging below it, which only others' hands push.
pub(crate) fn hanging(global: Vec<Collider>) -> Document {
    let mut nodes = vec![node(None, [0.0; 3], 0), node(Some(0), [0.0, 1.0, 0.0], 1)];
    for i in 2..5 {
        nodes.push(node(Some(i - 1), [0.0, -0.1, 0.0], i as usize));
    }
    let g = Graded::constant;
    let chain = Chain {
        root: 1,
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
        radius: g(0.01),
        colliders: Vec::new(),
        touch: Touch {
            own: false,
            others: true,
        },
        max_stretch: g(0.0),
        max_squish: g(0.0),
        allow_grab: true,
        grab_filter: None,
        allow_posing: true,
        pose_filter: None,
        outputs: Default::default(),
    };
    Document {
        hierarchy: Hierarchy { nodes },
        dynamics: Dynamics {
            chains: vec![chain],
            colliders: Vec::new(),
            global,
            shared: Vec::new(),
        },
        ..Document::default()
    }
}

/// Nothing but a hand.
fn reacher(hand: Collider) -> Document {
    Document {
        hierarchy: Hierarchy {
            nodes: vec![node(None, [0.0; 3], 0)],
        },
        dynamics: Dynamics {
            global: vec![hand],
            ..Dynamics::default()
        },
        ..Document::default()
    }
}

fn island(a: &Document, id: u64, at: Vec3) -> Island {
    let origin = Pose {
        pos: at,
        ..Pose::IDENTITY
    };
    Island::new(Arc::new(Model::new(a)), id, false, origin)
}

/// The x of the chain's tip of island `id` after half a second.
fn tip(islands: &mut [Island], id: u64, permits: impl Fn(u64, u64) -> bool) -> f32 {
    for _ in 0..45 {
        frame::step(islands, &permits, 1.0 / 90.0);
    }
    let island = islands.iter().find(|i| i.id == id).expect("there");
    island.world()[4].pos[0]
}

fn all(_: u64, _: u64) -> bool {
    true
}

#[test]
fn anothers_hand_pushes_the_chain_if_its_owner_lets_it() {
    // The hanging one has a hand of its own beside its chain, which takes only others'.
    let own = hanging(vec![sphere(BESIDE, 0.05)]);
    let hand = reacher(sphere(BESIDE, 0.05));
    let mut alone = [island(&own, 1, [0.0; 3])];
    assert_eq!(tip(&mut alone, 1, all), 0.0);
    let mut two = [island(&hanging(Vec::new()), 1, [0.0; 3]), island(&hand, 2, [0.0; 3])];
    assert!(tip(&mut two, 1, all) < -0.02);
    let mut refused = [island(&hanging(Vec::new()), 1, [0.0; 3]), island(&hand, 2, [0.0; 3])];
    assert_eq!(
        tip(&mut refused, 1, |receiver, sender| (receiver, sender) != (1, 2)),
        0.0
    );
}

#[test]
fn a_humanoid_without_hand_colliders_pushes_with_its_palm() {
    let humanoid = civbb_corpus::generate(&civbb_corpus::lean());
    assert!(humanoid.dynamics.global.is_empty());
    let z = palm_across(&humanoid);
    assert!(z < -0.005, "{z}");
}

/// How far the palm of `humanoid`, moved across the hanging chain, pushes its tip along Z.
fn palm_across(humanoid: &Document) -> f32 {
    // Where its left palm is, then moved so that the palm lies along X across the chain, a little in front of it.
    let mut probe = [island(humanoid, 2, [0.0; 3])];
    frame::step(&mut probe, all, 1.0 / 90.0);
    let palm = probe[0].part(Part::LeftHand);
    let along = civbb_core::math::rotate(palm.rot, [0.0, 0.0, 0.8 * palm.scale]);
    let middle = [0.0, 0.75, 0.02];
    let at: Vec3 = std::array::from_fn(|k| middle[k] - palm.pos[k] - along[k]);
    let mut two = [island(&hanging(Vec::new()), 1, [0.0; 3]), island(humanoid, 2, at)];
    tip(&mut two, 1, all);
    two[0].world()[4].pos[2]
}

#[test]
fn a_hostile_hand_is_no_bigger_than_the_bounds() {
    let huge = reacher(sphere([5.0, 0.75, 0.0], 100.0));
    let mut two = [island(&hanging(Vec::new()), 1, [0.0; 3]), island(&huge, 2, [0.0; 3])];
    assert_eq!(tip(&mut two, 1, all), 0.0);
}

#[test]
fn the_order_of_the_islands_changes_nothing() {
    let receiver = hanging(Vec::new());
    let near = reacher(sphere(BESIDE, 0.05));
    let other = reacher(sphere([-0.02, 0.72, 0.03], 0.05));
    let of = |order: [u64; 3]| {
        let mut islands = order.map(|id| match id {
            1 => island(&receiver, 1, [0.0; 3]),
            2 => island(&near, 2, [0.0; 3]),
            _ => island(&other, 3, [0.0; 3]),
        });
        tip(&mut islands, 1, all).to_bits()
    };
    assert_eq!(of([1, 2, 3]), of([3, 2, 1]));
}

#[test]
fn nobody_let_to_touch_me_moves_nothing_of_mine() {
    let package = Package::new(hanging(vec![sphere(BESIDE, 0.05)]), Vec::new());
    let x = |contacts: Who| {
        let mut runtime = Runtime::default();
        runtime.add_player();
        let own: Entity = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
        runtime.spawn_package(&package, (1 << 32) | 5, false, Pose::IDENTITY);
        runtime.world.resource_mut::<Player>().island = Some(own);
        let mut safety = Safety::default();
        safety.contacts = contacts;
        runtime.world.insert_resource(safety);
        for _ in 0..45 {
            runtime.step(1.0 / 90.0);
        }
        runtime.islands()[0].world()[4].pos[0]
    };
    assert!(x(Who::Everyone) < -0.02);
    assert_eq!(x(Who::Nobody), 0.0);
}

/// `a` with `collider` as its author's global one for others' chains, or not.
fn sharing(mut a: Document, collider: Collider, others: bool) -> Document {
    a.dynamics.colliders = vec![collider];
    a.dynamics.shared = vec![Shared {
        collider: 0,
        touch: Touch { own: true, others },
    }];
    a
}

#[test]
fn an_authors_global_collider_pushes_another_avatars_chain() {
    let nothing = || reacher(sphere(BESIDE, 0.05)).dynamics.global.remove(0);
    let pushed = |others: bool, permits: fn(u64, u64) -> bool| {
        let mut pusher = sharing(reacher(nothing()), nothing(), others);
        pusher.dynamics.global.clear();
        let mut two = [island(&hanging(Vec::new()), 1, [0.0; 3]), island(&pusher, 2, [0.0; 3])];
        tip(&mut two, 1, permits)
    };
    assert!(pushed(true, all) < -0.02);
    assert_eq!(pushed(false, all), 0.0);
    assert_eq!(pushed(true, |receiver, sender| (receiver, sender) != (1, 2)), 0.0);

    // Beside the palms of a humanoid without hand colliders, not instead of them.
    let away = sphere([9.0, 0.0, 0.0], 0.05);
    let humanoid = sharing(civbb_corpus::generate(&civbb_corpus::lean()), away, true);
    assert!(palm_across(&humanoid) < -0.005);
}
