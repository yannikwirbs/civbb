//! Where the solver sees an avatar's nodes: a [`Pose`] each, and below mirrored or uneven scales the shape it lacks, so
//! that points and directions are where they are drawn (ADR 0192).

use civbb_format::hierarchy::NodeIndex;
use civbb_format::math::{Mat4, Transform, Vec3};

use civbb_core::math::{Pose, add, conj, cross, dot, evenly_scaled, length, rotate, scale};

/// A scale this small leaves no direction to find again.
const FLAT: f32 = 1e-6;

/// What a node does to its space before its pose's rotation, by column: mirrors, stretches and shears.
pub(crate) type Shape = [Vec3; 3];

/// A node placed in the world.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    /// Position, rotation (the product of the nodes' own) and scale by the X axis.
    pub pose: Pose,
    /// The shape, where the pose's scale does not say it all.
    pub shape: Option<Shape>,
}

impl Place {
    /// A vector of this node's space in the world.
    #[inline]
    pub fn vector(&self, v: Vec3) -> Vec3 {
        rotate(self.pose.rot, self.shaped(v))
    }

    /// A point of this node's space in the world.
    #[inline]
    pub fn point(&self, p: Vec3) -> Vec3 {
        add(self.pose.pos, self.vector(p))
    }

    /// The vector of this node's space that is `v` in the world; `None` where the node is scaled flat.
    #[inline]
    pub fn local(&self, v: Vec3) -> Option<Vec3> {
        let v = rotate(conj(self.pose.rot), v);
        let Some([x, y, z]) = self.shape else {
            return (self.pose.scale.abs() > FLAT).then(|| scale(v, 1.0 / self.pose.scale));
        };
        let normals = [cross(y, z), cross(z, x), cross(x, y)];
        let (volume, edges) = (dot(x, normals[0]), length(x) * length(y) * length(z));
        (volume.abs() > FLAT * edges && edges > FLAT * FLAT * FLAT).then(|| normals.map(|n| dot(n, v) / volume))
    }

    /// This node's child with the local transform `l`.
    pub fn then(&self, l: &Transform) -> Self {
        let pose = self.pose.then(l);
        if self.shape.is_none() && plain(l) {
            return Self { pose, shape: None };
        }
        let axis = |k: usize| {
            let mut v = [0.0; 3];
            v[k] = l.scale[k];
            rotate(conj(l.rotation), self.shaped(rotate(l.rotation, v)))
        };
        Self {
            pose: Pose {
                pos: self.point(l.translation),
                ..pose
            },
            shape: Some([axis(0), axis(1), axis(2)]),
        }
    }

    #[inline]
    fn shaped(&self, v: Vec3) -> Vec3 {
        match &self.shape {
            None => scale(v, self.pose.scale),
            Some([x, y, z]) => add(add(scale(*x, v[0]), scale(*y, v[1])), scale(*z, v[2])),
        }
    }
}

/// Whether a pose holds all of the node's scale.
fn plain(l: &Transform) -> bool {
    l.scale[0] >= 0.0 && evenly_scaled(std::slice::from_ref(l))
}

/// An avatar's nodes as they are drawn, for contacts (ADR 0200).
#[derive(Clone, Copy, Debug)]
pub struct Drawn<'a> {
    /// Each node's parent.
    pub parents: &'a [Option<NodeIndex>],
    /// Each node's local transform.
    pub locals: &'a [Transform],
    /// Each node's world matrix ([`civbb_core::math::world_matrices`]).
    pub matrices: &'a [Mat4],
}

impl<'a> Drawn<'a> {
    /// The matrix of node `n`, if it is at or below a mirrored or uneven scale; elsewhere its [`Pose`] says it all.
    pub(crate) fn shaped(&self, n: NodeIndex) -> Option<&'a Mat4> {
        let mut up = std::iter::successors(Some(n), |&n| self.parents[n as usize]);
        up.any(|n| !plain(&self.locals[n as usize]))
            .then(|| &self.matrices[n as usize])
    }
}

/// Every node placed in the world.
#[derive(Clone, Copy, Debug)]
pub(crate) struct World<'a> {
    pub poses: &'a [Pose],
    /// Empty when no node needs one.
    pub shapes: &'a [Option<Shape>],
}

impl World<'_> {
    #[inline]
    pub fn place(&self, n: NodeIndex) -> Place {
        Place {
            pose: self.poses[n as usize],
            shape: self.shapes.get(n as usize).copied().flatten(),
        }
    }
}

/// Fills `shapes`, and moves the `poses` ([`civbb_core::math::world_poses`]) that need one to where they are drawn.
pub(crate) fn shape_into(
    parents: &[Option<NodeIndex>],
    origin: Pose,
    locals: &[Transform],
    poses: &mut [Pose],
    shapes: &mut Vec<Option<Shape>>,
) {
    shapes.clear();
    if locals.iter().all(plain) {
        return;
    }
    for (i, l) in locals.iter().enumerate() {
        let parent = parents[i].map_or(
            Place {
                pose: origin,
                shape: None,
            },
            |p| World { poses, shapes }.place(p),
        );
        let place = parent.then(l);
        poses[i] = place.pose;
        shapes.push(place.shape);
    }
}
