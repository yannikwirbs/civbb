//! Mesh merging (ADR 0027): meshes always visible together merge and same-material submeshes join, everything
//! else stays apart; merged avatars stay valid and show the same triangles, materials and shape weights in every
//! toggle state as before, on the corpus and on local avatars.

use crate::common::{same_look, valid};
use civbb_format::Document;
use civbb_format::animator::{Clip, Curve, Key, MeshProperty, NodeProperty, Target};
use civbb_format::face::{Face, ShapeBind};
use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::material::{AlphaMode, Material, MaterialField, MaterialModel, Unlit};
use civbb_format::math::{Mat4, Quat, Transform, Vec3};
use civbb_format::mesh::{BlendShape, FirstPerson, Mesh, ShapeDelta, Skin, Submesh};
use civbb_format::{Avatar, Role};
use civbb_pipeline::gltf_import::{Limits, dir_resolver, import};
use civbb_pipeline::{Merged, merge, prune};

const IDENTITY: Mat4 = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// Root; Hips (a joint); Toggle (animated) with ShirtA (skinned, shape `Lift`) and ShirtB (rigid, shape `Fold`,
/// animated); Body (skinned, `Smile`, face-bound); Hat (rigid, also `Smile`); Glow (animated material); Veil
/// (blended); Hidden (inactive, never animated); Visor (third person only). Every mesh draws material 0 twice
/// except Veil.
fn avatar() -> Document {
    let node = |name: &str, parent: Option<u32>, translation: Vec3, rotation: Quat, active: bool| Node {
        name: name.into(),
        parent,
        rest: Transform {
            translation,
            rotation,
            scale: [1.0; 3],
        },
        active,
    };
    let still = [0.0, 0.0, 0.0, 1.0];
    let turned = [0.0, 0.382_683_43, 0.0, 0.923_879_5];
    let mesh = |name: &str, node: u32, skinned: bool, shape: Option<&str>, material: u32| Mesh {
        name: name.into(),
        node,
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.5], [1.0, 1.0, 0.5]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        skin: skinned.then(|| Skin {
            joints: vec![1],
            inverse_bind: vec![IDENTITY],
            vertex_joints: vec![[0; 4]; 4],
            vertex_weights: vec![[1.0, 0.0, 0.0, 0.0]; 4],
        }),
        indices: vec![0, 1, 2, 2, 1, 3],
        submeshes: vec![
            Submesh {
                first_index: 0,
                index_count: 3,
                material,
            },
            Submesh {
                first_index: 3,
                index_count: 3,
                material,
            },
        ],
        blend_shapes: shape
            .into_iter()
            .map(|s| BlendShape {
                name: s.into(),
                default_weight: 0.5,
                deltas: vec![ShapeDelta {
                    vertex: 3,
                    position: [0.0, 0.0, 0.25],
                    normal: [0.0; 3],
                }],
            })
            .collect(),
        ..Mesh::default()
    };
    let material = |alpha| Material {
        name: String::new(),
        model: MaterialModel::Unlit(Unlit {
            color: [1.0; 4],
            color_tex: None,
        }),
        alpha,
        double_sided: false,
        order: 0,
    };
    let curve = |target| Curve {
        target,
        keys: vec![Key {
            time: 0.0,
            value: 1.0,
            in_tangent: 0.0,
            out_tangent: 0.0,
        }],
    };
    let mut visor = mesh("Visor", 10, false, None, 0);
    visor.first_person = FirstPerson::ThirdPersonOnly;
    Document {
        hierarchy: Hierarchy {
            nodes: vec![
                node("Root", None, [0.0; 3], still, true),
                node("Hips", Some(0), [0.0, 1.0, 0.0], turned, true),
                node("Toggle", Some(0), [0.0; 3], still, true),
                node("ShirtA", Some(2), [0.0; 3], still, true),
                node("ShirtB", Some(2), [0.3, 0.2, 0.1], turned, true),
                node("Body", Some(0), [0.0; 3], still, true),
                node("Hat", Some(1), [0.0, 0.5, 0.0], turned, true),
                node("Glow", Some(0), [0.0; 3], still, true),
                node("Veil", Some(0), [0.0; 3], still, true),
                node("Hidden", Some(0), [0.0; 3], still, false),
                node("Visor", Some(0), [0.0; 3], still, true),
            ],
        },
        meshes: vec![
            mesh("ShirtA", 3, true, Some("Lift"), 0),
            mesh("ShirtB", 4, false, Some("Fold"), 0),
            mesh("Body", 5, true, Some("Smile"), 0),
            mesh("Hat", 6, false, Some("Smile"), 0),
            mesh("Glow", 7, false, None, 0),
            mesh("Veil", 8, false, None, 1),
            mesh("Hidden", 9, false, None, 0),
            visor,
        ],
        materials: vec![
            material(AlphaMode::Opaque),
            material(AlphaMode::Blend { writes_depth: false }),
        ],
        role: Role::Avatar(Avatar {
            face: Some(Face {
                blink: vec![ShapeBind {
                    mesh: 1,
                    shape: 0,
                    weight: 1.0,
                }],
                ..Face::default()
            }),
            ..Default::default()
        }),
        clips: vec![Clip {
            name: "c".into(),
            length: 1.0,
            looping: false,
            root: None,
            reference_time: 0.0,
            curves: vec![
                curve(Target::Node {
                    node: 2,
                    property: NodeProperty::Active,
                }),
                curve(Target::Mesh {
                    mesh: 1,
                    property: MeshProperty::Weight { shape: 0 },
                }),
                curve(Target::Mesh {
                    mesh: 4,
                    property: MeshProperty::Material {
                        field: MaterialField::BaseColor,
                        component: 0,
                        srgb: true,
                    },
                }),
            ],
        }],
        ..Document::default()
    }
}

#[test]
fn merges_meshes_that_show_together_and_keeps_the_rest_apart() {
    let mut a = avatar();
    valid(&a);
    let before = a.clone();
    let merged = merge(&mut a);
    valid(&a);
    // ShirtB joins ShirtA (same toggle), their four material-0 submeshes become one; Body, Hat and Visor each join
    // nothing but lose a submesh; Glow (animated material), Veil (blended) and Hidden (never shown) are untouched.
    assert_eq!(
        merged,
        Merged {
            meshes: 1,
            submeshes: 6
        }
    );
    let names: Vec<_> = a.meshes.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["ShirtA", "Body", "Hat", "Glow", "Veil", "Hidden", "Visor"]);
    let shirt = &a.meshes[0];
    assert_eq!((shirt.node, shirt.positions.len(), shirt.indices.len()), (3, 8, 12));
    assert_eq!(
        shirt.submeshes,
        [Submesh {
            first_index: 0,
            index_count: 12,
            material: 0
        }]
    );
    // The rigid shirt is skinned to its own node with an identity inverse bind.
    let skin = shirt.skin.as_ref().unwrap();
    assert_eq!(skin.joints, [1, 4]);
    assert_eq!(skin.inverse_bind, [IDENTITY; 2]);
    assert_eq!(skin.vertex_joints[4..], [[1; 4]; 4]);
    let shapes: Vec<_> = shirt
        .blend_shapes
        .iter()
        .map(|s| (s.name.as_str(), s.deltas[0].vertex))
        .collect();
    assert_eq!(shapes, [("Lift", 3), ("Fold", 7)]);
    // Targets follow their meshes and shapes (ADR 0089): Fold into the merged shirt, Glow's material to its new index.
    let targets: Vec<_> = a.clips[0].curves.iter().map(|c| c.target.clone()).collect();
    assert_eq!(
        targets,
        [
            before.clips[0].curves[0].target.clone(),
            Target::Mesh {
                mesh: 0,
                property: MeshProperty::Weight { shape: 1 }
            },
            Target::Mesh {
                mesh: 3,
                property: MeshProperty::Material {
                    field: MaterialField::BaseColor,
                    component: 0,
                    srgb: true,
                }
            },
        ]
    );
    assert_eq!(a.meshes[3..6], before.meshes[4..7]);
    assert_eq!(a.avatar().and_then(|r| r.face.as_ref()).unwrap().blink[0].mesh, 0);
    assert_eq!(a.avatar().and_then(|r| r.face.as_ref()).unwrap().blink[0].shape, 1);
    let bound = |a: &Document| civbb_anim::bind(a).unbound.len();
    assert_eq!(bound(&a), bound(&before));
    same_look(&before, &a, "hand-built");

    // A second pass finds nothing.
    assert_eq!(merge(&mut a), Merged::default());
}

#[test]
fn corpus_avatars_look_the_same() {
    for spec in [civbb_corpus::lean(), civbb_corpus::bloated()] {
        let mut a = civbb_corpus::generate(&spec);
        prune(&mut a);
        let before = a.clone();
        let merged = merge(&mut a);
        valid(&a);
        eprintln!("{}: {merged:?}", spec.name);
        same_look(&before, &a, &spec.name);
    }
}

/// Builds every local avatar in `corpus/local/glb/` and `corpus/local/vrm/` (gitignored) as `civbb build` does
/// and checks it looks the same before and after merging. Skips what is absent.
#[test]
fn local_avatars_look_the_same() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/local");
    for sub in ["glb", "vrm"] {
        let Ok(entries) = std::fs::read_dir(root.join(sub)) else {
            eprintln!("skipped: corpus/local/{sub} not present");
            continue;
        };
        for f in entries.flatten().map(|e| e.path()) {
            if !f.extension().is_some_and(|x| x == "glb" || x == "vrm") {
                continue;
            }
            let bytes = std::fs::read(&f).unwrap();
            let resolve = dir_resolver(f.parent().unwrap(), Limits::default().bytes);
            let mut a = import(&bytes, &Limits::default(), resolve).unwrap().avatar;
            prune(&mut a);
            let before = a.clone();
            let merged = merge(&mut a);
            valid(&a);
            let name = f.file_name().unwrap().to_string_lossy();
            eprintln!("{name}: {merged:?}");
            same_look(&before, &a, &name);
        }
    }
}
