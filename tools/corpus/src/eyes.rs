//! Eyes for a generated avatar: eye bones, lids that blink and an eye look by bones or by shapes, as VRM and legacy avatars
//! have them.

use civbb_format::Document;
use civbb_format::face::{EyeDriver, EyeLook, RangeMap, ShapeBind};
use civbb_format::hierarchy::{BoneNode, HumanBone, Node, NodeIndex};
use civbb_format::math::Transform;
use civbb_format::mesh::{BlendShape, ShapeDelta};

/// The first mesh's shapes [`add`] appends, in this order.
pub const SHAPES: [&str; 5] = ["Blink", "LookUp", "LookDown", "LookLeft", "LookRight"];

/// Gives a generated avatar eye bones (at rest a quarter turn off the head's axes, as Blender's bones are), the shapes
/// [`SHAPES`] on its first mesh, blink binds, and an eye look that moves the shapes or, without `by_shapes`, the bones.
/// Every direction is full at 30 degrees: 10 inwards, 20 outwards, 12 down and 8 up for bones, weight 1 for shapes.
/// Returns the left and right eye's node.
pub fn add(avatar: &mut Document, by_shapes: bool) -> [NodeIndex; 2] {
    let first = avatar.hierarchy.nodes.len() as NodeIndex;
    let shape = avatar.meshes[0].blend_shapes.len() as u32;
    avatar.meshes[0].blend_shapes.extend(SHAPES.map(|name| BlendShape {
        name: name.into(),
        default_weight: 0.0,
        deltas: vec![ShapeDelta {
            vertex: 0,
            position: [0.0, 0.001, 0.0],
            normal: [0.0; 3],
        }],
    }));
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
    (avatar.hierarchy.nodes).extend([("Eye.L", 0.03), ("Eye.R", -0.03)].map(|(name, x)| Node {
        name: name.into(),
        parent: Some(head),
        rest: Transform {
            translation: [x, 0.06, 0.08],
            rotation: [half, 0.0, 0.0, half],
            ..Transform::IDENTITY
        },
        active: true,
    }));
    [first, first + 1]
}
