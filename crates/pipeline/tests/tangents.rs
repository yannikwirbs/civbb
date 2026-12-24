//! Tangents the importer makes for normal-mapped triangles without them (ADR 0186): their direction and handedness,
//! split vertices with everything that belongs to them, file tangents kept, and hostile triangles.

use base64::Engine;
use civbb_format::Document;
use civbb_format::mesh::Mesh;
use civbb_pipeline::gltf_import::{ImportError, Limits, import};
use civbb_pipeline::merge;
use serde_json::{Value, json};

const NONE: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Builds a glTF with float and u16 vertex streams.
#[derive(Default)]
struct Builder {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Builder {
    fn accessor(&mut self, bytes: Vec<u8>, kind: u32, ty: &str, count: usize) -> usize {
        self.views
            .push(json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len()}));
        self.bin.extend(bytes);
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        self.accessors.push(
            json!({"bufferView": self.views.len() - 1, "componentType": kind, "count": count, "type": ty,
            "min": [-1e30, -1e30, -1e30], "max": [1e30, 1e30, 1e30]}),
        );
        self.accessors.len() - 1
    }

    fn floats<const N: usize>(&mut self, v: &[[f32; N]]) -> usize {
        let bytes = v.as_flattened().iter().flat_map(|x| x.to_le_bytes()).collect();
        self.accessor(bytes, 5126, &format!("VEC{N}"), v.len())
    }

    fn indices(&mut self, v: &[u32]) -> usize {
        self.accessor(
            v.iter().flat_map(|x| x.to_le_bytes()).collect(),
            5125,
            "SCALAR",
            v.len(),
        )
    }

    fn joints(&mut self, v: &[[u16; 4]]) -> usize {
        let bytes = v.as_flattened().iter().flat_map(|x| x.to_le_bytes()).collect();
        self.accessor(bytes, 5123, "VEC4", v.len())
    }

    /// One node per mesh; the first is skinned when it has weights. Material 0 has a normal map, material 1 none.
    fn import(self, meshes: Value, limits: &Limits) -> Result<Document, ImportError> {
        let uri = |b: &[u8]| {
            let b = base64::engine::general_purpose::STANDARD.encode(b);
            format!("data:application/octet-stream;base64,{b}")
        };
        let count = meshes.as_array().unwrap().len();
        let mut nodes: Vec<Value> = (0..count)
            .map(|i| json!({"name": format!("n{i}"), "mesh": i}))
            .collect();
        if !meshes[0]["primitives"][0]["attributes"]["JOINTS_0"].is_null() {
            nodes[0]["skin"] = json!(0);
        }
        nodes.push(json!({"name": "root", "children": (0..count).collect::<Vec<_>>()}));
        let doc = json!({
            "asset": {"version": "2.0"},
            "scenes": [{"nodes": [count]}],
            "nodes": nodes,
            "skins": [{"joints": [0, count]}],
            "meshes": meshes,
            "materials": [{"name": "mapped", "normalTexture": {"index": 0}}, {"name": "plain"}],
            "images": [{"uri": uri(b"\x89PNG\r\n\x1a\n\0\0\0\0")}],
            "textures": [{"source": 0}],
            "buffers": [{"byteLength": self.bin.len(), "uri": uri(&self.bin)}],
            "bufferViews": self.views,
            "accessors": self.accessors,
        });
        import(&serde_json::to_vec(&doc).unwrap(), limits, |_| None).map(|i| i.avatar)
    }
}

/// Two quads side by side facing +Z that share the vertices of the middle edge (1 and 2); U grows away from the edge on
/// both, as on a mirrored sleeve, and V down.
const POSITIONS: [[f32; 3]; 6] = [
    [-1.0, 0.0, 0.0],
    [0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, 0.0, 0.0],
    [1.0, 1.0, 0.0],
];
const UVS: [[f32; 2]; 6] = [[1.0, 1.0], [0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [1.0, 0.0]];
const INDICES: [u32; 12] = [0, 1, 2, 0, 2, 3, 1, 4, 5, 1, 5, 2];

/// The tangents of a mesh's corners.
fn corners(m: &Mesh) -> Vec<[f32; 4]> {
    m.indices.iter().map(|&i| m.tangents[i as usize]).collect()
}

#[test]
fn a_mirrored_uv_splits_the_vertices_with_everything_they_have() {
    let mut b = Builder::default();
    let positions = b.floats(&POSITIONS);
    let normals = b.floats(&[[0.0, 0.0, 1.0]; 6]);
    let uv = b.floats(&UVS);
    let second = b.floats(&std::array::from_fn::<_, 6, _>(|i| [i as f32, 0.0]));
    let weights = b.floats(&std::array::from_fn::<_, 6, _>(|i| {
        [1.0 - i as f32 / 8.0, i as f32 / 8.0, 0.0, 0.0]
    }));
    let joints = b.joints(&std::array::from_fn::<_, 6, _>(|i| [0, (i % 2) as u16, 0, 0]));
    // One shape moves vertex 1 of the edge and vertex 4, the other vertex 2.
    let moved =
        |v: &[usize]| std::array::from_fn::<_, 6, _>(|i| [0.0, 0.0, f32::from(v.contains(&i)) * (i + 1) as f32]);
    let shapes = [b.floats(&moved(&[1, 4])), b.floats(&moved(&[2]))];
    let indices = b.indices(&INDICES);
    let a = b
        .import(
            json!([{"primitives": [{
                "attributes": {"POSITION": positions, "NORMAL": normals, "TEXCOORD_0": uv, "TEXCOORD_1": second,
                    "JOINTS_0": joints, "WEIGHTS_0": weights},
                "indices": indices, "material": 0, "targets": [{"POSITION": shapes[0]}, {"POSITION": shapes[1]}],
            }]}]),
            &Limits::default(),
        )
        .unwrap();
    let m = &a.meshes[0];
    // U grows towards -X on the left and +X on the right; +Y is up the image on both, so the hands differ.
    let (left, right) = ([-1.0, 0.0, 0.0, -1.0], [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(corners(m), [[left; 6], [right; 6]].concat());
    assert_eq!(m.positions.len(), 8, "the edge's two vertices are split");
    let s = m.skin.as_ref().expect("a skin");
    for (&was, &now) in INDICES.iter().zip(&m.indices) {
        let (was, now) = (was as usize, now as usize);
        assert_eq!((m.positions[now], m.normals[now]), (POSITIONS[was], [0.0, 0.0, 1.0]));
        assert_eq!((m.uv0[now], m.uv1[now]), (UVS[was], [was as f32, 0.0]));
        assert_eq!(s.vertex_joints[now], [0, (was % 2) as u16, 0, 0]);
        assert_eq!(s.vertex_weights[now][1], was as f32 / 8.0);
        for (shape, which) in m.blend_shapes.iter().zip([&[1, 4][..], &[2]]) {
            let z: Vec<f32> = (shape.deltas.iter().filter(|d| d.vertex as usize == now))
                .map(|d| d.position[2])
                .collect();
            let want: &[f32] = if which.contains(&was) { &[(was + 1) as f32] } else { &[] };
            assert_eq!(z, want, "shape {} of vertex {was}", shape.name);
        }
    }
    let ordered = |s: &civbb_format::mesh::BlendShape| s.deltas.is_sorted_by_key(|d| d.vertex);
    assert!(
        m.blend_shapes.iter().all(ordered),
        "the levels of detail cut deltas by vertex"
    );
}

/// Only mapped primitives without tangents get them; the others keep theirs, or a value the shader takes as none. A mesh
/// without a normal map stays without the stream, and merging with one that has it keeps both as they are.
#[test]
fn only_mapped_vertices_without_tangents_get_them() {
    let mut b = Builder::default();
    let uv = b.floats(&UVS);
    let normals = b.floats(&[[0.0, 0.0, 1.0]; 6]);
    // Own positions per primitive, or they would share their vertices.
    let positions: [usize; 4] = std::array::from_fn(|_| b.floats(&POSITIONS));
    let given = b.floats(&[[0.0, 1.0, 0.0, 1.0]; 6]);
    let indices = b.indices(&INDICES);
    let primitive = |i: usize, material: u32| {
        json!({"attributes": {"POSITION": positions[i], "NORMAL": normals, "TEXCOORD_0": uv}, "indices": indices,
            "material": material})
    };
    let mut with_tangents = primitive(0, 0);
    with_tangents["attributes"]["TANGENT"] = json!(given);
    let meshes = json!([
        {"primitives": [with_tangents, primitive(1, 1), primitive(2, 0)]},
        {"primitives": [primitive(3, 1)]},
    ]);
    let mut a = b.import(meshes, &Limits::default()).unwrap();
    let c = corners(&a.meshes[0]);
    assert_eq!(c[..12], [[0.0, 1.0, 0.0, 1.0]; 12], "the file's");
    assert_eq!(c[12..24], [NONE; 12], "no normal map");
    assert_eq!((c[24], c[35]), ([-1.0, 0.0, 0.0, -1.0], [1.0, 0.0, 0.0, 1.0]));
    assert!(a.meshes[1].tangents.is_empty());

    assert_eq!(merge(&mut a).meshes, 1);
    // Merging also joins the submeshes of a material: mapped ones first, then the plain ones of both meshes.
    let merged = corners(&a.meshes[0]);
    assert_eq!(merged[..12], c[..12]);
    assert_eq!(merged[12..24], c[24..]);
    assert_eq!(merged[24..], [NONE; 24]);
}

/// Triangles that say no direction, numbers that overflow or are none, and fans and heaps that would take MikkTSpace
/// for ever or overflow its stack.
#[test]
fn hostile_triangles_give_finite_tangents_in_bounded_time() {
    let up = [0.0, 0.0, 1.0];
    let mapped = |positions: &[[f32; 3]], normals: &[[f32; 3]], uvs: &[[f32; 2]], indices: &[u32], limits: &Limits| {
        let mut b = Builder::default();
        let (p, n, t) = (b.floats(positions), b.floats(normals), b.floats(uvs));
        let i = b.indices(indices);
        let attributes = json!({"POSITION": p, "NORMAL": n, "TEXCOORD_0": t});
        let meshes = json!([{"primitives": [{"attributes": attributes, "indices": i, "material": 0}]}]);
        b.import(meshes, limits)
    };
    let import = |p: &[[f32; 3]], n: &[[f32; 3]], t: &[[f32; 2]], i: &[u32]| {
        let m = mapped(p, n, t, i, &Limits::default()).unwrap().meshes.remove(0);
        for t in &m.tangents {
            let length = t[..3].iter().map(|x| x * x).sum::<f32>();
            assert!(*t == NONE || (length - 1.0).abs() < 1e-3, "{t:?}");
        }
        m
    };
    let quad = [0, 1, 2, 0, 2, 3];
    let normals = [up; 4];
    for (what, uv) in [
        ("one point", [[0.5, 0.5]; 4]),
        ("a line", [[0.0, 0.0], [0.5, 0.5], [1.0, 1.0], [2.0, 2.0]]),
        (
            "not numbers",
            [[f32::NAN, 0.0], [f32::INFINITY, 0.0], [0.0, f32::NAN], [0.0, 0.0]],
        ),
    ] {
        let m = import(&POSITIONS[..4], &normals, &uv, &quad);
        assert_eq!(m.tangents, [NONE; 4], "a UV of {what}");
        assert_eq!(m.indices, quad);
    }
    let uv = &UVS[..4];
    import(
        &POSITIONS[..4].iter().map(|p| p.map(|x| x * 1e30)).collect::<Vec<_>>(),
        &normals,
        uv,
        &quad,
    );
    import(&POSITIONS[..4], &[[0.0; 3]; 4], uv, &quad);
    import(&POSITIONS[..4], &[[1e30, 0.0, 0.0]; 4], uv, &quad);
    import(&[[1.0; 3]; 4], &normals, uv, &quad);

    // One good triangle with a heap of triangles without area at one of its vertices, and a fan around one vertex.
    let n = 100_000;
    let heap: Vec<u32> = [0, 1, 2].into_iter().chain((0..n).flat_map(|_| [0, 0, 1])).collect();
    assert_ne!(import(&POSITIONS[..4], &normals, uv, &heap).tangents[2], NONE);
    let fan = |n: u32| {
        let ring = (0..n).map(|i| (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos());
        let positions: Vec<_> = ring.map(|(s, c)| [s, c, 0.0]).chain([[0.0; 3]]).collect();
        let uvs: Vec<_> = positions.iter().map(|p| [p[0], -p[1]]).collect();
        let indices: Vec<u32> = (0..n).flat_map(|i| [n, (i + 1) % n, i]).collect();
        import(&positions, &vec![up; positions.len()], &uvs, &indices).tangents[n as usize]
    };
    fan(n);
    let [x, y, z, w] = fan(500);
    assert!(
        x > 0.9999 && y.abs() < 1e-3 && z == 0.0 && w == 1.0,
        "{:?}",
        [x, y, z, w]
    );

    // A split counts against the caps.
    let mut limits = Limits::default();
    limits.caps.vertices = 7;
    let e = mapped(&POSITIONS, &[up; 6], &UVS, &INDICES, &limits).expect_err("two more than its six");
    assert!(e.to_string().contains("vertex cap"), "{e}");
}
