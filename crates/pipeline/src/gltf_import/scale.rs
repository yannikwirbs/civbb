//! Meshes on mirrored or unevenly scaled nodes: triangles wound as they are drawn, and normals that the renderer's plain
//! matrices turn the right way (ADR 0189).

use civbb_core::math::{Pose, cross, dot, length, scale, world_matrices};
use civbb_format::math::{Mat4, Vec3};
use civbb_format::mesh::Mesh;

use super::Importer;

/// How far the axes' scales and angles may be off before normals are corrected: 0.006 degrees.
const EVEN: f32 = 1e-4;

impl Importer<'_> {
    /// Turns the meshes from glTF's convention into the format's, for the rest pose. Runs once they have their tangents.
    ///
    /// As recorded from Unity: the winding goes with the renderer's own transform, a skinned mesh's with its root bone's if
    /// it has one, whatever its other bones do. glTF says the same without the root bone.
    pub(super) fn node_scales(&mut self) {
        let parents: Vec<_> = self.nodes.iter().map(|n| n.parent).collect();
        let rest: Vec<_> = self.nodes.iter().map(|n| n.rest).collect();
        let world = world_matrices(&parents, Pose::IDENTITY, &rest);
        for node in self.doc.nodes() {
            let Some(at) = self.map[node.index()] else { continue };
            let Some(&mesh) = self.node_meshes.get(&at) else {
                continue;
            };
            let skeleton = node.skin().and_then(|s| s.skeleton());
            let root = skeleton.and_then(|r| self.map[r.index()]).unwrap_or(at);
            let m = &mut self.meshes[mesh];
            if m.skin.as_ref().is_none_or(|s| s.joints.is_empty()) {
                straighten_normals(m, &world[at as usize]);
            }
            let [x, y, z] = axes(&world[root as usize]);
            if dot(cross(x, y), z) < 0.0 {
                mirror(m);
            }
        }
    }
}

/// The first three columns of a world matrix.
fn axes(m: &Mat4) -> [Vec3; 3] {
    [0, 4, 8].map(|c| [m[c], m[c + 1], m[c + 2]])
}

/// Winds the triangles the other way round and turns the bitangents with them.
fn mirror(m: &mut Mesh) {
    m.indices.as_chunks_mut::<3>().0.iter_mut().for_each(|t| t.swap(1, 2));
    for t in m.tangents.iter_mut().filter(|t| t[..3] != [0.0; 3]) {
        t[3] = -t[3];
    }
}

/// Changes a rigid mesh's normals so that `world` times them points where the inverse transpose of `world` times the
/// old ones does: multiplied by the inverse of `world`'s square. Later turns and even scales keep that right.
fn straighten_normals(m: &mut Mesh, world: &Mat4) {
    let axes = axes(world);
    let size = axes.iter().map(|&a| dot(a, a)).sum::<f32>() / 3.0;
    if size <= 0.0 || !size.is_finite() {
        return;
    }
    let square = axes.map(|a| axes.map(|b| dot(a, b) / size));
    let even = (0..3).all(|i| (0..3).all(|j| (square[i][j] - f32::from(i == j)).abs() <= 2.0 * EVEN));
    if even {
        return;
    }
    // The inverse up to its determinant, which a flat scale makes 0.
    let [x, y, z] = square;
    let inverse = [cross(y, z), cross(z, x), cross(x, y)];
    let turn = |n: Vec3| inverse.map(|row| dot(row, n));
    let mut shrink = vec![1.0; m.normals.len()];
    for (n, k) in m.normals.iter_mut().zip(&mut shrink) {
        let l = length(turn(*n));
        if l > 0.0 {
            *k = 1.0 / l;
            *n = scale(turn(*n), *k);
        }
    }
    for d in m.blend_shapes.iter_mut().flat_map(|s| &mut s.deltas) {
        d.normal = scale(turn(d.normal), shrink[d.vertex as usize]);
    }
}
