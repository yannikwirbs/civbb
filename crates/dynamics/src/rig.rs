//! Compiles an avatar's chains into one flat particle list, parents first, with per-particle parameters (ADR 0049).

use civbb_format::Document;
use civbb_format::dynamics::{
    Chain, Collider, Graded, ImmobileType, Integration, Limit, MultiChild, Shared, Touch, Version,
};
use civbb_format::hierarchy::NodeIndex;
use civbb_format::math::{Quat, Vec3};

use civbb_core::math::{euler_to_quat, mul};

/// A limit's rotation from its `[x, y, z]` degrees as the SDK turns it: about X, then Y, then Z (`q = qz qy qx`),
/// not in Unity's Euler order (recorded with all three angles set, #108).
fn limit_rotation(deg: Vec3) -> Quat {
    let about = |axis: usize| euler_to_quat(std::array::from_fn(|i| if i == axis { deg[i] } else { 0.0 }));
    mul(mul(about(2), about(1)), about(0))
}

/// Particles per chain at most, as PhysBones limit one component to 256 transforms; deeper nodes are not simulated.
pub const MAX_PARTICLES: usize = 256;

/// Particles of all chains at most, twice the nodes an avatar may have: chains may overlap, so each could reach them all
/// (ADR 0179). Of chains beyond it only the root is left, which never moves.
pub const MAX_TOTAL: usize = 16_384;

/// Marks a particle without a parent (a chain root).
pub const NO_PARENT: u32 = u32::MAX;

/// One chain's slice of the particle list and its chain-wide settings.
#[derive(Clone, Debug, PartialEq)]
pub struct ChainRig {
    /// The chain's root node; it rotates but never moves.
    pub root: NodeIndex,
    /// The node whose motion `immobile` cancels: the root's parent, `None` for the avatar root.
    pub frame: Option<NodeIndex>,
    /// First particle.
    pub first: u32,
    /// Particle count; the first particle is the root.
    pub count: u32,
    /// Advanced integration (momentum and stiffness).
    pub advanced: bool,
    /// PhysBone version 1.0: gravity is a force, not a bend of the rest direction.
    pub version_1_0: bool,
    /// `immobile` cancels only translation (`World`), not rotation too (`AllMotion`).
    pub immobile_world: bool,
    /// How the root aims at several children.
    pub multi_child: MultiChild,
    /// Who may grab it.
    pub grab: Touch,
    /// Who may pose it.
    pub pose: Touch,
    /// Indices into [`Rig::colliders`], the avatar's own hands among them where they push this chain.
    pub colliders: Vec<u32>,
    /// Other avatars' hands push it ([`crate::State::visit`]).
    pub others: bool,
    /// Limit shape.
    pub limit: LimitKind,
    /// Limit frame relative to the parent node's rotation.
    pub limit_rotation: Quat,
}

/// Rotation limit shapes; the angles are per particle ([`Rig::limit_a`], [`Rig::limit_b`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    /// Unlimited.
    None,
    /// Cone of `limit_a` around the rest direction.
    Angle,
    /// Within `limit_a` of the rest direction in the limit frame's YZ plane (turning about its X).
    Hinge,
    /// Elliptical cone: `limit_a` pitch (about X), `limit_b` yaw (about the axis across).
    Polar,
}

/// An avatar's chains as structure-of-arrays particles, chains contiguous, every parent before its children.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rig {
    /// Chains, in [`civbb_format::dynamics::Dynamics::chains`] order.
    pub chains: Vec<ChainRig>,
    /// Every node's parent node, to place the animated pose in the world.
    pub parents: Vec<Option<NodeIndex>>,
    /// The avatar's colliders, and after them its hands if a chain of its own takes them.
    pub colliders: Vec<Collider>,
    /// The avatar's hands and fingers, for others' chains.
    pub global: Vec<Collider>,
    /// The author's global colliders that push others' chains (ADR 0264).
    pub shared: Vec<Collider>,
    /// The node a particle drives; `None` for endpoint tips.
    pub node: Vec<Option<NodeIndex>>,
    /// Parent particle, or [`NO_PARENT`].
    pub parent: Vec<u32>,
    /// Held at the animated pose: the root, and with `MultiChild::Ignore` also the root's children.
    pub pinned: Vec<bool>,
    /// Fixed to its parent bone, which has several children and is not the root: with `MultiChild::Ignore` such a bone doesn't turn, and each
    /// child starts a chain of its own (ADR 0267).
    pub fixed: Vec<bool>,
    /// For endpoint tips, the offset in the parent node's space.
    pub endpoint: Vec<Vec3>,
    /// Pull, 0 to 1.
    pub pull: Vec<f32>,
    /// Spring (simplified) or momentum (advanced), 0 to 1.
    pub spring: Vec<f32>,
    /// Stiffness, 0 to 1 (0 with simplified integration).
    pub stiffness: Vec<f32>,
    /// Gravity, -1 to 1.
    pub gravity: Vec<f32>,
    /// Gravity falloff, 0 to 1.
    pub gravity_falloff: Vec<f32>,
    /// Immobile, 0 to 1.
    pub immobile: Vec<f32>,
    /// Max stretch as a fraction of rest length, 0 or more.
    pub max_stretch: Vec<f32>,
    /// Max squish as a fraction of rest length, 0 to 1.
    pub max_squish: Vec<f32>,
    /// Collision radius in the bone node's units (scaled by its world scale when colliding), 0 or more.
    pub radius: Vec<f32>,
    /// Limit angle (angle, hinge) or pitch (polar), radians, 0 to pi.
    pub limit_a: Vec<f32>,
    /// Limit yaw (polar), radians, 0 to pi.
    pub limit_b: Vec<f32>,
}

impl Rig {
    /// Compiles every chain of a validated avatar.
    pub fn new(avatar: &Document) -> Self {
        let nodes = &avatar.hierarchy.nodes;
        let mut children: Vec<Vec<NodeIndex>> = vec![Vec::new(); nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            if let Some(p) = n.parent {
                children[p as usize].push(i as NodeIndex);
            }
        }
        let mut rig = Self {
            parents: nodes.iter().map(|n| n.parent).collect(),
            colliders: avatar.dynamics.colliders.clone(),
            global: avatar.dynamics.global.clone(),
            shared: (avatar.dynamics.shared.iter())
                .filter(|s| s.touch.others)
                .filter_map(|s| avatar.dynamics.colliders.get(s.collider as usize).cloned())
                .collect(),
            ..Self::default()
        };
        if avatar.dynamics.chains.iter().any(|c| c.touch.own) {
            rig.colliders.extend_from_slice(&avatar.dynamics.global);
        }
        for chain in &avatar.dynamics.chains {
            rig.add(
                chain,
                &avatar.dynamics.shared,
                &children,
                nodes[chain.root as usize].parent,
            );
        }
        rig
    }

    /// Number of particles.
    pub fn len(&self) -> usize {
        self.node.len()
    }

    /// No particles.
    pub fn is_empty(&self) -> bool {
        self.node.is_empty()
    }

    fn add(&mut self, c: &Chain, shared: &[Shared], children: &[Vec<NodeIndex>], frame: Option<NodeIndex>) {
        // Preorder from the root, skipping ignored subtrees: (node, parent particle within the chain, depth).
        let mut order: Vec<(Option<NodeIndex>, u32, u32)> = Vec::new();
        let most = MAX_PARTICLES.min(MAX_TOTAL.saturating_sub(self.node.len())).max(1);
        let mut stack = vec![(c.root, NO_PARENT, 0)];
        while let Some((n, parent, depth)) = stack.pop() {
            if order.len() == most {
                break;
            }
            let me = order.len() as u32;
            order.push((Some(n), parent, depth));
            for &k in children[n as usize].iter().rev() {
                if !c.ignore.contains(&k) {
                    stack.push((k, me, depth + 1));
                }
            }
        }
        let has_child = |i: usize, order: &[(Option<NodeIndex>, u32, u32)]| order.iter().any(|o| o.1 == i as u32);
        if c.endpoint != [0.0; 3] {
            for i in 0..order.len() {
                if !has_child(i, &order) && order.len() < most {
                    order.push((None, i as u32, order[i].2 + 1));
                }
            }
        }
        let root_children = order.iter().filter(|o| o.1 == 0).count();
        let ignore_root = root_children > 1 && c.multi_child == MultiChild::Ignore;
        let deepest = order.iter().map(|o| o.2).max().unwrap_or(0).max(1) as f32;
        let first = self.node.len() as u32;
        let advanced = c.integration == Integration::Advanced;
        let (limit, a, b, rotation) = match &c.limit {
            Limit::None => (LimitKind::None, None, None, [0.0; 3]),
            Limit::Angle { max_angle, rotation } => (LimitKind::Angle, Some(max_angle), None, *rotation),
            Limit::Hinge { max_angle, rotation } => (LimitKind::Hinge, Some(max_angle), None, *rotation),
            Limit::Polar {
                max_pitch,
                max_yaw,
                rotation,
            } => (LimitKind::Polar, Some(max_pitch), Some(max_yaw), *rotation),
        };
        let ignore = c.multi_child == MultiChild::Ignore;
        let mut children = vec![0; order.len()];
        for o in order.iter().filter(|o| o.1 != NO_PARENT) {
            children[o.1 as usize] += 1;
        }
        for &(node, parent, depth) in &order {
            let d = depth as f32 / deepest;
            let unit = |g: &Graded| eval(g, d).clamp(0.0, 1.0);
            self.node.push(node);
            self.parent
                .push(if parent == NO_PARENT { NO_PARENT } else { first + parent });
            self.pinned.push(parent == NO_PARENT || (ignore_root && parent == 0));
            let branches = parent != NO_PARENT && parent != 0 && children[parent as usize] > 1;
            self.fixed.push(ignore && branches);
            self.endpoint.push(if node.is_none() { c.endpoint } else { [0.0; 3] });
            self.pull.push(unit(&c.pull));
            self.spring.push(unit(&c.spring));
            self.stiffness.push(if advanced { unit(&c.stiffness) } else { 0.0 });
            self.gravity.push(eval(&c.gravity, d).clamp(-1.0, 1.0));
            self.gravity_falloff.push(unit(&c.gravity_falloff));
            self.immobile.push(unit(&c.immobile));
            self.max_stretch.push(eval(&c.max_stretch, d).max(0.0));
            self.max_squish.push(unit(&c.max_squish));
            self.radius.push(eval(&c.radius, d).max(0.0));
            let angle = |g: Option<&Graded>| g.map_or(0.0, |g| eval(g, d).clamp(0.0, 180.0).to_radians());
            self.limit_a.push(angle(a));
            self.limit_b.push(angle(b));
        }
        let mut colliders = c.colliders.clone();
        if c.touch.own {
            // Not the hands that move with the chain, which would push it for ever (ADR 0256): those at or above its
            // root, and those on a bone it drives.
            let carries = |n| {
                let mut up = std::iter::successors(Some(c.root), |&n| self.parents[n as usize]);
                up.any(|u| u == n) || order.iter().any(|o| o.0 == Some(n))
            };
            let first_hand = (self.colliders.len() - self.global.len()) as u32;
            let free = (first_hand..).zip(&self.global).filter(|(_, g)| !carries(g.node));
            colliders.extend(free.map(|(i, _)| i));
            // The author's global colliders likewise, and once where the chain names one already (ADR 0264).
            for s in shared.iter().filter(|s| s.touch.own) {
                let node = self.colliders.get(s.collider as usize).map(|col| col.node);
                if node.is_some_and(|n| !carries(n)) && !colliders.contains(&s.collider) {
                    colliders.push(s.collider);
                }
            }
        }
        self.chains.push(ChainRig {
            root: c.root,
            frame,
            first,
            count: order.len() as u32,
            advanced,
            version_1_0: c.version == Version::V1_0,
            immobile_world: c.immobile_type == ImmobileType::World,
            // A root with one child aims at it whatever the mode.
            multi_child: if root_children > 1 {
                c.multi_child
            } else {
                MultiChild::First
            },
            grab: who(c.allow_grab, c.grab_filter),
            pose: who(c.allow_posing, c.pose_filter),
            colliders,
            others: c.touch.others,
            limit,
            limit_rotation: limit_rotation(rotation),
        });
    }
}

/// Whom a permission and its filter let.
fn who(allowed: bool, filter: Option<Touch>) -> Touch {
    if allowed {
        filter.unwrap_or(Touch::ALL)
    } else {
        Touch::default()
    }
}

/// A graded value at normalised depth `d`: its value times the curve, linear between points and held past the ends.
pub fn eval(g: &Graded, d: f32) -> f32 {
    let c = &g.curve;
    let factor = match c.iter().position(|p| p[0] >= d) {
        _ if c.is_empty() => 1.0,
        Some(0) => c[0][1],
        None => c[c.len() - 1][1],
        Some(i) => {
            let ([d0, f0], [d1, f1]) = (c[i - 1], c[i]);
            if d1 > d0 {
                f0 + (f1 - f0) * (d - d0) / (d1 - d0)
            } else {
                f1
            }
        }
    };
    // 0 times an overflow is no number, which would panic in the limits.
    Some(g.value * factor).filter(|v| v.is_finite()).unwrap_or(0.0)
}
