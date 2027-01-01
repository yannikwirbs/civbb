//! The world's meshes that scripts move or hide: collision is where their nodes are drawn (ADR 0285).

use bevy_ecs::prelude::*;
use civbb_core::math::transform_point;
use civbb_format::Document;
use civbb_format::math::{Mat4, Vec3};
use civbb_format::mesh::Mesh;

use super::WorldMesh;
use crate::frame::Shows;
use crate::island::Island;
use crate::scripts::Scripts;

/// The smallest and the largest corner of an axis-aligned box.
pub(super) type Bounds = [Vec3; 2];

/// A box that holds nothing yet.
const EMPTY: Bounds = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];

/// The box around `points`.
pub(super) fn around(points: impl IntoIterator<Item = Vec3>) -> Bounds {
    points.into_iter().fold(EMPTY, |[lo, hi], p| {
        [
            std::array::from_fn(|k| lo[k].min(p[k])),
            std::array::from_fn(|k| hi[k].max(p[k])),
        ]
    })
}

/// What a mesh that moves is in the way of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Meets {
    /// Nothing: its node is switched off or its collider is (ADR 0296).
    #[default]
    Nothing,
    /// Rays alone: what a hand can take along blocks nobody (ADR 0306).
    Rays,
    /// Rays and who walks.
    All,
}

/// One rigid mesh whose node, or one above it, a script has changed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Moving {
    node: u32,
    /// Its triangles in the node's space.
    local: Vec<[Vec3; 3]>,
    /// The box around them there.
    held: Bounds,
    place: Mat4,
    /// The box around it in the world.
    bounds: Bounds,
    /// What it is in the way of; nothing while its place is not finite.
    pub(super) meets: Meets,
}

impl Moving {
    /// `mesh`, nowhere until it is [put](Moving::put).
    fn new(mesh: &Mesh) -> Self {
        let local: Vec<_> = (mesh.indices.as_chunks::<3>().0.iter())
            .map(|t| t.map(|i| mesh.positions[i as usize]))
            .collect();
        Self {
            node: mesh.node,
            held: around(local.iter().flatten().copied()),
            local,
            place: [0.0; 16],
            bounds: EMPTY,
            meets: Meets::Nothing,
        }
    }

    pub(super) fn node(&self) -> u32 {
        self.node
    }

    /// Its triangles in the world.
    pub(super) fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.local.iter().map(|t| t.map(|p| transform_point(&self.place, p)))
    }

    fn put(&mut self, place: Mat4, meets: Meets) {
        let [lo, hi] = self.held;
        let corners: [Vec3; 8] = std::array::from_fn(|c| {
            let corner = std::array::from_fn(|k| if c >> k & 1 == 0 { lo[k] } else { hi[k] });
            transform_point(&place, corner)
        });
        let finite = corners.iter().flatten().all(|v| v.is_finite());
        (self.place, self.bounds) = (place, around(corners));
        self.meets = if finite { meets } else { Meets::Nothing };
    }
}

impl WorldMesh {
    /// Follows the scripts: the meshes of `document` at or below the `changed` nodes move from now on, and each that
    /// moves is put where `at` says its node is, in the way of what `at` says.
    pub fn follow(&mut self, document: &Document, changed: &[u32], at: impl Fn(u32) -> (Mat4, Meets)) {
        if !changed.is_empty() {
            self.release(document, changed);
        }
        for m in &mut self.moving {
            let (place, meets) = at(m.node);
            m.put(place, meets);
        }
    }

    /// Takes the meshes at or below the `changed` nodes out of those that stand still.
    fn release(&mut self, document: &Document, changed: &[u32]) {
        let nodes = &document.hierarchy.nodes;
        let mut under = vec![false; nodes.len()];
        for &n in changed {
            if let Some(u) = under.get_mut(n as usize) {
                *u = true;
            }
        }
        // Parents come before children.
        for (i, n) in nodes.iter().enumerate() {
            if let Some(p) = n.parent {
                under[i] |= under[p as usize];
            }
        }
        self.still.retain(|run| {
            let Some((mesh, node)) = run.mesh else {
                return true;
            };
            let moves = under[node as usize];
            if moves {
                self.moving.push(Moving::new(&document.meshes[mesh]));
            }
            !moves
        });
    }

    /// The lowest point of what moves and blocks; infinite without any.
    pub(super) fn lowest_moving(&self) -> f32 {
        let on = self.moving.iter().filter(|m| m.meets == Meets::All);
        on.fold(f32::INFINITY, |y, m| y.min(m.bounds[0][1]))
    }

    /// The moving meshes that a ray can meet and that reach into `query`.
    pub(super) fn near(&self, query: Bounds) -> Vec<&Moving> {
        let [lo, hi] = query;
        (self.moving.iter())
            .filter(|m| m.meets != Meets::Nothing && (0..3).all(|k| m.bounds[0][k] <= hi[k] && m.bounds[1][k] >= lo[k]))
            .collect()
    }

    /// The triangles of `still`, ids of some that stand still, then those of `near` that block, in the world.
    pub(super) fn solid<'a>(
        &'a self,
        still: &'a [u32],
        near: &'a [&'a Moving],
    ) -> impl Iterator<Item = [Vec3; 3]> + 'a {
        let still = still.iter().map(|&id| self.triangles[id as usize]);
        let moved = near
            .iter()
            .filter(|m| m.meets == Meets::All)
            .flat_map(|m| m.triangles());
        still.chain(moved)
    }
}

/// Before the player moves: the world's collision follows its island as it stands, the one on the screen.
pub(crate) fn collision_system(
    mut scripts: ResMut<Scripts>,
    islands: Query<(&Island, &Shows)>,
    mut world: ResMut<WorldMesh>,
) {
    // An island stands nowhere before its first step.
    let Ok((island, shows)) = islands.get(scripts.island()) else {
        return;
    };
    if island.world().is_empty() {
        return;
    }
    let fresh = scripts.moved();
    // Only asked for nodes a script has changed or made passable, and what can be taken along.
    world.follow(&shows.0.avatar, &fresh, |n| {
        let active = island.active()[n as usize];
        let meets = match scripts.loose(n) {
            true if active && scripts.solid(n) => Meets::Rays,
            false if active && scripts.blocks(n) => Meets::All,
            _ => Meets::Nothing,
        };
        (island.matrix(n), meets)
    });
}

#[cfg(test)]
mod tests {
    use civbb_core::math::Pose;

    use super::*;

    #[test]
    fn a_query_beside_a_moving_mesh_does_not_look_at_its_triangles() {
        let document = civbb_corpus::world();
        let mut world = WorldMesh::from_document(&document, Pose::IDENTITY);
        let all = world.triangles().len();
        let away = Pose {
            pos: [100.0, 0.0, 0.0],
            ..Pose::IDENTITY
        };
        world.follow(&document, &[0], |_| (away.matrix(), Meets::All));
        let looked = |query| world.solid(&world.still_in(query), &world.near(query)).count();
        // All of the test world moved 100 m along x: nothing stands still, and nothing is left where it was.
        assert_eq!(looked([[-1.0; 3], [1.0; 3]]), 0);
        assert_eq!(
            looked([[86.0, -1.0, -1.0], [87.0, 1.0, 1.0]]),
            document.meshes[0].indices.len() / 3
        );
        assert_eq!(looked([[-200.0; 3], [200.0; 3]]), all);
        // Switched off, or somewhere that is no place, it is never looked at.
        for (place, meets) in [(away.matrix(), Meets::Nothing), ([f32::INFINITY; 16], Meets::All)] {
            world.follow(&document, &[], |_| (place, meets));
            assert!(world.near([[-200.0; 3], [200.0; 3]]).is_empty());
        }
    }
}
