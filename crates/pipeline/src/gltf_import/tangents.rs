//! Tangents for normal-mapped triangles whose vertices came without them (ADR 0186): MikkTSpace's, as glTF asks for.

use std::collections::HashMap;

use bevy_mikktspace::{Geometry, TangentSpace, generate_tangents};
use civbb_format::animator::{Clip, Curve, MeshProperty, Target};
use civbb_format::material::{Material, MaterialModel, TextureSlot};
use civbb_format::mesh::{Mesh, MeshIndex, ShapeDelta};
use civbb_format::world::{Asset, ScriptObject};

use super::Importer;
use crate::merge::NO_TANGENT;

/// Most triangles around a vertex that count. MikkTSpace recurses through them and compares each with every other.
const FAN: u8 = 128;

/// The mesh, submesh and material of each key of the clips' slot curves.
pub(super) fn swapped_in<'c>(clips: impl Iterator<Item = &'c Clip>) -> impl Iterator<Item = (MeshIndex, u8, u32)> {
    let slot = |c: &'c Curve| match c.target {
        Target::Mesh {
            mesh,
            property: MeshProperty::MaterialSlot { submesh },
        } => Some((mesh, submesh, &c.keys)),
        _ => None,
    };
    clips
        .flat_map(|c| &c.curves)
        .filter_map(slot)
        .flat_map(|(mesh, submesh, keys)| {
            // The animator refuses the other values.
            let index = |v: f32| (v >= 0.0 && v.fract() == 0.0).then_some(v as u32);
            keys.iter().filter_map(move |k| Some((mesh, submesh, index(k.value)?)))
        })
}

impl Importer<'_> {
    /// Gives vertices tangents where a normal map needs them and the file has none, also one that only a material `clips`
    /// swap in or a world's scripts bring: those give any material they may name to the first submesh of any object they
    /// see, and any mesh they may name to such an object. Runs once the materials are final.
    pub(super) fn tangents<'c>(
        &mut self,
        clips: impl Iterator<Item = &'c Clip>,
        scripted: Option<&(Vec<Asset>, Vec<ScriptObject>)>,
    ) -> Result<(), String> {
        // Per mesh and submesh, the first normal map among the materials swapped in.
        let mut swapped: HashMap<(MeshIndex, u8), TextureSlot> = HashMap::new();
        for (mesh, submesh, material) in swapped_in(clips) {
            if let Some(map) = self.materials.get(material as usize).and_then(normal_map) {
                swapped.entry((mesh, submesh)).or_insert(map);
            }
        }
        if let Some((assets, objects)) = scripted {
            let map = assets.iter().find_map(|a| match *a {
                Asset::Material(i) => normal_map(self.materials.get(i as usize)?),
                _ => None,
            });
            let named = assets.iter().filter_map(|a| match *a {
                Asset::Mesh(mesh) => Some(mesh),
                _ => None,
            });
            let seen = (objects.iter()).filter_map(|o| self.node_meshes.get(&o.node).map(|&m| m as MeshIndex));
            for (mesh, map) in named.chain(seen).filter_map(|mesh| Some((mesh, map?))) {
                swapped.entry((mesh, 0)).or_insert(map);
            }
        }
        for mesh in 0..self.meshes.len() {
            let mut m = std::mem::take(&mut self.meshes[mesh]);
            self.mesh_tangents(&mut m, |s| swapped.get(&(mesh as u32, u8::try_from(s).ok()?)).copied())?;
            self.meshes[mesh] = m;
        }
        Ok(())
    }

    fn mesh_tangents(&mut self, m: &mut Mesh, swapped: impl Fn(usize) -> Option<TextureSlot>) -> Result<(), String> {
        let count = m.positions.len();
        let none = |t: &[f32; 4]| t[..3] == [0.0; 3];
        let missing: Vec<bool> = if m.tangents.is_empty() {
            vec![true; count]
        } else {
            m.tangents.iter().map(none).collect()
        };
        // A vertex whose triangles disagree is split: the vertex and the tangent of each copy, and their indices.
        let mut copies: Vec<(u32, [f32; 4])> = Vec::new();
        let mut index: HashMap<(u32, [u32; 4]), u32> = HashMap::new();
        for (i, s) in m.submeshes.clone().into_iter().enumerate() {
            let own = normal_map(&self.materials[s.material as usize]);
            let Some(map) = own.or_else(|| swapped(i)) else {
                continue;
            };
            // The renderer takes a second UV set that is not there from the first.
            let second = map.uv_set == 1 && !m.uv1.is_empty();
            let uv = if second { &m.uv1 } else { &m.uv0 };
            let corners = s.first_index as usize..(s.first_index + s.index_count) as usize;
            let triangles = &m.indices[corners.clone()];
            if uv.is_empty() || !triangles.iter().any(|&v| missing[v as usize]) {
                continue;
            }
            let tangents = mikktspace(m, uv, triangles);
            m.tangents.resize(count, NO_TANGENT);
            for (corner, tangent) in corners.zip(tangents) {
                let v = m.indices[corner];
                let Some(t) = tangent.filter(|_| missing[v as usize]) else {
                    continue;
                };
                let first = &mut m.tangents[v as usize];
                if none(first) {
                    *first = t;
                } else if *first != t {
                    m.indices[corner] = *index.entry((v, t.map(f32::to_bits))).or_insert_with(|| {
                        copies.push((v, t));
                        (count + copies.len() - 1) as u32
                    });
                }
            }
        }
        self.split(m, &copies)
    }

    /// Appends a copy of each vertex in `copies`, with its own tangent and everything else the vertex has.
    fn split(&mut self, m: &mut Mesh, copies: &[(u32, [f32; 4])]) -> Result<(), String> {
        if copies.is_empty() {
            return Ok(());
        }
        fn again<T: Copy>(stream: &mut Vec<T>, copies: &[(u32, [f32; 4])]) {
            if !stream.is_empty() {
                stream.extend(copies.iter().map(|c| stream[c.0 as usize]).collect::<Vec<T>>());
            }
        }
        self.vertices_left = (self.vertices_left.checked_sub(copies.len())).ok_or("vertex cap exceeded")?;
        let count = m.positions.len() as u32;
        again(&mut m.positions, copies);
        again(&mut m.normals, copies);
        m.tangents.extend(copies.iter().map(|c| c.1));
        again(&mut m.uv0, copies);
        again(&mut m.uv1, copies);
        if let Some(s) = &mut m.skin {
            again(&mut s.vertex_joints, copies);
            again(&mut s.vertex_weights, copies);
        }
        for shape in &mut m.blend_shapes {
            // Deltas are in vertex order.
            for (vertex, c) in (count..).zip(copies) {
                let originals = &shape.deltas[..];
                if let Ok(d) = originals.binary_search_by_key(&c.0, |d| d.vertex) {
                    self.deltas_left = self.deltas_left.checked_sub(1).ok_or("shape delta cap exceeded")?;
                    let d = originals[d];
                    shape.deltas.push(ShapeDelta { vertex, ..d });
                }
            }
        }
        Ok(())
    }
}

fn normal_map(m: &Material) -> Option<TextureSlot> {
    match &m.model {
        MaterialModel::Pbr(p) => p.normal_tex,
        MaterialModel::Toon(t) => t.normal.map(|n| n.tex),
        MaterialModel::Unlit(_) => None,
    }
}

/// The tangent at each corner of `indices`' triangles; `None` where they do not say one (no area, a UV that stays the
/// same, numbers that are not finite).
fn mikktspace(m: &Mesh, uv: &[[f32; 2]], indices: &[u32]) -> Vec<Option<[f32; 4]>> {
    let mut t = Triangles {
        m,
        uv,
        indices,
        faces: Vec::new(),
        tangents: vec![None; indices.len()],
    };
    let mut fans: HashMap<[u32; 8], u8> = HashMap::new();
    for corner in (0..indices.len()).step_by(3) {
        t.faces.push(corner);
        let face = t.faces.len() - 1;
        let p = [0, 1, 2].map(|i| t.position(face, i));
        let welded = [0, 1, 2].map(|i| {
            let ([x, y, z], [nx, ny, nz], [u, v]) = (p[i], t.normal(face, i), t.tex_coord(face, i));
            [x, y, z, nx, ny, nz, u, v]
        });
        let good = welded.as_flattened().iter().all(|x| x.is_finite()) && p[0] != p[1] && p[1] != p[2] && p[2] != p[0];
        let keys = welded.map(|w| w.map(f32::to_bits));
        // Triangles without area would each be compared with all others.
        if !good || keys.iter().any(|k| fans.get(k).is_some_and(|n| *n == FAN)) {
            t.faces.pop();
            continue;
        }
        for k in keys {
            *fans.entry(k).or_default() += 1;
        }
    }
    generate_tangents(&mut t).expect("has no error cases");
    t.tangents
}

/// Triangles as MikkTSpace reads them, and the tangents it gives.
struct Triangles<'a> {
    m: &'a Mesh,
    uv: &'a [[f32; 2]],
    indices: &'a [u32],
    /// The first corner of each triangle that counts.
    faces: Vec<usize>,
    tangents: Vec<Option<[f32; 4]>>,
}

impl Triangles<'_> {
    fn vertex(&self, face: usize, corner: usize) -> usize {
        self.indices[self.faces[face] + corner] as usize
    }
}

/// Vertices weld by their bits, so -0 becomes 0.
impl Geometry for Triangles<'_> {
    fn num_faces(&self) -> usize {
        self.faces.len()
    }

    fn num_vertices_of_face(&self, _: usize) -> usize {
        3
    }

    fn position(&self, face: usize, corner: usize) -> [f32; 3] {
        self.m.positions[self.vertex(face, corner)].map(|x| x + 0.0)
    }

    fn normal(&self, face: usize, corner: usize) -> [f32; 3] {
        self.m.normals[self.vertex(face, corner)].map(|x| x + 0.0)
    }

    /// V up, as MikkTSpace and the green channel of glTF's normal maps have it.
    fn tex_coord(&self, face: usize, corner: usize) -> [f32; 2] {
        let [u, v] = self.uv[self.vertex(face, corner)];
        [u + 0.0, 0.0 - v]
    }

    fn set_tangent(&mut self, tangent: Option<TangentSpace>, face: usize, corner: usize) {
        // Zero or not finite after an overflow: none.
        let unit = |t: &[f32; 4]| (0.5..2.0).contains(&t[..3].iter().map(|x| x * x).sum::<f32>());
        self.tangents[self.faces[face] + corner] = tangent.map(|t| t.tangent_encoded()).filter(unit);
    }
}
