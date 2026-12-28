//! Mirrored and unevenly scaled nodes (#253, ADR 0189): vertices, normals, winding and handedness as Unity has them
//! (recorded by `tools/unity-truth/Assets/Editor/Scales.cs`), a generated avatar full of such parts drawn like one whose
//! vertices are where they belong, and the same after every compiler stage.

use crate::common::{same_look, valid};
use base64::Engine;
use civbb_client::parity::{self, Reference, Side, placed};
use civbb_client::view::{decode_textures, skin_matrices};
use civbb_client::{Island, Model, frame};
use civbb_core::math::{
    Pose, add, cross, dot, length, normalize, scale, sub, transform_point, world_matrices, world_poses,
};
use civbb_format::cost::{Light, Parity};
use civbb_format::math::{Mat4, Vec3};
use civbb_format::package::Platform;
use civbb_format::{Document, Package, ReadLimits, SigningKey};
use civbb_pipeline::{Imported, Limits, collapse, compile, import, lod, merge, prune};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Recording {
    mesh_normal: Vec3,
    mesh_tangent: [f32; 4],
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    nodes: [Value; 2],
    skin: Option<Skinned>,
    world: Mat4,
    normal: Vec3,
    tangent: Vec3,
    /// 1 where the triangles are drawn as they are wound, -1 where the other way round.
    front: f32,
    handedness: f32,
}

#[derive(Deserialize)]
struct Skinned {
    renderer: Vec3,
    root: bool,
}

/// The island of `a` after a frame.
fn shown(a: &Document) -> Island {
    let mut island = Island::new(std::sync::Arc::new(Model::new(a)), 1, true, Pose::IDENTITY);
    frame::step(std::slice::from_mut(&mut island), |_, _| true, 1.0 / 60.0);
    island
}

/// `v` turned and scaled by `m`, without its translation.
fn along(m: &Mat4, v: Vec3) -> Vec3 {
    sub(transform_point(m, v), transform_point(m, [0.0; 3]))
}

const QUAD: [Vec3; 4] = [[-1.0, -1.0, 0.0], [-1.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, -1.0, 0.0]];

/// Every recorded case as a glTF file: the quad of the recording, one half of it with its normal from a blendshape.
fn recorded() -> (Recording, Vec<u8>) {
    let r: Recording = serde_json::from_str(include_str!("unity/scales.json")).unwrap();
    let away = [0.0, 0.0, -1.0];
    let (n, d) = (r.mesh_normal, sub(r.mesh_normal, away));
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut view = |bytes: Vec<u8>| {
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()}));
        bin.extend(bytes);
    };
    let floats = |v: &[f32]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
    view(floats(QUAD.as_flattened()));
    view(floats([n, n, away, away].as_flattened()));
    view(floats([r.mesh_tangent; 4].as_flattened()));
    view(floats([[0.0; 3], [0.0; 3], d, d].as_flattened()));
    view(floats(&[1.0, 0.0, 0.0, 0.0].repeat(4)));
    view(vec![0; 16]);
    view([0u32, 1, 2, 0, 2, 3].iter().flat_map(|x| x.to_le_bytes()).collect());
    let accessor = |v: usize, kind: u32, ty: &str, count: usize| json!({"bufferView": v, "componentType": kind, "type": ty, "count": count, "min": [-1.0, -1.0, 0.0], "max": [1.0, 1.0, 0.0]});
    let mesh = |skinned: bool| {
        let mut attributes = json!({"POSITION": 0, "NORMAL": 1, "TANGENT": 2});
        if skinned {
            (attributes["WEIGHTS_0"], attributes["JOINTS_0"]) = (json!(4), json!(5));
        }
        json!({"weights": [1.0], "primitives": [{"attributes": attributes, "indices": 6, "targets": [{"NORMAL": 3}]}]})
    };
    let (mut nodes, mut skins, mut top) = (Vec::new(), Vec::new(), Vec::new());
    for c in &r.cases {
        let [mut outer, mut inner] = c.nodes.clone();
        let at = nodes.len();
        (outer["children"], outer["name"]) = (json!([at + 1]), json!(format!("{} outer", c.name)));
        inner["name"] = json!(c.name);
        top.push(at);
        if let Some(s) = &c.skin {
            top.push(at + 2);
            let mut skin = json!({"joints": [at + 1]});
            if s.root {
                skin["skeleton"] = json!(at + 1);
            }
            nodes.extend([
                outer,
                inner,
                json!({"name": format!("{} mesh", c.name), "scale": s.renderer, "mesh": 1, "skin": skins.len()}),
            ]);
            skins.push(skin);
        } else {
            inner["mesh"] = json!(0);
            nodes.extend([outer, inner]);
        }
    }
    let uri = base64::engine::general_purpose::STANDARD.encode(&bin);
    let doc = json!({
        "asset": {"version": "2.0"}, "scenes": [{"nodes": top}], "nodes": nodes, "skins": skins,
        "meshes": [mesh(false), mesh(true)],
        "accessors": [accessor(0, 5126, "VEC3", 4), accessor(1, 5126, "VEC3", 4), accessor(2, 5126, "VEC4", 4),
            accessor(3, 5126, "VEC3", 4), accessor(4, 5126, "VEC4", 4), accessor(5, 5121, "VEC4", 4),
            accessor(6, 5125, "SCALAR", 6)],
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len(), "uri": format!("data:application/octet-stream;base64,{uri}")}],
    });
    (r, serde_json::to_vec(&doc).unwrap())
}

#[test]
fn scaled_nodes_draw_their_meshes_as_unity_does() {
    let (r, file) = recorded();
    let a = import(&file, &Limits::default(), |_| None).unwrap().avatar;
    let island = shown(&a);
    let positions = placed(&a, &island);
    let close = |a: Vec3, b: Vec3| length(sub(a, b)) < 2e-5;
    for c in &r.cases {
        let inner = a.hierarchy.nodes.iter().position(|n| n.name == c.name).unwrap() as u32;
        let node = if c.skin.is_some() { inner + 1 } else { inner };
        let name = &a.hierarchy.nodes[node as usize].name;
        let i = a
            .meshes
            .iter()
            .position(|m| m.node == node)
            .unwrap_or_else(|| panic!("no mesh on {name}"));
        let m = &a.meshes[i];
        let mut joints = Vec::new();
        skin_matrices(m, &island, &mut joints);
        for v in 0..4 {
            let want = transform_point(&c.world, QUAD[v]);
            assert!(
                close(positions[i][v], want),
                "{name}: {:?} for {want:?}",
                positions[i][v]
            );
            // As `skin.slang` does it.
            let shape = m.blend_shapes[0].deltas.iter().find(|d| d.vertex == v as u32);
            let n = add(m.normals[v], shape.map_or([0.0; 3], |d| d.normal));
            let n = normalize(along(&joints[0], n));
            assert!(close(n, c.normal), "{name}: normal {n:?} for {:?}", c.normal);
            let t = normalize(along(&joints[0], [0, 1, 2].map(|k| m.tangents[v][k])));
            assert!(close(t, c.tangent), "{name}: tangent {t:?} for {:?}", c.tangent);
            assert_eq!(m.tangents[v][3], c.handedness, "{name}");
        }
        let wound = if c.front > 0.0 {
            [0, 1, 2, 0, 2, 3]
        } else {
            [0, 2, 1, 0, 3, 2]
        };
        assert_eq!(m.indices, wound, "{name}");
    }
    let mirrored = r.cases.iter().filter(|c| c.front < 0.0).count();
    assert_eq!((r.cases.len(), mirrored), (18, 7));
}

/// The lean avatar with scaled parts as its file has it, imported, and the first of the parts' meshes.
fn scaled() -> (Document, Document, usize) {
    let mut source = civbb_corpus::generate(&civbb_corpus::lean());
    let first = civbb_corpus::scales::add(&mut source);
    let file = civbb_corpus::gltf::to_source_glb(&source);
    let a = import(&file, &Limits::default(), |_| None).unwrap().avatar;
    valid(&a);
    (source, a, first)
}

/// `source`'s parts from mesh `first` on as rigid meshes on unscaled nodes, their vertices where the scales put them.
fn flattened(source: &Document, first: usize) -> Document {
    let mut a = source.clone();
    let nodes = &source.hierarchy.nodes;
    let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
    let rest: Vec<_> = nodes.iter().map(|n| n.rest).collect();
    let world = world_matrices(&parents, Pose::IDENTITY, &rest);
    let chest = nodes.iter().position(|n| n.name == "Chest").unwrap();
    let at = world_poses(&parents, Pose::IDENTITY, &rest)[chest].pos;
    let side = |m: &Mat4| {
        let [x, y, z] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|e| along(m, e));
        ([cross(y, z), cross(z, x), cross(x, y)], dot(cross(x, y), z).signum())
    };
    for m in &mut a.meshes[first..] {
        let own = world[m.node as usize];
        let (inverse, sign) = side(&own);
        let skin = m.skin.take();
        for v in 0..m.positions.len() {
            let (p, n) = (m.positions[v], m.normals[v]);
            (m.positions[v], m.normals[v]) = match &skin {
                Some(s) => (0..4).fold(([0.0; 3], [0.0; 3]), |(sp, sn), k| {
                    let (j, w) = (s.vertex_joints[v][k] as usize, s.vertex_weights[v][k]);
                    let bone = &world[s.joints[j] as usize];
                    let p = transform_point(bone, transform_point(&s.inverse_bind[j], p));
                    (add(sp, scale(p, w)), add(sn, scale(along(bone, n), w)))
                }),
                // The inverse transpose.
                None => {
                    let n = (0..3).fold([0.0; 3], |sum, k| add(sum, scale(inverse[k], n[k] * sign)));
                    (transform_point(&own, p), n)
                }
            };
            (m.positions[v], m.normals[v]) = (sub(m.positions[v], at), normalize(m.normals[v]));
        }
        if sign < 0.0 {
            m.indices.as_chunks_mut::<3>().0.iter_mut().for_each(|t| t.swap(0, 1));
        }
        let mut node = nodes[m.node as usize].clone();
        (node.parent, node.rest) = (Some(chest as u32), civbb_format::math::Transform::IDENTITY);
        node.name += " flat";
        m.node = a.hierarchy.nodes.len() as u32;
        a.hierarchy.nodes.push(node);
    }
    a
}

/// Parity of `test` against `reference`; `None` without a device.
fn parity(reference: &Document, test: &Document) -> Option<Parity> {
    let none = |a: &Document| decode_textures(a, |_| None);
    let (rt, tt) = (none(reference), none(test));
    let side = |avatar, textures| Side { avatar, textures };
    match parity::run(Reference::Package(side(reference, &rt)), side(test, &tt), None) {
        Ok(p) => Some(p),
        Err(e @ parity::Error::Render(civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => {
            eprintln!("skipped: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn scaled_parts_look_like_parts_built_in_place() {
    let (source, imported, first) = scaled();
    let Some(p) = parity(&flattened(&source, first), &imported) else {
        return;
    };
    for v in &p.states[0].views {
        assert!(v.mean < 1e-3 && v.p99 < 0.02, "{v:?}");
    }
    // The first prop's toggle stretches the plate along one axis, which the flattened one cannot do.
    let toggled = p
        .states
        .iter()
        .find(|s| s.name.starts_with("Prop_0"))
        .expect("a toggle");
    assert!(toggled.views.iter().any(|v| v.mean > 0.02), "{:?}", toggled.views);
}

#[test]
fn compiler_stages_keep_scaled_parts() {
    let (_, imported, _) = scaled();
    let mut a = imported.clone();
    let mut stage = |name: &str, run: &dyn Fn(&mut Document)| {
        let before = a.clone();
        run(&mut a);
        valid(&a);
        same_look(&before, &a, name);
    };
    stage("prune", &|a| _ = prune(a));
    stage("collapse", &|a| _ = collapse(a));
    stage("merge", &|a| _ = merge(a));
    assert!(a.meshes.len() < imported.meshes.len(), "rigid and skinned parts merged");
    lod(&mut a);
    valid(&a);

    let key = SigningKey::from_bytes(&[7; 32]);
    let source = Imported {
        avatar: imported.clone(),
        blobs: Default::default(),
        warnings: Vec::new(),
        numbering: Default::default(),
        scripted: None,
    };
    let (bytes, _) = compile(source, Platform::Desktop, &key, None, |_| {}).unwrap();
    let limits = ReadLimits::default();
    let package = Package::decode_verified(&bytes, &key.verifying_key(), &limits).unwrap();
    let Some(p) = parity(&imported, &package.document(&limits).unwrap()) else {
        return;
    };
    assert_eq!(p.light, Light::Green, "{:?}", p.states);
}
