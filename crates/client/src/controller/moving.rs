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
    /// Its node and all above it are active, its collider blocks (ADR 0296), and its place is finite.
    on: bool,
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
            on: false,
        }
    }

    pub(super) fn node(&self) -> u32 {
        self.node
    }

    /// Its triangles in the world.
    pub(super) fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.local.iter().map(|t| t.map(|p| transform_point(&self.place, p)))
    }

    fn put(&mut self, place: Mat4, on: bool) {
        let [lo, hi] = self.held;
        let corners: [Vec3; 8] = std::array::from_fn(|c| {
            let corner = std::array::from_fn(|k| if c >> k & 1 == 0 { lo[k] } else { hi[k] });
            transform_point(&place, corner)
        });
        let finite = corners.iter().flatten().all(|v| v.is_finite());
        (self.place, self.bounds, self.on) = (place, around(corners), on && finite);
    }
}

impl WorldMesh {
    /// Follows the scripts: the meshes of `document` at or below the `changed` nodes move from now on, and each that
    /// moves is put where `at` says its node is, on if that node and all above it are active.
    pub fn follow(&mut self, document: &Document, changed: &[u32], at: impl Fn(u32) -> (Mat4, bool)) {
        if !changed.is_empty() {
            self.release(document, changed);
        }
        for m in &mut self.moving {
            let (place, on) = at(m.node);
            m.put(place, on);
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

    /// The lowest point of what moves and is on; infinite without any.
    pub(super) fn lowest_moving(&self) -> f32 {
        let on = self.moving.iter().filter(|m| m.on);
        on.fold(f32::INFINITY, |y, m| y.min(m.bounds[0][1]))
    }

    /// The moving meshes that are on and reach into `query`.
    pub(super) fn near(&self, query: Bounds) -> Vec<&Moving> {
        let [lo, hi] = query;
        (self.moving.iter())
            .filter(|m| m.on && (0..3).all(|k| m.bounds[0][k] <= hi[k] && m.bounds[1][k] >= lo[k]))
            .collect()
    }

    /// The triangles that stand still, then those of `near`, in the world.
    pub(super) fn solid<'a>(&'a self, near: &'a [&'a Moving]) -> impl Iterator<Item = [Vec3; 3]> + 'a {
        let still = self.still.iter().flat_map(|r| &self.triangles[r.triangles.clone()]);
        let moved = near.iter().flat_map(|m| m.triangles());
        still.copied().chain(moved)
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
    // Only asked for nodes a script has changed or made passable.
    world.follow(&shows.0.avatar, &fresh, |n| {
        let on = island.active()[n as usize] && scripts.blocks(n);
        (island.matrix(n), on)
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
        world.follow(&document, &[0], |_| (away.matrix(), true));
        let looked = |query| world.solid(&world.near(query)).count();
        // All of the test world moved 100 m along x: nothing stands still, and nothing is left where it was.
        assert_eq!(looked([[-1.0; 3], [1.0; 3]]), 0);
        assert_eq!(
            looked([[86.0, -1.0, -1.0], [87.0, 1.0, 1.0]]),
            document.meshes[0].indices.len() / 3
        );
        assert_eq!(looked([[-200.0; 3], [200.0; 3]]), all);
        // Switched off, or somewhere that is no place, it is never looked at.
        for (place, on) in [(away.matrix(), false), ([f32::INFINITY; 16], true)] {
            world.follow(&document, &[], |_| (place, on));
            assert!(world.near([[-200.0; 3], [200.0; 3]]).is_empty());
        }
    }
}
