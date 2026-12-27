//! glTF importer conformance: corpus round trip, hand-written edge cases, hostile input, Khronos samples.

use base64::Engine;
use civbb_format::animator::{MeshProperty, NodeProperty, Target};
use civbb_format::material::MaterialModel;
use civbb_pipeline::gltf_import::{Limits, dir_resolver, import};
use serde_json::{Value, json};

fn no_files(_: &str) -> Option<Vec<u8>> {
    None
}

/// A `.gltf` with `bin` embedded as a data URI buffer, unless `doc` brings its own buffers.
fn gltf(mut doc: Value, bin: &[u8]) -> Vec<u8> {
    let data = base64::engine::general_purpose::STANDARD.encode(bin);
    doc["asset"] = json!({"version": "2.0"});
    if doc["buffers"].is_null() {
        doc["buffers"] =
            json!([{"byteLength": bin.len(), "uri": format!("data:application/octet-stream;base64,{data}")}]);
    }
    serde_json::to_vec(&doc).unwrap()
}

fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[test]
fn corpus_round_trips_through_glb() {
    for spec in [civbb_corpus::lean(), civbb_corpus::bloated()] {
        let original = civbb_corpus::generate(&spec);
        let glb = civbb_corpus::gltf::to_glb(&original);
        let imported = import(&glb, &Limits::default(), no_files).unwrap_or_else(|e| panic!("{}: {e}", spec.name));
        let a = imported.avatar;
        assert_eq!(a.name, original.name);
        // glTF has no active flag; everything imports active.
        let mut nodes = original.hierarchy.nodes.clone();
        nodes.iter_mut().for_each(|n| n.active = true);
        assert_eq!(a.hierarchy.nodes, nodes, "{}", spec.name);
        assert_eq!(a.meshes, original.meshes, "{}", spec.name);
        assert_eq!(a.materials.len(), original.materials.len());
        assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    }
}

/// `X_*` extensions are checked: malformed JSON, unknown bones, node indices outside the scene and clip
/// indices past the clips fail the import with the extension's name.
#[test]
fn what_the_exporter_left_out_is_a_warning() {
    let with = |extras: Value| {
        let mut bytes = br#"{"asset":{"version":"2.0","extras":"#.to_vec();
        bytes.extend(extras.to_string().bytes());
        bytes.extend(br#"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"name":"root"}]}"#);
        import(&bytes, &Limits::default(), no_files).map(|i| i.warnings)
    };
    let got = with(json!({"civbb_dropped": {"ParticleSystem": 3, "unbuilt\nModularAvatarMergeArmature": 1}}))
        .expect("imports");
    assert_eq!(
        got,
        [
            "not exported: ParticleSystem (3)",
            "not exported: unbuiltModularAvatarMergeArmature (1)"
        ]
    );
    // Another shape is somebody else's extras.
    assert_eq!(with(json!({"civbb_dropped": 1})).expect("imports"), [""; 0]);
}

/// Unity allows siblings with one name, and a curve's path means the first of them. A renamed one takes no name that a
/// sibling has of its own, whichever comes first: that sibling's curves would move the wrong node.
#[test]
fn a_renamed_sibling_does_not_take_a_real_siblings_name() {
    let names = |siblings: Value| {
        let mut nodes =
            vec![json!({"name": "Root", "children": (1..=siblings.as_array().unwrap().len()).collect::<Vec<_>>()})];
        nodes.extend(siblings.as_array().unwrap().iter().cloned());
        // Outside the scene, so its name is free.
        nodes.push(json!({"name": "Cube (2)"}));
        let doc = json!({"scenes": [{"nodes": [0]}], "nodes": nodes});
        let a = import(&gltf(doc, &[]), &Limits::default(), no_files).unwrap().avatar;
        a.hierarchy.nodes[1..]
            .iter()
            .map(|n| n.name.clone())
            .collect::<Vec<_>>()
    };
    let named = |n: &str| json!({"name": n});
    let (cube, one) = (named("Cube"), named("Cube (1)"));
    assert_eq!(names(json!([cube, cube, one])), ["Cube", "Cube (2)", "Cube (1)"]);
    assert_eq!(names(json!([one, cube, cube])), ["Cube (1)", "Cube", "Cube (2)"]);
    assert_eq!(names(json!([one, one, cube])), ["Cube (1)", "Cube (1) (1)", "Cube"]);
    // Nodes without a name get one, which may be a sibling's too.
    assert_eq!(names(json!([{}, named("node1")])), ["node1 (1)", "node1"]);
}

#[test]
fn hostile_source_extensions_are_rejected() {
    let reject = |expected: &str, ext: Value| {
        let (mut doc, bin) = triangle_doc();
        doc["extensions"] = ext;
        let e = import(&gltf(doc, &bin), &Limits::default(), no_files).expect_err(expected);
        assert!(e.to_string().contains(expected), "expected `{expected}`, got `{e}`");
    };
    reject("X_avatar", json!({"X_avatar": {"humanoid": {"Tail": 0}}}));
    reject("X_avatar: node 7", json!({"X_avatar": {"humanoid": {"Hips": 7}}}));
    reject("X_avatar", json!({"X_avatar": {"humanoid": {"Hips": -1}}}));
    reject("X_avatar", json!({"X_avatar": {"humanoids": {}}}));
    let bind = |mesh: u32| json!({"visemes": [], "blink": [{"mesh": mesh, "shape": 0, "weight": 1.0}], "eyes": null});
    reject("face.binds[0]", json!({"X_avatar": {"face": bind(0)}})); // the mesh has no shape 0
    reject("X_avatar: node 9", json!({"X_avatar": {"face": bind(9)}}));
    let (mut doc, bin) = triangle_doc();
    doc["nodes"] = json!([{"mesh": 0, "children": [1]}, {}]);
    doc["extensions"] = json!({"X_avatar": {"face": bind(1)}});
    let e = import(&gltf(doc, &bin), &Limits::default(), no_files).expect_err("no mesh");
    assert!(e.to_string().contains("X_avatar: node 1 has no mesh"), "{e}");
    let eyes = json!({"visemes": [], "blink": [], "eyes": {"driver": {"Bones": {"left": 9, "right": null}},
        "horizontal_inner": {"input_max": 1.0, "output_scale": 1.0},
        "horizontal_outer": {"input_max": 1.0, "output_scale": 1.0},
        "vertical_down": {"input_max": 1.0, "output_scale": 1.0},
        "vertical_up": {"input_max": 1.0, "output_scale": 1.0}}});
    reject("X_avatar: node 9", json!({"X_avatar": {"face": eyes}}));
    reject("X_constraints", json!({"X_constraints": {"not": "a list"}}));
    let lean = civbb_corpus::generate(&civbb_corpus::lean());
    let mut c = serde_json::to_value(&lean.constraints[0]).unwrap();
    c["target"] = json!(u32::MAX);
    reject("X_constraints: node 4294967295", json!({"X_constraints": [c]}));
    // Unity dialect 1: the animator declares its parameters.
    let mut animator = serde_json::to_value(lean.animator.as_ref().unwrap()).unwrap();
    let params = lean.state.entries.iter();
    animator["parameters"] = json!(
        params
            .map(|e| json!({"name": e.name, "kind": e.kind, "default": e.default}))
            .collect::<Vec<_>>()
    );
    reject("clip", json!({"X_animator": {"animator": animator, "clips": []}}));
    animator["layers"] = json!("x");
    reject("X_animator", json!({"X_animator": {"animator": animator}}));
    reject("X_dynamics", json!({"X_dynamics": {"chains": 3}}));
    reject("X_contacts", json!({"X_contacts": []}));
    let mut doc = json!({"X_avatar": {"humanoid": {}}});
    doc["VRM"] = json!({});
    reject("more than one of VRM, X_* and CIVBB_*", doc);
}

/// One triangle as a strip without indices or normals, two scene roots with the same name, an unlit material,
/// a morph target and linear, step and cubic animation channels.
#[test]
fn edge_cases_import() {
    let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]); // 0: positions
    bin.extend(f32s(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0])); // 36: morph positions
    bin.extend(f32s(&[0.0, 1.0])); // 72: times
    bin.extend(f32s(&[0.0, 0.0, 0.0, 2.0, 0.0, 0.0])); // 80: translations
    bin.extend(f32s(&[0.0, 1.0])); // 104: weights
    // 112: cubic rotation, (in, value, out) per key.
    bin.extend(f32s(&[
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
        0.0, 0.0,
    ]));
    let view = |offset: usize, len: usize| json!({"buffer": 0, "byteOffset": offset, "byteLength": len});
    let acc = |view: usize, ty: &str, count: usize| json!({"bufferView": view, "componentType": 5126, "count": count, "type": ty});
    let doc = json!({
        "scene": 0,
        "scenes": [{"name": "Scene", "nodes": [0, 1]}],
        "nodes": [{"name": "Twin", "mesh": 0}, {"name": "Twin", "translation": [1.0, 2.0, 3.0]}],
        "meshes": [{
            "primitives": [{"attributes": {"POSITION": 0}, "mode": 5, "material": 0, "targets": [{"POSITION": 1}]}],
            "weights": [0.25],
            "extras": {"targetNames": ["Smile"]},
        }],
        "materials": [{"name": "Flat", "extensions": {"KHR_materials_unlit": {}}}],
        "extensionsUsed": ["KHR_materials_unlit"],
        "bufferViews": [view(0, 36), view(36, 36), view(72, 8), view(80, 24), view(104, 8), view(112, 96)],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0]},
            acc(1, "VEC3", 3), acc(2, "SCALAR", 2), acc(3, "VEC3", 2), acc(4, "SCALAR", 2), acc(5, "VEC4", 6),
        ],
        "animations": [{
            "name": "Wave",
            "samplers": [
                {"input": 2, "output": 3},
                {"input": 2, "output": 4, "interpolation": "STEP"},
                {"input": 2, "output": 5, "interpolation": "CUBICSPLINE"},
            ],
            "channels": [
                {"sampler": 0, "target": {"node": 1, "path": "translation"}},
                {"sampler": 1, "target": {"node": 0, "path": "weights"}},
                {"sampler": 2, "target": {"node": 0, "path": "rotation"}},
            ],
        }],
    });
    let imported = import(&gltf(doc, &bin), &Limits::default(), no_files).unwrap();
    let a = imported.avatar;

    let names: Vec<&str> = a.hierarchy.nodes.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["Scene", "Twin", "Twin (1)"]);
    assert_eq!(a.hierarchy.nodes[2].rest.translation, [1.0, 2.0, 3.0]);

    let m = &a.meshes[0];
    assert_eq!(m.name, "Twin");
    assert_eq!(m.indices, [0, 1, 2]);
    assert_eq!(m.normals, [[0.0, 0.0, 1.0]; 3]);
    assert_eq!(m.blend_shapes[0].name, "Smile");
    assert_eq!(m.blend_shapes[0].default_weight, 0.25);
    assert_eq!(m.blend_shapes[0].deltas.len(), 1);
    assert_eq!(m.blend_shapes[0].deltas[0].vertex, 2);
    assert!(matches!(a.materials[0].model, MaterialModel::Unlit(_)));

    let clip = &a.clips[0];
    assert_eq!((clip.name.as_str(), clip.length), ("Wave", 1.0));
    assert_eq!(clip.curves.len(), 3 + 1 + 4);
    let tx = &clip.curves[0];
    assert_eq!(
        tx.target,
        Target::Node {
            node: 2,
            property: NodeProperty::Translation { component: 0 }
        }
    );
    assert_eq!(
        (tx.keys[0].out_tangent, tx.keys[1].in_tangent, tx.keys[1].value),
        (2.0, 2.0, 2.0)
    );
    let w = &clip.curves[3];
    assert_eq!(
        w.target,
        Target::Mesh {
            mesh: 0,
            property: MeshProperty::Weight { shape: 0 }
        }
    );
    assert_eq!(w.keys[1].value, 1.0);
    assert!(w.keys[0].out_tangent.is_infinite());
    let ry = &clip.curves[4];
    assert!(matches!(ry.target, Target::Node { node: 1, .. }));
    assert_eq!(ry.keys[0].out_tangent, 0.1);
}

/// `KHR_mesh_quantization` (#45): integer positions, normals, morph deltas and morph weight keys, dequantised by
/// the node's scale and glTF normalisation.
#[test]
fn quantized_attributes_import() {
    let le = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let mut bin = le(&[0, 0, 0, 0, 200, 0, 0, 0, 0, 300, 0, 0]); // 0: u16 positions, stride 8
    bin.extend([0u8, 0, 127, 0, 0, 0, 127, 0, 0, 0, 127, 0]); // 24: i8 normalised normals, stride 4
    bin.extend(le(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0xffff, 0, 0])); // 36: i16 morph deltas (0, -1, 0) on vertex 2
    bin.extend(f32s(&[0.0, 1.0])); // 60: times
    bin.extend([0u8, 51, 0, 0]); // 68: u8 normalised weights 0 and 0.2
    let view = |offset: usize, len: usize, stride: Option<usize>| {
        let mut v = json!({"buffer": 0, "byteOffset": offset, "byteLength": len});
        if let Some(s) = stride {
            v["byteStride"] = json!(s);
        }
        v
    };
    let doc = json!({
        "extensionsUsed": ["KHR_mesh_quantization"],
        "extensionsRequired": ["KHR_mesh_quantization"],
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "scale": [0.01, 0.01, 0.01]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}, "targets": [{"POSITION": 2}]}]}],
        "bufferViews": [view(0, 24, Some(8)), view(24, 12, Some(4)), view(36, 24, Some(8)), view(60, 8, None), view(68, 2, None)],
        "accessors": [
            {"bufferView": 0, "componentType": 5123, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [200, 300, 0]},
            {"bufferView": 1, "componentType": 5120, "normalized": true, "count": 3, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5122, "count": 3, "type": "VEC3"},
            {"bufferView": 3, "componentType": 5126, "count": 2, "type": "SCALAR"},
            {"bufferView": 4, "componentType": 5121, "normalized": true, "count": 2, "type": "SCALAR"},
        ],
        "animations": [{
            "samplers": [{"input": 3, "output": 4}],
            "channels": [{"sampler": 0, "target": {"node": 0, "path": "weights"}}],
        }],
    });
    let a = import(&gltf(doc, &bin), &Limits::default(), no_files).unwrap().avatar;
    let m = &a.meshes[0];
    assert_eq!(m.positions, [[0.0, 0.0, 0.0], [200.0, 0.0, 0.0], [0.0, 300.0, 0.0]]);
    assert_eq!(m.normals, [[0.0, 0.0, 1.0]; 3]);
    let d = &m.blend_shapes[0].deltas;
    assert_eq!((d.len(), d[0].vertex, d[0].position), (1, 2, [0.0, -1.0, 0.0]));
    let mesh_node = a.hierarchy.nodes.iter().find(|n| n.rest.scale == [0.01; 3]);
    assert!(mesh_node.is_some(), "the node's dequantisation scale is kept");
    let keys = &a.clips[0].curves[0].keys;
    assert!(
        (keys[1].value - 0.2).abs() < 1e-6,
        "normalised u8 weight: {}",
        keys[1].value
    );
}

/// The Khronos `glTF-Quantized` samples in `corpus/local/khronos-quantized/<Name>/` (gitignored; fetched from
/// glTF-Sample-Assets with their `glTF` originals, #45) rest within 0.1 % of the originals' world bounds.
#[test]
fn khronos_quantized_samples_match_originals() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/local/khronos-quantized");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        eprintln!("skipped: {} not present", dir.display());
        return;
    };
    let load = |model: &std::path::Path, variant: &str| {
        let d = model.join(variant);
        let name = model.file_name().unwrap().to_str().unwrap();
        let bytes = std::fs::read(d.join(format!("{name}.gltf"))).unwrap();
        let a = import(&bytes, &Limits::default(), dir_resolver(&d, Limits::default().bytes))
            .unwrap_or_else(|e| panic!("{name} {variant}: {e}"))
            .avatar;
        civbb_client::parity::rest_bounds(&a)
    };
    for model in entries.flatten().map(|e| e.path()) {
        let (q, o) = (load(&model, "glTF-Quantized"), load(&model, "glTF"));
        let extent = (0..3).map(|k| o.1[k] - o.0[k]).fold(0.0f32, f32::max);
        let off = (0..3)
            .map(|k| (q.0[k] - o.0[k]).abs().max((q.1[k] - o.1[k]).abs()))
            .fold(0.0f32, f32::max);
        eprintln!("{}: bounds differ by {off:.2e} of extent {extent:.3}", model.display());
        assert!(off <= 1e-3 * extent, "{}: {q:?} vs {o:?}", model.display());
    }
}

/// `X_*` node indices are glTF indices and clip indices count the extension's own clips: with a synthetic root
/// and one glTF animation both move.
#[test]
fn source_extensions_map_nodes_and_clips() {
    use civbb_format::animator::{
        Animator, Clip, Layer, LayerBlending, LayerGroup, Motion, State, StateMachine, Unwritten,
    };
    use civbb_format::constraint::{Constraint, ConstraintKind, ConstraintSource};
    use civbb_format::hierarchy::HumanBone;
    use civbb_format::math::Transform;
    let (mut doc, bin) = triangle_doc();
    doc["scenes"][0]["nodes"] = json!([0, 1]);
    doc["nodes"] = json!([{"name": "A", "mesh": 0}, {"name": "B", "extras": {"active": false}}]);
    doc["meshes"][0]["primitives"][0]["targets"] = json!([{"POSITION": 0}]);
    doc["bufferViews"] = json!([{"buffer": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": 8}]);
    let mut bin = bin;
    bin.extend(f32s(&[0.0, 1.0]));
    doc["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView": 1, "componentType": 5126, "count": 2, "type": "SCALAR"}));
    doc["animations"] = json!([{"samplers": [{"input": 1, "output": 1}],
        "channels": [{"sampler": 0, "target": {"node": 0, "path": "weights"}}]}]);
    let state = State {
        name: "S".into(),
        motion: Some(Motion::Clip { clip: 0 }),
        speed: 1.0,
        speed_param: None,
        cycle_offset: 0.0,
        cycle_offset_param: None,
        time_param: None,
        unwritten: Unwritten::Rest,
        mirror: false,
        mirror_param: None,
        transitions: Vec::new(),
        actions: Vec::new(),
    };
    let animator = Animator {
        groups: vec![LayerGroup {
            name: "FX".into(),
            weight: 1.0,
            blending: LayerBlending::Override,
        }],
        layers: vec![Layer {
            name: "L".into(),
            group: 0,
            weight: 1.0,
            blending: LayerBlending::Override,
            mask: None,
            state_machine: StateMachine {
                states: vec![state],
                ..StateMachine::default()
            },
        }],
    };
    let clip = Clip {
        name: "X".into(),
        length: 0.0,
        looping: false,
        root: None,
        reference_time: 0.0,
        curves: Vec::new(),
    };
    let constraint = Constraint {
        kind: ConstraintKind::Position { offset: [0.0; 3] },
        target: 1,
        sources: vec![ConstraintSource {
            node: 0,
            weight: 1.0,
            offset: Transform::IDENTITY,
        }],
        weight: 1.0,
        active: true,
        axes: [true; 3],
        rest: Transform::IDENTITY,
        options: Default::default(),
    };
    let mut animator_with_parameters = json!(animator);
    animator_with_parameters["parameters"] = json!([]);
    doc["extensions"] = json!({
        // Unity's names: its thumb proximal is the native metacarpal (ADR 0085 point 6).
        "X_avatar": {"humanoid": {"Hips": 1, "LeftThumbProximal": 0}, "muscle_frames": [{"bone": "LeftThumbProximal",
            "pre": [0.0, 0.0, 0.0, 1.0], "post": [0.0, 0.0, 0.0, 1.0], "sign": [1.0, 1.0, 1.0], "min": [0.0, 0.0, 0.0],
            "max": [0.0, 0.0, 0.0], "twist": 1.0}]},
        "X_animator": {"animator": animator_with_parameters, "clips": [clip]},
        "X_constraints": [constraint],
        // A contact on A enabled by B (#129).
        "X_contacts": {"senders": [{"volume": {"node": 0, "component": 1, "shape": {"Sphere": {"radius": 0.1}},
            "position": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0]}, "tags": ["Hand"], "local_only": false}],
            "receivers": []},
    });
    let a = import(&gltf(doc, &bin), &Limits::default(), no_files).unwrap().avatar;
    let names: Vec<(&str, bool)> = a.hierarchy.nodes.iter().map(|n| (n.name.as_str(), n.active)).collect();
    assert_eq!(names, [("Root", true), ("A", true), ("B", false)]);
    let r = a.avatar().unwrap();
    let h = r.humanoid.as_ref().unwrap();
    let bones: Vec<_> = h.bones.iter().map(|b| (b.bone, b.node)).collect();
    assert_eq!(bones, [(HumanBone::Hips, 2), (HumanBone::LeftThumbMetacarpal, 1)]);
    assert_eq!(h.muscle_frames[0].bone, HumanBone::LeftThumbMetacarpal);
    assert_eq!(r.viewpoint, [0.0; 3], "no head: origin");
    assert_eq!(a.clips.len(), 2);
    assert_eq!(a.clips[1].name, "X");
    let motion = &a.animator.unwrap().layers[0].state_machine.states[0].motion;
    assert_eq!(motion, &Some(Motion::Clip { clip: 1 }));
    assert_eq!((a.constraints[0].target, a.constraints[0].sources[0].node), (2, 1));
    let v = &a.contacts.senders[0].volume;
    assert_eq!((v.node, v.component), (1, Some(2)));
}

fn triangle_doc() -> (Value, Vec<u8>) {
    let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let doc = json!({
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0]}],
    });
    (doc, bin)
}

#[test]
fn hostile_input_is_rejected_without_panicking() {
    let reject = |expected: &str, f: &dyn Fn(&mut Value)| {
        let (mut doc, bin) = triangle_doc();
        f(&mut doc);
        let e = import(&gltf(doc, &bin), &Limits::default(), no_files).expect_err(expected);
        assert!(e.to_string().contains(expected), "expected `{expected}`, got `{e}`");
    };
    reject("exceeds limit", &|d| {
        d["accessors"][0] = json!({"componentType": 5126, "count": 4_000_000_000u64, "type": "VEC3",
            "min": [0, 0, 0], "max": [1, 1, 0],
            "sparse": {"count": 1, "indices": {"bufferView": 0, "componentType": 5125}, "values": {"bufferView": 0}}});
    });
    reject("out of bufferView bounds", &|d| d["accessors"][0]["count"] = json!(4));
    reject("out of bufferView bounds", &|d| {
        d["accessors"][0]["byteOffset"] = json!(u64::MAX - 3)
    });
    reject("stride shorter than element", &|d| {
        d["bufferViews"][0]["byteStride"] = json!(4)
    });
    reject("sparse index", &|d| {
        // Index bytes read the float 1.0, i.e. index 0x3f800000.
        d["accessors"][0]["sparse"] = json!({"count": 1,
            "indices": {"bufferView": 0, "byteOffset": 12, "componentType": 5125}, "values": {"bufferView": 0}});
    });
    reject("two parents", &|d| {
        d["nodes"] = json!([{"children": [2]}, {"children": [2]}, {}]);
        d["scenes"][0]["nodes"] = json!([0, 1]);
    });
    reject("has a parent", &|d| {
        d["nodes"] = json!([{"children": [1]}, {"children": [0]}])
    });
    reject("listed twice", &|d| d["scenes"][0]["nodes"] = json!([0, 0]));
    // Fuzz crash 703dba39: gltf-json indexed POSITION accessors before checking the index.
    reject("POSITION accessor", &|d| {
        d["meshes"][0]["primitives"][0]["attributes"]["POSITION"] = json!(5)
    });
    reject("unsigned integer", &|d| {
        d["meshes"][0]["primitives"][0]["indices"] = json!(0)
    });
    reject("Unsupported extension", &|d| {
        d["extensionsRequired"] = json!(["KHR_lights_punctual"]);
        d["extensionsUsed"] = json!(["KHR_lights_punctual"]);
    });
    for ext in ["KHR_draco_mesh_compression", "EXT_meshopt_compression"] {
        reject("export the file without mesh compression", &|d| {
            d["extensionsRequired"] = json!(["KHR_mesh_quantization", ext]);
            d["extensionsUsed"] = json!(["KHR_mesh_quantization", ext]);
        });
    }
    reject("cannot load", &|d| {
        d["buffers"] = json!([{"byteLength": 36, "uri": "../secret.bin"}])
    });

    // Degenerate but harmless input may import; it must not panic.
    let (mut doc, bin) = triangle_doc();
    doc["accessors"][0]["count"] = json!(0);
    let _ = import(&gltf(doc, &bin), &Limits::default(), no_files);

    // The second is fuzz crash d184ff83: a GLB length below the 12-byte header.
    let short_glb = b"glTF\x02\x00\x00\x00\x02\x00\x00\x00";
    for bytes in [&b"glTF\x02\x00\x00\x00\xff\xff\xff\xff"[..], short_glb, b"{", b""] {
        assert!(import(bytes, &Limits::default(), no_files).is_err());
    }
    let (doc, bin) = triangle_doc();
    let small = Limits {
        bytes: 64,
        ..Limits::default()
    };
    assert!(
        import(&gltf(doc, &bin), &small, no_files).is_err(),
        "byte limit ignored"
    );
}

#[test]
fn dir_resolver_refuses_escapes() {
    let dir = std::env::temp_dir();
    let resolve = dir_resolver(&dir, 1 << 20);
    for uri in [
        "../x.bin",
        "/etc/passwd",
        "C:/Windows/win.ini",
        "a/%2e%2e/b",
        "http://example.com/x",
    ] {
        assert!(resolve(uri).is_none(), "{uri}");
    }
}

/// Imports every Khronos sample in `corpus/local/khronos/` (gitignored; fetch list on issue #9). Skips if absent.
#[test]
fn khronos_samples_import() {
    import_local("khronos");
}

/// Imports every VRM in `corpus/local/vrm/` (gitignored; third-party avatars never go in git). Skips if absent.
#[test]
fn local_vrms_import() {
    import_local("vrm");
}

/// Imports every GLB in `corpus/local/glb/` (gitignored; Booth avatars converted from FBX). Skips if absent.
#[test]
fn local_glbs_import() {
    import_local("glb");
}

fn import_local(sub: &str) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/local")
        .join(sub);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        eprintln!("skipped: {} not present", dir.display());
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .flat_map(|e| walk(&e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "gltf" || x == "glb" || x == "vrm"))
        .collect();
    files.sort();
    let mut failures = Vec::new();
    for f in &files {
        let bytes = std::fs::read(f).unwrap();
        let resolve = dir_resolver(f.parent().unwrap(), Limits::default().bytes);
        match import(&bytes, &Limits::default(), resolve) {
            Ok(i) => {
                let a = &i.avatar;
                let verts: usize = a.meshes.iter().map(|m| m.positions.len()).sum();
                let shapes: usize = a.meshes.iter().map(|m| m.blend_shapes.len()).sum();
                let skinned = a.meshes.iter().filter(|m| m.skin.is_some()).count();
                let toon = a
                    .materials
                    .iter()
                    .filter(|m| matches!(m.model, MaterialModel::Toon(_)))
                    .count();
                eprintln!(
                    "{}: {} nodes, {} meshes ({skinned} skinned), {verts} verts, {shapes} shapes, {} textures, {} clips, {} human bones, {} visemes, {} chains, {} colliders, {} constraints, {toon} toon, warnings {:?}",
                    f.file_name().unwrap().display(),
                    a.hierarchy.nodes.len(),
                    a.meshes.len(),
                    a.textures.len(),
                    a.clips.len(),
                    a.avatar()
                        .and_then(|r| r.humanoid.as_ref())
                        .map_or(0, |h| h.bones.len()),
                    a.avatar().and_then(|r| r.face.as_ref()).map_or(0, |f| f.visemes.len()),
                    a.dynamics.chains.len(),
                    a.dynamics.colliders.len(),
                    a.constraints.len(),
                    i.warnings
                );
            }
            Err(e) => failures.push(format!("{}: {e}", f.display())),
        }
    }
    eprintln!("imported {} of {} in {sub}", files.len() - failures.len(), files.len());
    assert!(failures.is_empty(), "{failures:#?}");
}

fn walk(p: &std::path::Path) -> Vec<std::path::PathBuf> {
    match std::fs::read_dir(p) {
        Ok(entries) => entries.flatten().flat_map(|e| walk(&e.path())).collect(),
        Err(_) => vec![p.to_path_buf()],
    }
}

/// A tiny rig: root, hips, spine, head (at z 0.1), a two-bone hair strand on the head and a face mesh with four
/// morph targets (`A`, `Blink`, `Joy`, `Wink`).
fn vrm_rig() -> (Value, Vec<u8>) {
    let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    bin.extend(f32s(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.01, 0.0]));
    let doc = json!({
        "scenes": [{"nodes": [0]}],
        "nodes": [
            {"name": "Root", "children": [1, 6]},
            {"name": "Hips", "translation": [0.0, 1.0, 0.0], "children": [2]},
            {"name": "Spine", "translation": [0.0, 0.1, 0.0], "children": [3]},
            {"name": "Head", "translation": [0.0, 0.5, 0.1], "children": [4]},
            {"name": "Hair", "translation": [0.0, 0.1, 0.0], "children": [5]},
            {"name": "HairEnd", "translation": [0.0, 0.0, -0.1]},
            {"name": "Face", "mesh": 0},
        ],
        "meshes": [{
            "primitives": [{"attributes": {"POSITION": 0}, "material": 0,
                "targets": [{"POSITION": 1}, {"POSITION": 1}, {"POSITION": 1}, {"POSITION": 1}]}],
            "extras": {"targetNames": ["A", "Blink", "Joy", "Wink"]},
        }],
        "materials": [{"name": "Skin"}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": 36}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0]},
            {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
        ],
    });
    (doc, bin)
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
}

#[test]
fn vrm0_imports() {
    use civbb_format::dynamics::Shape;
    use civbb_format::face::{EyeDriver, RangeMap, ShapeBind, Viseme};
    use civbb_format::hierarchy::HumanBone;
    use civbb_format::material::AlphaMode;
    use civbb_format::mesh::FirstPerson;
    use civbb_format::meta::{AvatarUse, Commercial, Modification};

    let (mut doc, bin) = vrm_rig();
    doc["extensionsUsed"] = json!(["VRM"]);
    doc["extensions"] = json!({"VRM": {
        "meta": {"title": "Vroid", "author": "Ann", "allowedUserName": "Everyone", "violentUssageName": "Disallow",
            "sexualUssageName": "Allow", "commercialUssageName": "Allow", "licenseName": "CC_BY_NC",
            "otherPermissionUrl": "https://example.com/terms"},
        "humanoid": {"humanBones": [
            {"bone": "hips", "node": 1}, {"bone": "spine", "node": 2}, {"bone": "head", "node": 3},
            {"bone": "head", "node": 2}, {"bone": "tail", "node": 4},
        ]},
        "firstPerson": {"firstPersonBone": 3, "firstPersonBoneOffset": {"x": 0, "y": 0.06, "z": 0},
            "lookAtTypeName": "BlendShape",
            "lookAtVerticalUp": {"curve": [0, 0, 0, 1, 1, 1, 1, 0], "xRange": 45, "yRange": 0.8},
            "meshAnnotations": [{"mesh": 0, "firstPersonFlag": "ThirdPersonOnly"}]},
        "blendShapeMaster": {"blendShapeGroups": [
            {"name": "A", "presetName": "a", "binds": [{"mesh": 0, "index": 0, "weight": 100}]},
            {"name": "Blink", "presetName": "blink", "binds": [{"mesh": 0, "index": 1, "weight": 100}]},
            {"name": "Joy", "presetName": "joy", "binds": [{"mesh": 0, "index": 2, "weight": 50}]},
            {"name": "LookUp", "presetName": "lookup", "binds": [{"mesh": 0, "index": 3, "weight": 100}]},
            {"name": "Broken", "presetName": "unknown", "binds": [{"mesh": 0, "index": 9, "weight": 100}]},
        ]},
        "secondaryAnimation": {
            "boneGroups": [{"stiffiness": 2.0, "gravityPower": 0.5, "gravityDir": {"x": 0, "y": -1, "z": 0},
                "dragForce": 0.4, "hitRadius": 0.05, "bones": [4], "colliderGroups": [0]}],
            "colliderGroups": [{"node": 3, "colliders": [{"offset": {"x": 0, "y": 0.1, "z": 0}, "radius": 0.1}]}],
        },
        "materialProperties": [{"name": "Skin", "shader": "VRM/MToon", "renderQueue": 2450,
            "floatProperties": {"_BlendMode": 1, "_Cutoff": 0.3, "_OutlineWidthMode": 1, "_OutlineWidth": 0.5,
                "_CullMode": 0, "_ShadeToony": 0.7},
            "vectorProperties": {"_Color": [0.5, 0.5, 0.5, 1.0], "_ShadeColor": [1, 1, 1, 1]},
            "textureProperties": {}}],
    }});
    let imported = import(&gltf(doc, &bin), &Limits::default(), no_files).unwrap();
    let a = &imported.avatar;
    assert_eq!(a.name, "Vroid");
    assert_eq!(
        a.hierarchy.nodes[0].rest.rotation,
        [0.0, 1.0, 0.0, 0.0],
        "turned to face +Z"
    );

    let h = a.avatar().and_then(|r| r.humanoid.as_ref()).unwrap();
    assert_eq!(h.bones.len(), 3, "duplicate and unknown bones skipped");
    assert_eq!(h.node(HumanBone::Head), Some(3));
    assert!(
        close(a.avatar().unwrap().viewpoint, [0.0, 1.66, -0.1]),
        "{:?}",
        a.avatar().unwrap().viewpoint
    );

    let face = a.avatar().and_then(|r| r.face.as_ref()).unwrap();
    let bind = |shape| ShapeBind {
        mesh: 0,
        shape,
        weight: 1.0,
    };
    assert_eq!(face.visemes.len(), 1);
    assert_eq!(
        (face.visemes[0].viseme, &face.visemes[0].binds[..]),
        (Viseme::Aa, &[bind(0)][..])
    );
    assert_eq!(face.blink, [bind(1)]);
    let eyes = face.eyes.as_ref().unwrap();
    assert_eq!(
        eyes.driver,
        EyeDriver::Shapes {
            up: vec![bind(3)],
            down: vec![],
            left: vec![],
            right: vec![]
        }
    );
    assert_eq!(
        (eyes.vertical_up, eyes.horizontal_inner),
        (
            RangeMap {
                input_max: 45.0,
                output_scale: 0.8
            },
            RangeMap {
                input_max: 90.0,
                output_scale: 1.0
            }
        )
    );
    assert_eq!(a.meshes[0].first_person, FirstPerson::ThirdPersonOnly);

    // CC BY-NC: redistribution and modification with credit, never commercial even though 0.x allowed it.
    let m = a.avatar().and_then(|r| r.meta.as_ref()).unwrap();
    let l = &m.licence;
    assert_eq!(m.authors, ["Ann"]);
    assert_eq!(
        (l.avatar_use, l.violent, l.sexual, l.commercial),
        (AvatarUse::Everyone, false, true, Commercial::PersonalNonProfit)
    );
    assert_eq!(
        (l.credit_required, l.redistribution, l.modification),
        (true, true, Modification::AllowRedistribution)
    );
    assert_eq!(l.url, "https://creativecommons.org/licenses/by-nc/");
    assert_eq!(l.other_terms_url, "https://example.com/terms");

    let joy = a.clips.iter().find(|c| c.name == "Joy").unwrap();
    let Target::Mesh {
        mesh,
        property: MeshProperty::Weight { shape: s },
    } = joy.curves[0].target
    else {
        panic!("{:?}", joy.curves[0].target);
    };
    let m = &a.meshes[mesh as usize];
    assert_eq!(a.hierarchy.nodes[m.node as usize].name, "Face");
    assert_eq!(m.blend_shapes[s as usize].name, "Joy");
    assert_eq!(joy.curves[0].keys[0].value, 0.5);
    assert_eq!(
        a.avatar()
            .and_then(|r| r.expressions.as_ref())
            .unwrap()
            .menu
            .controls
            .len(),
        1,
        "empty `Broken` gets no toggle"
    );
    assert!(imported.warnings.iter().any(|w| w.contains("missing blendshape")));

    let chain = &a.dynamics.chains[0];
    assert_eq!(chain.root, 4);
    assert_eq!(
        (chain.pull.value, chain.spring.value, chain.gravity.value),
        (0.5, 0.6, 0.5)
    );
    assert_eq!((chain.radius.value, chain.colliders.as_slice()), (0.05, &[0][..]));
    assert!(close(chain.endpoint, [0.0, 0.0, -0.07]), "{:?}", chain.endpoint);
    assert_eq!(a.dynamics.colliders[0].node, 3);
    assert_eq!(a.dynamics.colliders[0].shape, Shape::Sphere { radius: 0.1 });

    let m = &a.materials[0];
    let MaterialModel::Toon(t) = &m.model else {
        panic!("not toon: {m:?}")
    };
    assert_eq!(
        (m.alpha, m.double_sided, m.queue()),
        (AlphaMode::Mask { cutoff: 0.3 }, true, 2450)
    );
    assert!(
        (t.base_color[0] - 0.214).abs() < 1e-3,
        "sRGB 0.5 linearised: {}",
        t.base_color[0]
    );
    assert_eq!((t.outline.unwrap().width, t.shade_toony), (0.005, 0.85)); // 0.x's 0.7 in 1.0's terms
}

#[test]
fn vrm1_imports() {
    use civbb_format::dynamics::Shape;
    use civbb_format::face::{EyeDriver, RangeMap, Viseme};
    use civbb_format::hierarchy::HumanBone;
    use civbb_format::mesh::FirstPerson;
    use civbb_format::meta::{AvatarUse, Commercial, Modification};

    let (mut doc, bin) = vrm_rig();
    doc["extensionsUsed"] = json!(["VRMC_vrm", "VRMC_springBone", "VRMC_materials_mtoon"]);
    doc["materials"][0]["extensions"] = json!({"VRMC_materials_mtoon": {
        "shadeColorFactor": [0.2, 0.3, 0.4], "outlineWidthMode": "worldCoordinates", "outlineWidthFactor": 0.002,
    }});
    doc["extensions"] = json!({
        "VRMC_vrm": {
            "specVersion": "1.0",
            "meta": {"name": "Robo", "authors": ["A", "B"], "avatarPermission": "onlySeparatelyLicensedPerson",
                "commercialUsage": "personalProfit", "creditNotation": "unnecessary", "allowRedistribution": true,
                "modification": "allowModification", "licenseUrl": "https://vrm.dev/licenses/1.0/"},
            "humanoid": {"humanBones": {"hips": {"node": 1}, "spine": {"node": 2}, "head": {"node": 3},
                "leftEye": {"node": 4}}},
            "lookAt": {"offsetFromHeadBone": [0.0, 0.05, 0.02], "type": "bone",
                "rangeMapHorizontalOuter": {"inputMaxValue": 60, "outputScale": 12}},
            "firstPerson": {"meshAnnotations": [{"node": 6, "type": "firstPersonOnly"}, {"node": 0, "type": "both"}]},
            "expressions": {
                "preset": {
                    "aa": {"morphTargetBinds": [{"node": 6, "index": 0, "weight": 1.0}]},
                    "blink": {"morphTargetBinds": [{"node": 6, "index": 1, "weight": 1.0}]},
                    "happy": {"morphTargetBinds": [{"node": 6, "index": 2, "weight": 0.5}]},
                    "lookUp": {"morphTargetBinds": [{"node": 6, "index": 3, "weight": 1.0}]},
                },
                "custom": {"Wink": {"morphTargetBinds": [{"node": 6, "index": 3, "weight": 1.0}]}},
            },
        },
        "VRMC_springBone": {
            "specVersion": "1.0",
            "colliders": [{"node": 3, "shape": {"capsule": {"offset": [0, 0, 0], "tail": [0, 0.2, 0], "radius": 0.05}}}],
            "colliderGroups": [{"colliders": [0]}],
            "springs": [{"joints": [
                {"node": 4, "stiffness": 1.0, "dragForce": 0.5, "hitRadius": 0.02},
                {"node": 5, "stiffness": 2.0},
            ], "colliderGroups": [0]}],
        },
    });
    let constrain = |c: Value| json!({"VRMC_node_constraint": {"specVersion": "1.0", "constraint": c}});
    doc["nodes"][5]["extensions"] = constrain(json!({"roll": {"source": 4, "rollAxis": "Z", "weight": 0.5}}));
    doc["nodes"][6]["extensions"] = constrain(json!({"aim": {"source": 3, "aimAxis": "NegativeY"}}));
    doc["nodes"][2]["extensions"] = constrain(json!({"rotation": {"source": 1, "weight": 2.0}}));
    // Unusable: an unknown axis and a node constraining itself.
    doc["nodes"][3]["extensions"] = constrain(json!({"aim": {"source": 1, "aimAxis": "Up"}}));
    doc["nodes"][1]["extensions"] = constrain(json!({"rotation": {"source": 1}}));
    let imported = import(&gltf(doc, &bin), &Limits::default(), no_files).unwrap();
    let a = &imported.avatar;
    assert_eq!(a.name, "Robo");
    assert_eq!(
        a.hierarchy.nodes[0].rest.rotation,
        [0.0, 0.0, 0.0, 1.0],
        "1.0 already faces +Z"
    );
    let h = a.avatar().and_then(|r| r.humanoid.as_ref()).unwrap();
    assert_eq!(h.node(HumanBone::Spine), Some(2));
    assert!(
        close(a.avatar().unwrap().viewpoint, [0.0, 1.65, 0.12]),
        "{:?}",
        a.avatar().unwrap().viewpoint
    );

    let face = a.avatar().and_then(|r| r.face.as_ref()).unwrap();
    assert_eq!(face.visemes[0].viseme, Viseme::Aa);
    assert_eq!(face.blink[0].shape, 1);
    let names: Vec<&str> = a.clips.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["happy", "Wink"], "look expressions are not toggles");
    let eyes = face.eyes.as_ref().unwrap();
    assert_eq!(
        eyes.driver,
        EyeDriver::Bones {
            left: Some(4),
            right: None
        }
    );
    assert_eq!(
        (eyes.horizontal_outer, eyes.vertical_up),
        (
            RangeMap {
                input_max: 60.0,
                output_scale: 12.0
            },
            RangeMap {
                input_max: 90.0,
                output_scale: 10.0
            }
        )
    );
    assert_eq!(a.meshes[0].first_person, FirstPerson::FirstPersonOnly);
    assert!(
        imported
            .warnings
            .iter()
            .any(|w| w.contains("first-person annotation of a missing mesh"))
    );

    let l = &a.avatar().and_then(|r| r.meta.as_ref()).unwrap().licence;
    assert_eq!(a.avatar().and_then(|r| r.meta.as_ref()).unwrap().authors, ["A", "B"]);
    assert_eq!(
        (l.avatar_use, l.commercial, l.credit_required),
        (AvatarUse::OnlySeparatelyLicensed, Commercial::PersonalProfit, false)
    );
    assert_eq!((l.redistribution, l.modification), (true, Modification::Allow));
    assert!(
        !l.violent && !l.political_or_religious,
        "missing permissions are denied"
    );
    assert_eq!(l.url, "https://vrm.dev/licenses/1.0/");
    assert_eq!(a.state.entries.len(), 2);

    let chain = &a.dynamics.chains[0];
    assert_eq!(
        (chain.root, chain.ignore.as_slice(), chain.endpoint),
        (4, &[][..], [0.0; 3])
    );
    assert_eq!(
        (chain.pull.value, chain.spring.value, chain.radius.value),
        (0.25, 0.5, 0.02)
    );
    let c = &a.dynamics.colliders[0];
    assert_eq!(
        c.shape,
        Shape::Capsule {
            radius: 0.05,
            height: 0.3
        }
    );
    assert!(close(c.position, [0.0, 0.1, 0.0]));

    use civbb_format::constraint::ConstraintKind;
    let constraints: Vec<_> = a
        .constraints
        .iter()
        .map(|c| (c.target, c.kind.clone(), c.sources[0].node, c.weight))
        .collect();
    assert_eq!(
        constraints,
        [
            (2, ConstraintKind::RestRotation, 1, 1.0),
            (5, ConstraintKind::RestRoll { axis: [0.0, 0.0, 1.0] }, 4, 0.5),
            (6, ConstraintKind::RestAim { axis: [0.0, -1.0, 0.0] }, 3, 1.0),
        ]
    );
    assert_eq!(a.constraints[1].rest, a.hierarchy.nodes[5].rest);
    let skipped = imported
        .warnings
        .iter()
        .filter(|w| w.contains("unusable VRMC_node_constraint"))
        .count();
    assert_eq!(skipped, 2, "{:?}", imported.warnings);

    let MaterialModel::Toon(t) = &a.materials[0].model else {
        panic!("not toon")
    };
    assert_eq!((t.shade_color, t.outline.unwrap().width), ([0.2, 0.3, 0.4], 0.002));
}

#[test]
fn native_dynamics_keep_hands_and_touch() {
    let mut a = civbb_corpus::generate(&civbb_corpus::bloated());
    let node = a.dynamics.chains[0].root;
    a.dynamics.chains[0].touch = civbb_format::dynamics::Touch {
        own: true,
        others: true,
    };
    a.dynamics.global = vec![civbb_format::dynamics::Collider {
        node,
        shape: civbb_format::dynamics::Shape::Sphere { radius: 0.05 },
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        inside: false,
    }];
    let glb = civbb_corpus::gltf::to_source_glb(&a);
    let back = import(&glb, &Limits::default(), no_files).expect("imports").avatar;
    assert_eq!(back.dynamics, a.dynamics);
}
