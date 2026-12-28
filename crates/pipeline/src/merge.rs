//! Compiler stage 3 mesh merging: meshes that are always visible together become one skinned mesh, and submeshes
//! sharing a material one draw (design doc §9, ADR 0027).

use std::collections::{HashMap, HashSet};

use civbb_format::Document;
use civbb_format::animator::{MeshProperty, NodeProperty, Target};
use civbb_format::face::EyeDriver;
use civbb_format::hierarchy::NodeIndex;
use civbb_format::material::AlphaMode;
use civbb_format::math::Mat4;
use civbb_format::mesh::{FirstPerson, Mesh, Skin, Submesh};

use crate::renumber::Renumber;

/// How much merging removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    /// Meshes, each one skinning job.
    pub meshes: usize,
    /// Submeshes, each one draw.
    pub submeshes: usize,
}

const IDENTITY: Mat4 = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// The tangent of a vertex without one in a mesh with others: the renderer leaves the normal map out there.
pub(crate) const NO_TANGENT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// What merged meshes share: the animated-activity nodes above them (so they show in exactly the same states),
/// first-person visibility and which UV sets they have (missing tangents have a value that says so, ADR 0186).
#[derive(PartialEq, Eq)]
struct Key {
    toggles: Vec<NodeIndex>,
    first_person: FirstPerson,
    uvs: [bool; 2],
}

/// Merges meshes of a validated, pruned avatar in place; it stays valid and looks the same in every state.
pub fn merge(a: &mut Document) -> Merged {
    // A world's meshes stay on their nodes: scripts move those, and what is skinned is not walked on (ADR 0284).
    if a.world().is_some() {
        return Merged::default();
    }
    let meshes_before = a.meshes.len();
    let submeshes_before: usize = a.meshes.iter().map(|m| m.submeshes.len()).sum();
    let n = a.hierarchy.nodes.len();
    let mut toggled = vec![false; n];
    let mut renderer = vec![false; a.meshes.len()];
    for c in a.clips.iter().flat_map(|c| &c.curves) {
        match c.target {
            Target::Node {
                node,
                property: NodeProperty::Active,
            } => toggled[node as usize] = true,
            Target::Mesh {
                mesh,
                property:
                    MeshProperty::Visible | MeshProperty::Material { .. } | MeshProperty::MaterialSlot { submesh: _ },
            } => renderer[mesh as usize] = true,
            _ => {}
        }
    }
    let mut per_node = vec![0; n];
    for m in &a.meshes {
        per_node[m.node as usize] += 1;
    }
    // A mesh merges only when it is its node's only mesh, no clip animates its visibility or materials, it draws
    // nothing blended (draw order) and some state can show it.
    let keys: Vec<Option<Key>> = (a.meshes.iter().enumerate())
        .map(|(mi, m)| {
            let node = m.node as usize;
            let blended = m
                .submeshes
                .iter()
                .any(|s| matches!(a.materials[s.material as usize].alpha, AlphaMode::Blend { .. }));
            if per_node[node] > 1 || renderer[mi] || blended || m.hidden {
                return None;
            }
            let mut toggles = Vec::new();
            let mut at = Some(m.node);
            while let Some(i) = at {
                let node = &a.hierarchy.nodes[i as usize];
                if toggled[i as usize] {
                    toggles.push(i);
                } else if !node.active {
                    return None;
                }
                at = node.parent;
            }
            Some(Key {
                toggles,
                first_person: m.first_person,
                uvs: [!m.uv0.is_empty(), !m.uv1.is_empty()],
            })
        })
        .collect();

    // In mesh order, a mesh joins the first group with its key when no shape name repeats (face tracking finds
    // shapes by name) and joints still fit 16-bit indices.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut of = vec![None; a.meshes.len()];
    {
        let mut names: Vec<HashSet<&str>> = Vec::new();
        let mut joints: Vec<usize> = Vec::new();
        for (i, m) in a.meshes.iter().enumerate() {
            let Some(key) = &keys[i] else { continue };
            let own: Vec<&str> = m.blend_shapes.iter().map(|s| s.name.as_str()).collect();
            let j = m.skin.as_ref().map_or(0, |s| s.joints.len()).max(1);
            let fits = |g: usize| {
                keys[groups[g][0]].as_ref() == Some(key)
                    && own.iter().all(|s| !names[g].contains(s))
                    && joints[g] + j <= 1 << 16
            };
            let g = match (0..groups.len()).find(|&g| fits(g)) {
                Some(g) => g,
                None => {
                    groups.push(Vec::new());
                    names.push(HashSet::new());
                    joints.push(0);
                    groups.len() - 1
                }
            };
            groups[g].push(i);
            names[g].extend(&own);
            joints[g] += j;
            of[i] = Some(g);
        }
    }

    // Old mesh to new mesh and the offset of its shapes there.
    let mut target = vec![(0u32, 0u32); a.meshes.len()];
    let shape_counts: Vec<u32> = a.meshes.iter().map(|m| m.blend_shapes.len() as u32).collect();
    let mut old: Vec<Option<Mesh>> = std::mem::take(&mut a.meshes).into_iter().map(Some).collect();
    for i in 0..old.len() {
        let Some(mut m) = old[i].take() else { continue };
        let new = a.meshes.len() as u32;
        if let Some(g) = of[i] {
            let members = &groups[g];
            if members.len() > 1 {
                let mut parts = vec![m];
                parts.extend(members[1..].iter().map(|&j| old[j].take().expect("merged once")));
                let mut shapes = 0;
                for (&j, part) in members.iter().zip(&parts) {
                    target[j] = (new, shapes);
                    shapes += part.blend_shapes.len() as u32;
                }
                m = combine(parts);
            } else {
                target[i] = (new, 0);
            }
            coalesce(&mut m);
        } else {
            target[i] = (new, 0);
        }
        a.meshes.push(m);
    }
    if let Some(face) = a.avatar_mut().and_then(|r| r.face.as_mut()) {
        let mut binds: Vec<_> = face
            .visemes
            .iter_mut()
            .flat_map(|v| &mut v.binds)
            .chain(&mut face.blink)
            .collect();
        if let Some(EyeDriver::Shapes { up, down, left, right }) = face.eyes.as_mut().map(|e| &mut e.driver) {
            binds.extend(up.iter_mut().chain(down).chain(left).chain(right));
        }
        for b in binds {
            let (mesh, offset) = target[b.mesh as usize];
            b.mesh = mesh;
            b.shape += offset;
        }
    }
    let shapes = (target.iter().zip(&shape_counts))
        .map(|(&(_, offset), &count)| (0..count).map(|s| Some(s + offset)).collect())
        .collect();
    Renumber {
        meshes: target.iter().map(|&(mesh, _)| Some(mesh)).collect(),
        shapes,
        ..Renumber::default()
    }
    .apply(a);
    Merged {
        meshes: meshes_before - a.meshes.len(),
        submeshes: submeshes_before - a.meshes.iter().map(|m| m.submeshes.len()).sum::<usize>(),
    }
}

/// Appends meshes into one skinned mesh on the first one's node. A rigid mesh becomes skinned to its own node with
/// an identity inverse bind, which places it as before; joints with the same node and inverse bind are shared.
fn combine(parts: Vec<Mesh>) -> Mesh {
    let first = &parts[0];
    let mut out = Mesh {
        name: first.name.clone(),
        node: first.node,
        first_person: first.first_person,
        ..Mesh::default()
    };
    let tangents = parts.iter().any(|m| !m.tangents.is_empty());
    let mut skin = Skin::default();
    let mut shared: HashMap<(NodeIndex, [u32; 16]), u16> = HashMap::new();
    for m in parts {
        let base = out.positions.len() as u32;
        let first_index = out.indices.len() as u32;
        let v = m.positions.len();
        let s = match m.skin {
            Some(s) if !s.joints.is_empty() => s,
            _ => Skin {
                joints: vec![m.node],
                inverse_bind: vec![IDENTITY],
                vertex_joints: vec![[0; 4]; v],
                vertex_weights: vec![[1.0, 0.0, 0.0, 0.0]; v],
            },
        };
        let map: Vec<u16> = s
            .joints
            .iter()
            .zip(&s.inverse_bind)
            .map(|(&j, ib)| {
                *shared.entry((j, ib.map(f32::to_bits))).or_insert_with(|| {
                    skin.joints.push(j);
                    skin.inverse_bind.push(*ib);
                    (skin.joints.len() - 1) as u16
                })
            })
            .collect();
        skin.vertex_joints
            .extend(s.vertex_joints.iter().map(|js| js.map(|j| map[j as usize])));
        skin.vertex_weights.extend(s.vertex_weights);
        out.positions.extend(m.positions);
        out.normals.extend(m.normals);
        out.tangents.extend(m.tangents);
        if tangents {
            out.tangents.resize(out.positions.len(), NO_TANGENT);
        }
        out.uv0.extend(m.uv0);
        out.uv1.extend(m.uv1);
        out.indices.extend(m.indices.iter().map(|i| i + base));
        out.submeshes.extend(m.submeshes.iter().map(|s| Submesh {
            first_index: s.first_index + first_index,
            ..*s
        }));
        out.blend_shapes.extend(m.blend_shapes.into_iter().map(|mut s| {
            s.deltas.iter_mut().for_each(|d| d.vertex += base);
            s
        }));
    }
    out.skin = Some(skin);
    out
}

/// Joins each material's submeshes into one, materials in order of first use. Only for meshes without blended
/// submeshes: opaque and cutout draws are depth-tested, so their order does not change the image.
fn coalesce(m: &mut Mesh) {
    let mut order: Vec<u32> = Vec::new();
    for s in &m.submeshes {
        if !order.contains(&s.material) {
            order.push(s.material);
        }
    }
    if order.len() == m.submeshes.len() {
        return;
    }
    let mut indices = Vec::with_capacity(m.indices.len());
    let mut submeshes = Vec::with_capacity(order.len());
    for material in order {
        let first_index = indices.len() as u32;
        for s in m.submeshes.iter().filter(|s| s.material == material) {
            let start = s.first_index as usize;
            indices.extend_from_slice(&m.indices[start..start + s.index_count as usize]);
        }
        submeshes.push(Submesh {
            first_index,
            index_count: indices.len() as u32 - first_index,
            material,
        });
    }
    m.indices = indices;
    m.submeshes = submeshes;
}
