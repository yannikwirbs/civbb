//! What a world's scripts change on the renderers of an island (ADR 0296).

use std::collections::{BTreeMap, HashMap};

use civbb_core::math::{Pose, conj, cross, dot, mat4_mul, mul, sub};
use civbb_format::Document;
use civbb_format::hierarchy::NodeIndex;
use civbb_format::material::Material;
use civbb_format::math::{Mat4, Quat, Transform, Vec3};
use civbb_format::mesh::MeshIndex;
use civbb_format::world::Asset;

use super::Island;

/// A change to the renderer of a node: the meshes that hang from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Change {
    /// The renderer is switched on or off.
    Enabled(NodeIndex, bool),
    /// Submesh 0 takes this material of the document; with none, the renderer isn't drawn.
    Material(NodeIndex, Option<u32>),
    /// The node shows its own meshes again (`None`), or this one or nothing instead.
    Mesh(NodeIndex, Option<Option<MeshIndex>>),
    /// The weight, 0 to 1, of a blendshape.
    Weight(NodeIndex, u32, f32),
}

/// `p` in the space that `m` maps from; `None` where `m` is flat or something is not finite.
pub(crate) fn within(m: &Mat4, p: Vec3) -> Option<Vec3> {
    let [a, b, c, t] = [0, 4, 8, 12].map(|i| [m[i], m[i + 1], m[i + 2]]);
    let (d, bc) = (sub(p, t), cross(b, c));
    let det = dot(a, bc);
    let q = [dot(d, bc), dot(d, cross(c, a)), dot(d, cross(a, b))].map(|x| x / det);
    (det.is_normal() && q.iter().all(|x| x.is_finite())).then_some(q)
}

/// The matrix of a node at `local` under `parent`.
fn under(parent: &Mat4, local: &Transform) -> Mat4 {
    let turned = Pose {
        pos: local.translation,
        rot: local.rotation,
        scale: 1.0,
    };
    let mut m = turned.matrix();
    for (column, s) in m.as_chunks_mut::<4>().0.iter_mut().zip(local.scale) {
        column[..3].iter_mut().for_each(|x| *x *= s);
    }
    mat4_mul(parent, &m)
}

/// The changes to one island so far.
pub(super) struct Scripted {
    /// Per node, its own meshes.
    of: Vec<Vec<usize>>,
    /// Per node, what its renderer was last switched to.
    enabled: Vec<Option<bool>>,
    /// Per node, the material its renderer was last given.
    material: Vec<Option<Option<u32>>>,
    /// The nodes that show something else than their own meshes, and what.
    other: BTreeMap<NodeIndex, Option<MeshIndex>>,
    /// Per mesh, the node it is drawn at.
    place: Vec<Option<NodeIndex>>,
    weights: HashMap<(NodeIndex, u32), f32>,
    /// Per material of [`super::Model::painted`], what it was last painted and as which paint.
    painted: Vec<Option<(u64, Material)>>,
    /// Paints so far.
    paints: u64,
}

/// The materials of `document` whose values its scripts can set, ascending, each once.
pub(super) fn painted_of(document: &Document) -> Vec<u32> {
    let Some(scripts) = document.world().and_then(|w| w.scripts.as_ref()) else {
        return Vec::new();
    };
    let mut painted: Vec<u32> = (scripts.names.iter())
        .filter_map(|n| match scripts.assets.get(n.material as usize) {
            Some(&Asset::Material(m)) => Some(m).filter(|&m| (m as usize) < document.materials.len()),
            _ => None,
        })
        .collect();
    painted.sort_unstable();
    painted.dedup();
    painted
}

/// Where each mesh is drawn, `own` being its node: there while that node shows it, else at the first node that names it
/// (`other`, by node), else nowhere. And whether a mesh is wanted at two places.
fn places(
    own: impl Iterator<Item = NodeIndex>,
    other: &BTreeMap<NodeIndex, Option<MeshIndex>>,
) -> (Vec<Option<NodeIndex>>, bool) {
    let mut place: Vec<_> = (own.zip(0..))
        .map(|(node, mesh)| other.get(&node).is_none_or(|&o| o == Some(mesh)).then_some(node))
        .collect();
    let mut twice = false;
    for (&node, &mesh) in other {
        if let Some(at) = mesh.and_then(|m| place.get_mut(m as usize)) {
            twice |= *at.get_or_insert(node) != node;
        }
    }
    (place, twice)
}

impl Scripted {
    fn new(meshes: &[(NodeIndex, bool)], nodes: usize, painted: usize) -> Self {
        let mut of = vec![Vec::new(); nodes];
        for (i, &(node, _)) in meshes.iter().enumerate() {
            if let Some(of) = of.get_mut(node as usize) {
                of.push(i);
            }
        }
        Self {
            of,
            enabled: vec![None; nodes],
            material: vec![None; nodes],
            other: BTreeMap::new(),
            place: meshes.iter().map(|&(node, _)| Some(node)).collect(),
            weights: HashMap::new(),
            painted: vec![None; painted],
            paints: 0,
        }
    }

    /// The mesh whose renderer draws `mesh` at `at`: itself at home, else the node's own.
    fn renderer(&self, mesh: usize, home: NodeIndex, at: NodeIndex) -> usize {
        let own = || self.of.get(at as usize).and_then(|of| of.first().copied());
        if home == at { mesh } else { own().unwrap_or(mesh) }
    }

    /// Which `meshes` (node and hidden at rest) are drawn, `active` per node.
    pub(super) fn draw(&self, meshes: &[(NodeIndex, bool)], active: &[bool], drawn: &mut [bool]) {
        for (i, ((d, &(home, _)), &place)) in drawn.iter_mut().zip(meshes).zip(&self.place).enumerate() {
            *d = place.is_some_and(|at| {
                let hidden = meshes[self.renderer(i, home, at)].1;
                let at = at as usize;
                self.enabled[at].unwrap_or(!hidden) && active[at] && self.material[at] != Some(None)
            });
        }
    }
}

impl Island {
    /// The node's transform and switch as the scripts last left them, or at rest, and its parent. Unlike
    /// [`Island::world`], of this frame: before the island's step.
    pub(crate) fn put(&self, node: NodeIndex) -> Option<(Transform, bool, Option<NodeIndex>)> {
        let (locals, active) = match &self.changed {
            Some((locals, active)) => (locals, active),
            None => (&self.model.rest, &self.model.active),
        };
        let n = node as usize;
        Some((*locals.get(n)?, *active.get(n)?, *self.model.parents.get(n)?))
    }

    /// Shows what scripts changed from the next step on; changes of nodes the model does not have are ignored. True if
    /// a mesh is now wanted at two places.
    pub(crate) fn change(&mut self, changes: &[Change]) -> bool {
        if changes.is_empty() {
            return false;
        }
        let meshes = &self.model.meshes;
        let nodes = self.model.rest.len();
        let painted = self.model.painted.len();
        let s = (self.scripted).get_or_insert_with(|| Box::new(Scripted::new(meshes, nodes, painted)));
        let mut moved = false;
        for &change in changes {
            match change {
                Change::Enabled(node, on) => {
                    if let Some(e) = s.enabled.get_mut(node as usize) {
                        *e = Some(on);
                    }
                }
                Change::Material(node, material) => {
                    if let Some(m) = s.material.get_mut(node as usize) {
                        *m = Some(material);
                    }
                }
                Change::Mesh(node, mesh) if (node as usize) < nodes => {
                    match mesh {
                        Some(mesh) => s.other.insert(node, mesh),
                        None => s.other.remove(&node),
                    };
                    moved = true;
                }
                Change::Weight(node, shape, weight) if (node as usize) < nodes => {
                    s.weights.insert((node, shape), weight);
                }
                Change::Mesh(..) | Change::Weight(..) => {}
            }
        }
        if !moved {
            return false;
        }
        let (place, twice) = places(meshes.iter().map(|m| m.0), &s.other);
        s.place = place;
        twice
    }

    /// Shows material `index` of the document as `material` from now on; ignored for one scripts cannot set.
    pub(crate) fn paint(&mut self, index: u32, material: &Material) {
        let Ok(at) = self.model.painted.binary_search(&index) else {
            return;
        };
        let (meshes, nodes, painted) = (&self.model.meshes, self.model.rest.len(), self.model.painted.len());
        let s = (self.scripted).get_or_insert_with(|| Box::new(Scripted::new(meshes, nodes, painted)));
        s.paints += 1;
        s.painted[at] = Some((s.paints, material.clone()));
    }

    /// Per material of [`super::Model::painted`], what it was last painted and as which paint, and the paints so far;
    /// empty and 0 while nothing is painted.
    pub(crate) fn painted(&self) -> (&[Option<(u64, Material)>], u64) {
        match &self.scripted {
            Some(s) if s.paints > 0 => (&s.painted, s.paints),
            _ => (&[], 0),
        }
    }

    /// Puts `node` at `pos` in the world, turned by `rot`, as a hand holding it does: now, and from the next step on.
    /// Returns the local transform that does it, the node's own scale kept; `None` before the first step, for a node
    /// the model does not have, under a flat parent and for what is not finite.
    pub(crate) fn carry(&mut self, node: NodeIndex, pos: Vec3, rot: Quat) -> Option<Transform> {
        let node = node as usize;
        if node >= self.world.len() {
            return None;
        }
        let parent = self.model.parents[node].map(|p| p as usize);
        let origin = self.origin;
        let above = parent.map_or_else(|| origin.matrix(), |p| self.matrix(p as NodeIndex));
        let turned = parent.map_or(origin.rot, |p| self.world[p].rot);
        let local = Transform {
            translation: within(&above, pos)?,
            rotation: mul(conj(turned), rot),
            scale: self.locals[node].scale,
        };
        if !local.rotation.iter().all(|x| x.is_finite()) {
            return None;
        }
        let (rest, _) = (self.changed).get_or_insert_with(|| (self.model.rest.clone(), self.model.active.clone()));
        rest[node] = local;
        self.locals[node] = local;
        // Parents come before children: from the node on, each is placed again under its own.
        for i in node..self.world.len() {
            let parent = self.model.parents[i].map(|p| p as usize);
            self.world[i] = parent.map_or(origin, |p| self.world[p]).then(&self.locals[i]);
            if !self.matrices.is_empty() {
                let above = parent.map_or_else(|| origin.matrix(), |p| self.matrices[p]);
                let m = under(&above, &self.locals[i]);
                self.world[i].pos = [m[12], m[13], m[14]];
                self.matrices[i] = m;
            }
        }
        Some(local)
    }

    /// The node `mesh` is drawn at instead of its own, or its own, once a script has changed the island.
    pub fn place_of(&self, mesh: usize) -> Option<NodeIndex> {
        self.scripted.as_ref()?.place.get(mesh).copied().flatten()
    }

    /// Puts the scripts' blendshape weights into `out`, per mesh.
    pub(super) fn scripted_weights(&self, out: &mut [Vec<f32>]) {
        let Some(s) = &self.scripted else { return };
        for (&(node, shape), &weight) in &s.weights {
            for &mesh in &s.of[node as usize] {
                if let Some(w) = out[mesh].get_mut(shape as usize) {
                    *w = weight;
                }
            }
        }
    }

    /// [`Island::submesh_materials`] where the scripts have a say; false where they don't.
    pub(super) fn scripted_materials(&self, document: &Document, mesh: usize, out: &mut Vec<u32>) -> bool {
        let Some(s) = &self.scripted else { return false };
        let Some(at) = s.place.get(mesh).copied().flatten() else {
            return false;
        };
        let renderer = s.renderer(mesh, self.model.meshes[mesh].0, at);
        let given = s.material[at as usize];
        if renderer == mesh && given.is_none() {
            return false;
        }
        let theirs = &document.meshes[renderer].submeshes;
        let ours = document.meshes[mesh].submeshes.iter().enumerate();
        out.extend(ours.map(|(i, own)| theirs.get(i).unwrap_or(own).material));
        if let (Some(Some(given)), Some(first)) = (given, out.first_mut()) {
            *first = given;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mesh_is_drawn_at_its_own_node_or_at_the_first_that_names_it() {
        let at = |other: &[(u32, Option<u32>)]| places([1, 2, 3].into_iter(), &other.iter().copied().collect());
        assert_eq!(at(&[]), (vec![Some(1), Some(2), Some(3)], false));
        // Two swap.
        assert_eq!(
            at(&[(1, Some(1)), (2, Some(0))]),
            (vec![Some(2), Some(1), Some(3)], false)
        );
        // Nothing, and its own named.
        assert_eq!(at(&[(1, None), (2, Some(1))]), (vec![None, Some(2), Some(3)], false));
        // One that its own node shows, and one that two others name.
        assert_eq!(at(&[(1, Some(1))]), (vec![None, Some(2), Some(3)], true));
        assert_eq!(
            at(&[(1, Some(2)), (2, Some(2)), (3, None)]),
            (vec![None, None, Some(1)], true)
        );
        // A mesh and a node the document does not have.
        assert_eq!(at(&[(9, Some(7))]), (vec![Some(1), Some(2), Some(3)], false));
    }
}
