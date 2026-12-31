//! Eyes for a generated avatar: whites and pupils on eye bones, lids that blink and an eye look by bones or by shapes, as VRM
//! and legacy avatars have them.

use civbb_format::Document;
use civbb_format::face::{EyeDriver, EyeLook, RangeMap, ShapeBind};
use civbb_format::hierarchy::{BoneNode, HumanBone, Node, NodeIndex};
use civbb_format::math::{Mat4, Transform, Vec3};
use civbb_format::mesh::{BlendShape, ShapeDelta, Submesh};

/// The left and right eye bone below the head bone.
const EYES: [Vec3; 2] = [[0.03, 0.06, 0.08], [-0.03, 0.06, 0.08]];
/// Half width, half height and how far before the head bone: the white, then the pupil. A generated avatar's first outfit is
/// a shell around its whole body that reaches 0.1166 there.
const QUADS: [(f32, f32, f32); 2] = [(0.018, 0.014, 0.119), (0.006, 0.008, 0.121)];
/// How far the pupils go sideways and up or down at a shape's full weight: they stay on their white.
const LOOK: [f32; 2] = [0.01, 0.005];

/// The first mesh's shapes [`add`] appends, in this order.
pub const SHAPES: [&str; 5] = ["Blink", "LookUp", "LookDown", "LookLeft", "LookRight"];

/// Gives a generated avatar eye bones (at rest a quarter turn off the head's axes, as Blender's bones are), per eye a white
/// (material `EyeWhite`, on the head) and a pupil (`Pupil`, on the eye bone) on its first mesh, the shapes [`SHAPES`] there
/// (`Blink` flattens both onto the white's lower edge, the looks move the pupils), blink binds, and an eye look that moves the shapes or, without `by_shapes`, the bones.
/// Every direction is full at 30 degrees: 10 inwards, 20 outwards, 12 down and 8 up for bones, weight 1 for shapes.
/// Returns the left and right eye's node.
pub fn add(avatar: &mut Document, by_shapes: bool) -> [NodeIndex; 2] {
    let first = avatar.hierarchy.nodes.len() as NodeIndex;
    let shape = avatar.meshes[0].blend_shapes.len() as u32;
    let bind = |k: u32| ShapeBind {
        mesh: 0,
        shape: shape + k,
        weight: 1.0,
    };
    let role = avatar.avatar_mut().expect("generated documents are avatars");
    let humanoid = role.humanoid.as_mut().expect("generated avatars are humanoid");
    let head = humanoid.node(HumanBone::Head).expect("generated humanoids have a head");
    humanoid.bones.extend([
        BoneNode {
            bone: HumanBone::LeftEye,
            node: first,
        },
        BoneNode {
            bone: HumanBone::RightEye,
            node: first + 1,
        },
    ]);
    let range = |degrees: f32| RangeMap {
        input_max: 30.0,
        output_scale: if by_shapes { 1.0 } else { degrees },
    };
    let face = role.face.get_or_insert_with(Default::default);
    face.blink = vec![bind(0)];
    face.eyes = Some(EyeLook {
        driver: if by_shapes {
            EyeDriver::Shapes {
                up: vec![bind(1)],
                down: vec![bind(2)],
                left: vec![bind(3)],
                right: vec![bind(4)],
            }
        } else {
            EyeDriver::Bones {
                left: Some(first),
                right: Some(first + 1),
            }
        },
        horizontal_inner: range(10.0),
        horizontal_outer: range(20.0),
        vertical_down: range(12.0),
        vertical_up: range(8.0),
    });
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let eye = |(name, at): (&str, Vec3)| Node {
        name: name.into(),
        parent: Some(head),
        rest: Transform {
            translation: at,
            rotation: [half, 0.0, 0.0, half],
            ..Transform::IDENTITY
        },
        active: true,
    };
    (avatar.hierarchy.nodes).extend([("Eye.L", EYES[0]), ("Eye.R", EYES[1])].map(eye));
    draw(avatar, head, [first, first + 1]);
    [first, first + 1]
}

/// The quads on the first mesh and the shapes that move them: the whites of both eyes, then their pupils.
fn draw(avatar: &mut Document, head: NodeIndex, bones: [NodeIndex; 2]) {
    let mut at: Vec3 = [0.0; 3];
    let mut node = Some(head);
    while let Some(n) = node {
        let rest = &avatar.hierarchy.nodes[n as usize].rest;
        at = std::array::from_fn(|k| at[k] + rest.translation[k]);
        node = avatar.hierarchy.nodes[n as usize].parent;
    }
    let materials = avatar.materials.len() as u32;
    avatar.materials.extend([
        crate::toon("EyeWhite", [0.95, 0.95, 0.95, 1.0]),
        crate::toon("Pupil", [0.02, 0.02, 0.02, 1.0]),
    ]);
    let mesh = &mut avatar.meshes[0];
    let skin = mesh.skin.as_mut().expect("generated bodies are skinned");
    let mut blink = Vec::new();
    let mut looks: [Vec<ShapeDelta>; 4] = Default::default();
    let delta = |vertex, position| ShapeDelta {
        vertex,
        position,
        normal: [0.0; 3],
    };
    for (kind, (w, h, ahead)) in QUADS.into_iter().enumerate() {
        let first_index = mesh.indices.len() as u32;
        for (eye, bone) in EYES.into_iter().zip(bones) {
            let middle = [at[0] + eye[0], at[1] + eye[1], at[2] + ahead];
            // A white stays with the head, a pupil with its eye bone, whose rest is turned: its inverse undoes that too.
            let (node, inverse) = if kind == 0 {
                (head, unturned([-at[0], -at[1], -at[2]]))
            } else {
                let p: Vec3 = std::array::from_fn(|k| at[k] + eye[k]);
                (bone, quarter_back(p))
            };
            let joint = skin.joints.iter().position(|&j| j == node).unwrap_or_else(|| {
                skin.joints.push(node);
                skin.inverse_bind.push(inverse);
                skin.joints.len() - 1
            }) as u16;
            let first = mesh.positions.len() as u32;
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let vertex = mesh.positions.len() as u32;
                mesh.positions.push([middle[0] + x * w, middle[1] + y * h, middle[2]]);
                mesh.normals.push([0.0, 0.0, 1.0]);
                mesh.uv0.push([0.5 + 0.5 * x, 0.5 - 0.5 * y]);
                skin.vertex_joints.push([joint, 0, 0, 0]);
                skin.vertex_weights.push([1.0, 0.0, 0.0, 0.0]);
                // Down to the white's lower edge.
                blink.push(delta(vertex, [0.0, -(y * h + QUADS[0].1), 0.0]));
                if kind == 1 {
                    // Up, down, left, right: the avatar's left is +X.
                    let [x, y] = LOOK;
                    for (deltas, by) in looks.iter_mut().zip([[0.0, y], [0.0, -y], [x, 0.0], [-x, 0.0]]) {
                        deltas.push(delta(vertex, [by[0], by[1], 0.0]));
                    }
                }
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|k| first + k));
        }
        mesh.submeshes.push(Submesh {
            first_index,
            index_count: mesh.indices.len() as u32 - first_index,
            material: materials + kind as u32,
        });
    }
    let deltas = [blink].into_iter().chain(looks);
    (mesh.blend_shapes).extend(SHAPES.into_iter().zip(deltas).map(|(name, deltas)| BlendShape {
        name: name.into(),
        default_weight: 0.0,
        deltas,
    }));
}

/// The matrix that only moves by `by`.
fn unturned(by: Vec3) -> Mat4 {
    let [x, y, z] = by;
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, y, z, 1.0]
}

/// The inverse of a node at `p` that is turned a quarter about +X, column by column.
fn quarter_back([x, y, z]: Vec3) -> Mat4 {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, -x, -z, y, 1.0,
    ]
}

#[cfg(test)]
mod tests {
    use civbb_format::{Caps, validate};

    use super::*;
    use crate::{bloated, generate, lean};

    #[test]
    fn they_are_before_the_face() {
        for spec in [lean(), bloated()] {
            let mut a = generate(&spec);
            let old = a.meshes[0].positions.len();
            add(&mut a, false);
            validate(&a, &Caps::default(), |_| true).unwrap_or_else(|e| panic!("{e:?}"));
            let outfit = a.meshes.iter().find(|m| m.name == "Outfit_0").unwrap();
            let skin: Vec<Vec3> = (a.meshes[0].positions[..old].iter())
                .chain(&outfit.positions)
                .copied()
                .collect();
            let new = &a.meshes[0].positions[old..];
            assert_eq!(new.len(), 16);
            for side in [1.0, -1.0] {
                let eye: Vec<&Vec3> = new.iter().filter(|p| p[0] * side > 0.0).collect();
                assert_eq!(eye.len(), 8);
                for p in eye {
                    let around: Vec<&Vec3> = (skin.iter())
                        .filter(|s| (s[0] - p[0]).abs() < 0.05 && (s[1] - p[1]).abs() < 0.05)
                        .collect();
                    assert!(!around.is_empty());
                    assert!(around.iter().all(|s| s[2] < p[2]), "{p:?} is behind the skin");
                }
            }
        }
    }

    #[test]
    fn a_blink_shuts_them() {
        let mut a = generate(&lean());
        let old = a.meshes[0].positions.len();
        let indices = a.meshes[0].indices.len();
        add(&mut a, true);
        let mesh = &a.meshes[0];
        let posed = |shapes: &[&str]| {
            let mut at = mesh.positions.clone();
            for shape in shapes {
                let shape = mesh.blend_shapes.iter().find(|s| s.name == *shape).unwrap();
                for d in &shape.deltas {
                    let p = &mut at[d.vertex as usize];
                    *p = std::array::from_fn(|k| p[k] + d.position[k]);
                }
            }
            at
        };
        // All new triangles stand in one plane across Z.
        let area = |at: &[Vec3], t: &[u32]| {
            let [a, b, c] = [at[t[0] as usize], at[t[1] as usize], at[t[2] as usize]];
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        };
        let new = mesh.indices[indices..].as_chunks::<3>().0;
        assert_eq!(new.len(), 8);
        assert!(new.iter().all(|t| area(&mesh.positions, t) > 1e-5));
        for shapes in [&["Blink"][..], &["Blink", "LookUp"]] {
            let at = posed(shapes);
            assert!(new.iter().all(|t| area(&at, t).abs() < 1e-7), "{shapes:?}");
        }
        // The pupils are the last half: they go to the left and stay on their whites, which don't move.
        let at = posed(&["LookLeft"]);
        assert_eq!(at[..old + 8], mesh.positions[..old + 8]);
        for eye in 0..2 {
            let white = &at[old + 4 * eye..old + 4 * eye + 4];
            let pupil = old + 8 + 4 * eye..old + 8 + 4 * eye + 4;
            for k in pupil {
                assert!(at[k][0] > mesh.positions[k][0]);
                for axis in 0..2 {
                    let on = white.iter().map(|w| w[axis]);
                    assert!(at[k][axis] >= on.clone().fold(f32::MAX, f32::min));
                    assert!(at[k][axis] <= on.fold(f32::MIN, f32::max));
                }
            }
        }
    }
}
