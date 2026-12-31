//! Viewer helpers without a window (ADR 0024): placement matrices agree with `Pose::point`, the grid is centred,
//! the orbit camera keeps its distance, islands report blendshape weights, and KTX2 textures transcode to BC7 and
//! reject damaged input without panicking (ADR 0029).

use std::sync::Arc;

use civbb_client::view::{Drag, Orbit, Texels, grid, skin_matrices, transcode_ktx2};
use civbb_client::{Island, Model};
use civbb_core::Counters;
use civbb_core::math::{Pose, qnormalize, transform_point};
use civbb_format::Document;
use civbb_format::hierarchy::Node;
use civbb_format::math::{Mat4, Transform, Vec3};
use civbb_format::mesh::{Mesh, Skin};

#[test]
fn placement_matrix_matches_pose_point() {
    let pose = Pose {
        pos: [1.0, -2.0, 0.5],
        rot: qnormalize([0.2, -0.4, 0.1, 0.9]),
        scale: 1.5,
    };
    let m = pose.matrix();
    for p in [[0.0, 0.0, 0.0], [1.0, 2.0, 3.0], [-0.5, 0.25, 4.0]] {
        let want = pose.point(p);
        let got = transform_point(&m, p);
        for k in 0..3 {
            assert!((got[k] - want[k]).abs() < 1e-5, "{p:?}: {got:?} vs {want:?}");
        }
    }
    assert_eq!(&m[12..], [1.0, -2.0, 0.5, 1.0]);
}

/// The skinning matrix of `mesh` on a node with `scale` below the root.
fn on_scaled_node(mesh: Mesh, scale: Vec3) -> Mat4 {
    let node = |name: &str, parent, scale| Node {
        name: name.into(),
        parent,
        rest: Transform {
            scale,
            ..Transform::IDENTITY
        },
        active: true,
    };
    let mut a = Document::default();
    a.hierarchy.nodes = vec![node("Root", None, [1.0; 3]), node("Part", Some(0), scale)];
    let mut island = Island::new(Arc::new(Model::new(&a)), 1, true, Pose::IDENTITY);
    island.step(1.0 / 60.0, &mut Counters::default());
    let mut out = Vec::new();
    skin_matrices(&Mesh { node: 1, ..mesh }, &island, &mut out);
    out[0]
}

/// Scale -1 on one axis mirrors an accessory to the other side: its top stays on top (#253).
#[test]
fn every_axis_of_a_nodes_scale_counts() {
    for (scale, want) in [
        ([-1.0, 1.0, 1.0], [-1.0, 2.0, 3.0]),
        ([1.0, 1.0, -1.0], [1.0, 2.0, -3.0]),
        ([1.0, 1.0, 0.5], [1.0, 2.0, 1.5]),
        ([1.0, 0.0, 1.0], [1.0, 0.0, 3.0]),
        ([2.0; 3], [2.0, 4.0, 6.0]),
    ] {
        let m = on_scaled_node(Mesh::default(), scale);
        assert_eq!(transform_point(&m, [1.0, 2.0, 3.0]), want, "{scale:?}");
    }
}

/// A bone stretched before binding cancels against its inverse bind matrix: at rest the vertex is where the file has it.
#[test]
fn a_bone_stretched_before_binding_leaves_the_rest_pose_alone() {
    let mut inverse_bind = [0.0; 16];
    (inverse_bind[0], inverse_bind[5], inverse_bind[10], inverse_bind[15]) = (1.0, 1.0 / 1.2, 1.0, 1.0);
    let mesh = Mesh {
        skin: Some(Skin {
            joints: vec![1],
            inverse_bind: vec![inverse_bind],
            ..Skin::default()
        }),
        ..Mesh::default()
    };
    let p = transform_point(&on_scaled_node(mesh, [1.0, 1.2, 1.0]), [0.1, 1.0, 0.1]);
    assert!((p[1] - 1.0).abs() < 1e-6 && p[0] == 0.1 && p[2] == 0.1, "{p:?}");
}

#[test]
fn grid_is_square_and_centred_on_x() {
    let g = grid(5, 2.0);
    assert_eq!(
        g,
        [
            [-2.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [-2.0, 0.0, -2.0],
            [0.0, 0.0, -2.0]
        ]
    );
    assert_eq!(grid(1, 2.0), [[0.0; 3]]);
}

#[test]
fn orbit_keeps_distance_and_clamps_pitch() {
    let mut o = Orbit {
        target: [0.0, 1.0, 0.0],
        yaw: 0.0,
        pitch: 0.0,
        distance: 3.0,
    };
    assert_eq!(o.eye(), [0.0, 1.0, 3.0]);
    o.drag(Drag::Turn, 300.0, 10_000.0);
    assert_eq!(o.pitch, 1.5);
    let e = o.eye();
    let d = ((e[0]).powi(2) + (e[1] - 1.0).powi(2) + e[2].powi(2)).sqrt();
    assert!((d - 3.0).abs() < 1e-5);
    o.zoom(1.0);
    assert!((o.distance - 2.7).abs() < 1e-5);
}

#[test]
fn a_lifted_orbit_looks_higher_from_the_same_side() {
    let was = Orbit {
        target: [0.5, 1.0, 2.0],
        yaw: 0.7,
        pitch: 0.2,
        distance: 3.0,
    };
    let mut o = was;
    // Down with the mouse: what is looked at goes down in the picture, so the camera goes up.
    o.drag(Drag::Lift, 50.0, 100.0);
    assert!((o.target[1] - 1.45).abs() < 1e-5);
    assert_eq!([o.target[0], o.target[2]], [0.5, 2.0]);
    assert_eq!((o.yaw, o.pitch, o.distance), (was.yaw, was.pitch, was.distance));
    assert!((o.eye()[1] - was.eye()[1] - 0.45).abs() < 1e-5);
}

#[test]
fn shape_weights_are_defaults_without_an_animator_binding() {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    avatar.meshes[0].blend_shapes[0].default_weight = 0.25;
    let model = Arc::new(Model::new(&avatar));
    let mut island = Island::new(model, 0, true, Pose::IDENTITY);
    island.step(0.0, &mut Counters::default());
    let mut weights = Vec::new();
    island.shape_weights(&mut weights);
    assert_eq!(weights.len(), avatar.meshes.len());
    for (w, m) in weights.iter().zip(&avatar.meshes) {
        assert_eq!(w.len(), m.blend_shapes.len());
    }
    assert_eq!(weights[0][0], 0.25);
}

/// 16x8 KTX2 textures written by `civbb_pipeline::texture::encode_ktx2` (the fuzz seeds).
const KTX2: [&[u8]; 3] = [
    include_bytes!("data/etc1s.ktx2"),
    include_bytes!("data/uastc.ktx2"),
    include_bytes!("data/xuastc.ktx2"),
];

#[test]
fn ktx2_transcodes_every_level_to_bc7() {
    for bytes in KTX2 {
        let image = transcode_ktx2(bytes).unwrap();
        assert_eq!((image.width, image.height), (16, 8));
        let Texels::Bc7(levels) = image.texels else {
            panic!("BC7")
        };
        let sizes: Vec<usize> = levels.iter().map(Vec::len).collect();
        assert_eq!(sizes, [8 * 16, 2 * 16, 16, 16, 16], "4x2, 2x1 then single blocks");
    }
}

#[test]
fn damaged_ktx2_is_an_error_not_a_panic() {
    let mut s = 1u32;
    for bytes in KTX2 {
        for len in 0..bytes.len() {
            assert!(transcode_ktx2(&bytes[..len]).is_err() || len > 80, "truncated at {len}");
        }
        for _ in 0..20_000 {
            let mut b = bytes.to_vec();
            for _ in 0..3 {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let i = (s >> 8) as usize % b.len();
                b[i] ^= 1 << (s & 7);
            }
            let _ = transcode_ktx2(&b);
        }
        // Header byte ranges past the end (data format descriptor, key/values, supercompression global data):
        // `basisu` 0.1 adds the global data's offset unchecked (found by the fuzzer).
        for (at, width) in [(48, 4), (56, 4), (64, 8), (72, 8)] {
            let mut b = bytes.to_vec();
            b[at..at + width].fill(0xff);
            b[at] = 0xfe;
            assert!(transcode_ktx2(&b).is_err(), "range at {at}");
        }
        // Layer and face counts that overflow `basisu` 0.1's image count (XUASTC).
        for at in [28, 32, 36] {
            let mut b = bytes.to_vec();
            b[at..at + 4].fill(0xff);
            assert!(transcode_ktx2(&b).is_err(), "count at {at}");
        }
        // Key/value data whose end is not 4-byte aligned: `basisu` 0.1 underflows scanning it (fuzzer, #67).
        let mut b = bytes.to_vec();
        let length = u32::from_le_bytes(b[60..64].try_into().unwrap());
        b[60..64].copy_from_slice(&(length - 1).to_le_bytes());
        assert!(transcode_ktx2(&b).is_err(), "unaligned key/value length");
    }
}
