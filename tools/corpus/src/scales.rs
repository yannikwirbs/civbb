//! Parts below mirrored and unevenly scaled nodes for a generated avatar, as creators build them (#253, ADR 0189).

use civbb_format::Document;
use civbb_format::animator::{Curve, Key, NodeProperty, Target};
use civbb_format::hierarchy::{Node, NodeIndex};
use civbb_format::math::{Quat, Transform, Vec3};
use civbb_format::mesh::{Mesh, Skin};

use crate::world::Part;

/// The name of the node whose Y scale the first prop's toggle animates: 0.5 while it is off, as at rest, 2 while it is on.
pub const ANIMATED: &str = "Plate";
const STILL: Quat = [0.0, 0.0, 0.0, 1.0];
/// 40 degrees about X, and 50 about Z.
const LEANING: Quat = [0.342_020_15, 0.0, 0.0, 0.939_692_6];
const TURNED: Quat = [0.0, 0.0, 0.422_618_27, 0.906_307_8];

/// Gives a generated avatar with a prop these parts on its chest, each a four-sided wedge unlike its mirror image, single-sided
/// and wound as glTF has them (the importer turns them into the format's winding, so go through [`crate::gltf`]):
/// a rigid fin and the same one mirrored by scale; a plate flattened below an unevenly scaled node, whose scale is animated;
/// a crest skinned to two bones that were stretched after binding; and a sash whose bone and mesh are both mirrored.
/// Returns the first mesh added.
pub fn add(avatar: &mut Document) -> usize {
    let nodes = &mut avatar.hierarchy.nodes;
    let chest = nodes.iter().position(|n| n.name == "Chest").expect("a chest") as NodeIndex;
    let mut node = |name: &str, parent: NodeIndex, translation: Vec3, rotation: Quat, scale: Vec3| {
        nodes.push(Node {
            name: name.into(),
            parent: Some(parent),
            rest: Transform {
                translation,
                rotation,
                scale,
            },
            active: true,
        });
        nodes.len() as NodeIndex - 1
    };
    let fins = [("Fin.L", 1.0), ("Fin.R", -1.0)]
        .map(|(name, side)| node(name, chest, [0.2 * side, 0.1, -0.15], TURNED, [side, 1.0, 1.0]));
    let plate = node(ANIMATED, chest, [0.25, -0.5, 0.2], LEANING, [1.2, 0.5, 1.0]);
    let plate = [plate, node("Plate.Face", plate, [0.0; 3], TURNED, [1.0, 1.0, 0.3])];
    let crest = node("Crest", chest, [0.0, 0.5, 0.0], LEANING, [1.0, 1.6, 0.6]);
    let tip = node("Crest.Tip", crest, [0.0, 0.2, 0.0], TURNED, [1.0; 3]);
    let crest_mesh = node("Crest.Mesh", chest, [0.0; 3], STILL, [1.0; 3]);
    let sash = node("Sash", chest, [-0.25, -0.5, 0.2], STILL, [-1.0, 1.0, 1.0]);
    let sash_bone = node("Sash.Bone", sash, [0.0; 3], LEANING, [1.0; 3]);
    let sash_mesh = node("Sash.Mesh", sash, [0.0; 3], STILL, [1.0; 3]);

    let first = avatar.meshes.len();
    let wedge = |name: &str, node: NodeIndex, material: u32| {
        let (o, x, y, z) = ([0.0; 3], [0.3, 0.0, 0.0], [0.0, 0.5, 0.0], [0.0, 0.0, 0.15]);
        let mut part = Part::default();
        [[o, x, z], [o, z, y], [o, y, x], [x, y, z]]
            .iter()
            .for_each(|f| part.face(f));
        let mesh = part.mesh(name, material);
        Mesh { node, ..mesh }
    };
    // Each vertex goes to the last joint as far as it is up the wedge, the joints bound `up` metres apart.
    let skinned = |mesh: Mesh, joints: Vec<NodeIndex>, up: f32| {
        let last = joints.len() as u16 - 1;
        let bind = |k: usize| {
            let mut m = [0.0; 16];
            (m[0], m[5], m[10], m[13], m[15]) = (1.0, 1.0, 1.0, -up * k as f32, 1.0);
            m
        };
        let height = |p: &Vec3| p[1] / 0.5;
        Mesh {
            skin: Some(Skin {
                inverse_bind: (0..joints.len()).map(bind).collect(),
                joints,
                vertex_joints: vec![[0, last, 0, 0]; mesh.positions.len()],
                vertex_weights: (mesh.positions.iter())
                    .map(|p| [1.0 - height(p), height(p), 0.0, 0.0])
                    .collect(),
            }),
            ..mesh
        }
    };
    avatar.meshes.extend([
        wedge("Fin.L", fins[0], 0),
        wedge("Fin.R", fins[1], 0),
        wedge("Plate.Face", plate[1], 1),
        skinned(wedge("Crest.Mesh", crest_mesh, 1), vec![crest, tip], 0.2),
        skinned(wedge("Sash.Mesh", sash_mesh, 0), vec![sash_bone], 0.0),
    ]);
    for (clip, value) in [("Prop_0_Off", 0.5), ("Prop_0_On", 2.0)] {
        let clip = avatar.clips.iter_mut().find(|c| c.name == clip).expect("a prop");
        clip.curves.push(Curve {
            target: Target::Node {
                node: plate[0],
                property: NodeProperty::Scale { component: 1 },
            },
            keys: vec![Key {
                time: 0.0,
                value,
                in_tangent: 0.0,
                out_tangent: 0.0,
            }],
        });
    }
    first
}
