//! Unity dialect 1 (ADR 0085): the exporter's `X_*` extensions as format v25 wrote them, frozen in
//! `tests/fixtures/unity-dialect-1*.gltf` (generated content covering every variant of every `X_*` part). The
//! fixtures never change; the native model they import to is pinned by `tests/golden/unity-dialect-1*.json`, which
//! `CIVBB_BLESS=1` rewrites after an intended change to the native model. A native change that the importer does not
//! lower fails here instead of silently changing what existing exports read as.

use std::path::Path;

use base64::Engine;
use civbb_anim::action::coerce;
use civbb_anim::curve::eval;
use civbb_anim::material::to_linear;
use civbb_format::Document;
use civbb_format::animator::{
    Action, BodyPart, EntryOp, Key, Layer, Mask, MeshProperty, NodeProperty, Target, Unwritten,
};
use civbb_format::constraint::ConstraintField;
use civbb_format::material::{MaterialField, MaterialModel};
use civbb_format::math::Vec3;
use civbb_format::state::{EntryKind, Range, SyncMode};
use civbb_pipeline::gltf_import::{Limits, import};
use serde_json::{Value, json};

fn no_files(_: &str) -> Option<Vec<u8>> {
    None
}

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn unity_dialect_1_imports_to_its_golden() {
    for name in ["unity-dialect-1", "unity-dialect-1-eye-bones"] {
        let imported = import(&fixture(&format!("{name}.gltf")), &Limits::default(), no_files)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let got = json!({"avatar": imported.avatar, "warnings": imported.warnings});
        let text = serde_json::to_string_pretty(&got).unwrap() + "\n";
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.json"));
        if std::env::var_os("CIVBB_BLESS").is_some() {
            std::fs::write(&path, &text).unwrap();
        }
        // Compared as text: parsing floats back is not exact without serde_json's `float_roundtrip`.
        let golden = std::fs::read_to_string(&path).expect("golden missing: run with CIVBB_BLESS=1");
        assert!(
            text == golden.replace("\r\n", "\n"),
            "{name} imports differently from {}:\n{text}",
            path.display()
        );
    }
}

#[test]
fn unity_dialect_versions_are_checked() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    let with = |doc: &mut Value, extras: Value| {
        doc["asset"]["extras"] = extras;
        import(&serde_json::to_vec(doc).unwrap(), &Limits::default(), no_files)
    };
    with(&mut doc, json!({"civbb_unity_dialect": 1})).expect("dialect 1 named");
    with(&mut doc, json!({"other": true})).expect("absent means 1");
    for bad in [json!(2), json!(0), json!("1")] {
        let err = with(&mut doc, json!({"civbb_unity_dialect": bad}))
            .err()
            .unwrap_or_else(|| panic!("{bad} accepted"));
        assert!(err.to_string().contains("civbb_unity_dialect"), "{err}");
    }
}

/// VRChat adds its Additive playable layer to those below, which the dialect does not say (ADR 0197). Other groups, and
/// one without layers, write no blending, so that a package without an additive controller stays as it was.
#[test]
fn the_group_named_additive_adds() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    let groups = &mut doc["extensions"]["X_animator"]["animator"]["groups"];
    groups[1]["name"] = json!("Additive");
    groups
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "Additive", "weight": 1.0}));
    let imported = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap();
    let groups = serde_json::to_value(imported.avatar.animator.unwrap().groups).unwrap();
    assert_eq!(
        groups,
        json!([
            {"name": "Base", "weight": 1.0},
            {"name": "Additive", "weight": 0.75, "blending": "additive"},
            {"name": "Additive", "weight": 1.0},
        ])
    );
}

/// Without a mask on its first layer FX moves no muscle, whatever its layers' own masks say; objects it still moves. A layer
/// that has nothing to do with muscles gets no mask, which would keep its toggle from being collapsed (ADR 0262).
#[test]
fn fx_without_a_mask_moves_no_muscles() {
    let layers = |first: Value, group: &str| {
        let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
        let animator = &mut doc["extensions"]["X_animator"]["animator"];
        animator["groups"][1]["name"] = json!(group);
        let state = &animator["layers"][0]["state_machine"]["states"][0];
        let layer = |name: &str, state_name: &str, motion: Value, on: bool, mask: Value| {
            let mut s = state.clone();
            s["name"] = json!(state_name);
            s["motion"] = motion;
            s["write_defaults"] = json!(on);
            s["transitions"] = json!([]);
            let machine =
                json!({"states": [s], "default_state": 0, "entry_transitions": [], "any_state_transitions": []});
            json!({"name": name, "group": 1, "weight": 1.0, "blending": "Override", "mask": mask, "state_machine": machine})
        };
        let tree = json!({"BlendTree": {"kind": "Direct", "children": [{"motion": {"Clip": 0}, "threshold": 0.0,
            "position": [0.0, 0.0], "direct_param": 1, "time_scale": 1.0, "cycle_offset": 0.0, "mirror": false}], "normalize": false}});
        let own = json!({"body_parts": ["LeftArm"], "transforms": ["Prop"]});
        animator["layers"] = json!([
            layer("None", "(empty)", Value::Null, false, first),
            layer("Toggle", "On", json!({"Clip": 1}), false, Value::Null),
            layer("Muscles", "Pose", json!({"Clip": 0}), true, own),
            layer("Tree", "Pose", tree, true, Value::Null),
            layer("Freezes", "Off", Value::Null, false, Value::Null),
        ]);
        let imported = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap();
        let prop = imported.avatar.hierarchy.nodes.iter().position(|n| n.name == "Prop");
        (imported.avatar.animator.unwrap().layers, prop.unwrap() as u32)
    };
    let (fx, prop) = layers(Value::Null, "FX");
    // A layer without states, as older exports write it, writes nothing.
    assert_eq!(fx[0].state_machine.states[0].unwritten, Unwritten::Rest);
    assert_eq!(fx[4].state_machine.states[0].unwritten, Unwritten::Hold);
    let none = |transforms| {
        Some(Mask {
            body_parts: vec![],
            transforms,
        })
    };
    let masks: Vec<_> = fx.into_iter().map(|l| l.mask).collect();
    assert_eq!(masks, [None, None, none(Some(vec![prop])), none(None), none(None)]);

    let left = |l: &Layer| l.mask.as_ref().is_some_and(|m| m.body_parts == [BodyPart::LeftArm]);
    let (masked, _) = layers(json!({"body_parts": ["LeftArm"], "transforms": null}), "FX");
    assert!(left(&masked[2]) && masked[3].mask.is_none(), "FX with a mask keeps it");
    let (gesture, _) = layers(Value::Null, "Gesture");
    assert!(
        left(&gesture[2]) && gesture[3].mask.is_none(),
        "only FX has the default"
    );
}

/// Dialect 1's parameters lower to state entries (ADR 0088, #115): the animator's first, in order, then expression
/// parameters it lacks; an expression parameter's default starts the entry, the animator's stays its `rest`; the
/// animator's type holds and picks the range; unknown names in the menu and receivers reference nothing.
#[test]
fn unity_parameters_lower_to_state_entries() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    let ext = &mut doc["extensions"];
    ext["X_animator"]["animator"]["parameters"][1]["default"] = json!(0.0); // Speed: 0.5 in the expressions
    let expression = &mut ext["X_expressions"]["parameters"];
    expression[1]["kind"] = json!("Float"); // Count: an int in the animator
    expression
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "Extra", "kind": "Int", "default": 2.0, "saved": false, "synced": true}));
    ext["X_expressions"]["menu"]["controls"][0]["parameter"] = json!("Nope");
    ext["X_contacts"]["receivers"][0]["parameter"] = json!("");
    let a = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files)
        .unwrap()
        .avatar;
    let e = &a.state.entries;
    let names: Vec<&str> = e.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Toggle", "Speed", "Count", "Fire", "X", "Y", "Mirror", "Extra"]);
    assert_eq!((e[1].default, e[1].rest), (0.5, Some(0.0)));
    assert_eq!((e[0].default, e[0].rest), (1.0, None));
    assert_eq!(e[2].kind, EntryKind::Int);
    assert_eq!(
        (e[7].kind, e[7].default, e[7].sync, e[7].external),
        (EntryKind::Int, 2.0, SyncMode::Owner, true)
    );
    assert!(!e[3].external && e[3].sync == SyncMode::None);
    // VRChat's types lower exactly (ADR 0098): ints 0..255, floats -1..1 in 8 bits; animator-only ones unranged.
    assert_eq!(e[7].range, Some(Range::Int { min: 0, max: 255 }));
    assert_eq!(e[7].sync_bits(), 8);
    let speed = Range::Float {
        min: -1.0,
        max: 1.0,
        bits: 8,
    };
    assert_eq!((e[1].range, e[1].sync_bits()), (Some(speed), 8));
    assert_eq!(e[3].range, None);
    assert_eq!(
        a.avatar().unwrap().expressions.as_ref().unwrap().menu.controls[0].parameter,
        None
    );
    assert_eq!(a.contacts.receivers[0].parameter, None);
}

/// The expression's type decides what is sent, whatever type the animator gives the parameter (ADR 0193): others decode
/// the value that the wearer has, for the bits VRChat charges.
#[test]
fn a_parameter_of_two_types_syncs_what_its_expression_holds() {
    let entry = |kind: &str, expression: &str| {
        let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
        let ext = &mut doc["extensions"];
        (ext["X_animator"]["animator"]["parameters"].as_array_mut().unwrap())
            .push(json!({"name": "Mixed", "kind": kind, "default": 0.0}));
        (ext["X_expressions"]["parameters"].as_array_mut().unwrap())
            .push(json!({"name": "Mixed", "kind": expression, "default": 0.0, "saved": true, "synced": true}));
        let a = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files);
        let state = a.unwrap().avatar.state;
        let i = state.find("Mixed").unwrap();
        state.entries[i as usize].clone()
    };
    for (kind, expression, bits, values) in [
        ("Float", "Int", 8, &[0.0, 1.0, 3.0, 200.0, 255.0][..]),
        ("Float", "Bool", 1, &[0.0, 1.0]),
        ("Int", "Float", 2, &[-1.0, 0.0, 0.4, 0.6, 1.0]),
        ("Int", "Bool", 1, &[0.0, 1.0]),
        ("Bool", "Int", 1, &[0.0, 1.0, 3.0]),
        ("Bool", "Float", 1, &[-1.0, 0.0, 0.5]),
    ] {
        let e = entry(kind, expression);
        assert_eq!(e.sync_bits(), bits, "{expression} on {kind}");
        for &v in values {
            // As the wearer's animator holds it.
            let own = coerce(e.kind, v);
            assert_eq!(e.decode(e.encode(own)), own, "{expression} {v} on {kind}");
        }
    }
}

/// A driver's operation on a parameter that does not exist is an error, not a panic.
#[test]
fn a_driver_of_a_missing_parameter_is_refused() {
    for op in [
        json!({"Set": {"param": 1000, "value": 1.0}}),
        json!({"Copy": {"src": 0, "dst": 1000, "remap": null}}),
    ] {
        let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
        let ops = &mut doc["extensions"]["X_animator"]["animator"]["layers"][0]["state_machine"]["states"][1]["behaviours"]
            [0]["ParameterDriver"]["ops"];
        ops.as_array_mut().unwrap().push(op);
        let error = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap_err();
        assert!(error.to_string().contains("1000"), "{error}");
    }
}

/// VRChat's built-ins lower to platform values (ADR 0096): renamed into `platform/`, keeping the animator's type,
/// never synced, saved or external even when an expression parameter declares one; the menu and drivers no longer
/// write them, and every reference by index still reads them.
#[test]
fn vrchat_builtins_lower_to_platform_values() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    let ext = &mut doc["extensions"];
    let params = ext["X_animator"]["animator"]["parameters"].as_array_mut().unwrap();
    params.push(json!({"name": "Grounded", "kind": "Float", "default": 0.0})); // 7
    params.push(json!({"name": "GestureLeft", "kind": "Int", "default": 0.0})); // 8
    let ops = &mut ext["X_animator"]["animator"]["layers"][0]["state_machine"]["states"][1]["behaviours"][0]["ParameterDriver"]
        ["ops"];
    let before = ops.as_array().unwrap().len();
    let ops = ops.as_array_mut().unwrap();
    ops.push(json!({"Set": {"param": 7, "value": 1.0}}));
    ops.push(json!({"Copy": {"src": 8, "dst": 0, "remap": null}}));
    (ext["X_expressions"]["parameters"].as_array_mut().unwrap())
        .push(json!({"name": "InStation", "kind": "Bool", "default": 0.0, "saved": true, "synced": true}));
    ext["X_expressions"]["menu"]["controls"][0]["parameter"] = json!("InStation");
    let imported = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap();
    let a = imported.avatar;
    civbb_format::validate(&a, &civbb_format::Caps::default(), |_| true).unwrap();

    let e = &a.state.entries;
    let names: Vec<&str> = e.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names[7..],
        ["platform/grounded", "platform/gesture_left", "platform/in_station"]
    );
    assert_eq!((e[7].kind, e[8].kind), (EntryKind::Float, EntryKind::Int));
    assert!(
        e[7..]
            .iter()
            .all(|e| e.sync == SyncMode::None && !e.saved && !e.external)
    );
    assert_eq!(
        a.avatar().unwrap().expressions.as_ref().unwrap().menu.controls[0].parameter,
        None
    );
    let state = &a.animator.unwrap().layers[0].state_machine.states[1];
    let Action::Entries { ops, .. } = &state.actions[0] else {
        panic!("not a driver")
    };
    assert_eq!(
        ops.len(),
        before + 1,
        "the write to Grounded is dropped, the read of GestureLeft kept"
    );
    assert!(matches!(ops[before], EntryOp::Copy { src: 8, dst: 0, .. }));
    assert!(
        imported.warnings.iter().any(|w| w.contains("1 driver operations")),
        "{:?}",
        imported.warnings
    );
}

/// Dialect 1's curve bindings resolve to typed targets by path (ADR 0089, #119): the node with the path (sibling names
/// are unique after import), the mesh on it, a shape by name, an entry by name, the first constraint of a type on the
/// node. Bindings that resolve to nothing are reported per reason and dropped; mask paths become nodes.
#[test]
fn unity_bindings_resolve_by_path_or_are_dropped() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    let x = &mut doc["extensions"]["X_animator"];
    (x["animator"]["parameters"].as_array_mut().unwrap())
        .push(json!({"name": "Grounded", "kind": "Float", "default": 0.0}));
    let key = json!([{"time": 0.0, "value": 1.0, "in_tangent": 0.0, "out_tangent": 0.0}]);
    let curves = x["clips"][1]["curves"].as_array_mut().unwrap();
    curves.clear();
    for (path, property) in [
        ("Body", json!({"BlendShape": "v_aa"})),
        ("Body", json!("Active")),
        ("C1", json!({"Constraint": {"kind": "Rotation", "field": "Weight"}})),
        ("Nope", json!("Active")),
        ("Hips", json!("RendererEnabled")),
        ("Body", json!({"BlendShape": "Nope"})),
        ("", json!({"Parameter": "Nope"})),
        ("", json!({"Parameter": "Grounded"})),
        ("C1", json!({"Constraint": {"kind": "Aim", "field": "Weight"}})),
    ] {
        curves.push(json!({"binding": {"path": path, "property": property}, "keys": key}));
    }
    let imported = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap();
    let a = &imported.avatar;
    let body = a.hierarchy.nodes.iter().position(|n| n.name == "Body").unwrap() as u32;
    let targets: Vec<&Target> = a.clips.last().unwrap().curves.iter().map(|c| &c.target).collect();
    assert_eq!(
        targets,
        [
            &Target::Mesh {
                mesh: 0,
                property: MeshProperty::Weight { shape: 0 }
            },
            &Target::Node {
                node: body,
                property: NodeProperty::Active
            },
            &Target::Constraint {
                constraint: 1,
                field: ConstraintField::Weight
            },
        ]
    );
    let dropped: Vec<&str> = (imported.warnings.iter())
        .filter_map(|w| w.strip_prefix("X_animator: "))
        .collect();
    assert_eq!(
        dropped,
        [
            "1 curves dropped: no mesh at path",
            "1 curves dropped: no node at path",
            "1 curves dropped: no such blendshape",
            "1 curves dropped: no such constraint on the node",
            "1 curves dropped: no such parameter",
            "1 curves dropped: unsupported component property",
            "1 curves dropped: writes a platform value",
        ]
    );
    let mask = a.animator.as_ref().unwrap().layers[1].mask.as_ref().unwrap();
    let names: Vec<&str> = (mask.transforms.as_ref().unwrap().iter())
        .map(|&n| a.hierarchy.nodes[n as usize].name.as_str())
        .collect();
    assert_eq!(names, ["Body", "Prop"]);
}

/// Unity material curves lower to native fields (ADR 0099): smoothness to roughness, colours flagged sRGB, the
/// V-up texture offset to the stored one (`1 - v_scale - v_offset`, the V scale 0 where no curve animates it), and
/// the components of an animated field that no curve animates baked as 0 into the renderer's material.
#[test]
fn unity_material_curves_lower_to_native_fields() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    let x = &mut doc["extensions"]["X_animator"];
    let key = |v: f32| json!([{"time": 0.0, "value": v, "in_tangent": 0.5, "out_tangent": 0.5}]);
    let curves = x["clips"][1]["curves"].as_array_mut().unwrap();
    curves.clear();
    for (name, v) in [
        ("_Glossiness", 0.25),
        ("_Color.g", 0.5),
        ("_MainTex_ST.w", 0.25),
        ("_EmissionColor.a", 1.0),
        ("_Color", 1.0),
        ("_Nope", 1.0),
    ] {
        curves.push(json!({"binding": {"path": "Body", "property": {"Material": name}}, "keys": key(v)}));
    }
    let imported = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap();
    let a = &imported.avatar;
    let material = |field, component, srgb| Target::Mesh {
        mesh: 0,
        property: MeshProperty::Material { field, component, srgb },
    };
    let got: Vec<(Target, f32, f32)> = (a.clips.last().unwrap().curves.iter())
        .map(|c| (c.target.clone(), c.keys[0].value, c.keys[0].out_tangent))
        .collect();
    assert_eq!(
        got,
        [
            (material(MaterialField::Roughness, 0, false), 0.75, -0.5),
            (material(MaterialField::BaseColor, 1, true), 0.5, 0.5),
            (material(MaterialField::BaseColorTransform, 3, false), 0.75, -0.5),
        ]
    );
    let dropped: Vec<&str> = (imported.warnings.iter())
        .filter_map(|w| w.strip_prefix("X_animator: "))
        .collect();
    assert_eq!(
        dropped,
        [
            "2 curves dropped: no such material field component",
            "1 curves dropped: unknown material property",
            "1 curves dropped: unsupported component property", // another clip's
        ]
    );
    // `_Color.g` here and `_Color.r` in the other clip: Unity writes blue and alpha as 0.
    let MaterialModel::Pbr(p) = &a.materials[a.meshes[0].submeshes[0].material as usize].model else {
        panic!("a PBR material");
    };
    assert_eq!(p.base_color, [1.0, 1.0, 0.0, 0.0]);
}

/// The dialect fixture with `x` as the `X_toon_material` of `Body`'s material, a `Twin` renderer sharing that material,
/// and the material curves `names` on `Body` (clip `All` also animates its `_Color.r`).
fn curves_on_a_shared_material(x: &Value, names: &[&str]) -> Document {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    doc["materials"][0]["extensions"] = json!({"X_toon_material": x});
    doc["extensionsUsed"]
        .as_array_mut()
        .unwrap()
        .push(json!("X_toon_material"));
    let mut twin = doc["meshes"][0].clone();
    twin["name"] = json!("Twin");
    doc["meshes"].as_array_mut().unwrap().push(twin);
    let nodes = doc["nodes"].as_array_mut().unwrap();
    nodes.push(json!({"name": "Twin", "mesh": 1}));
    let twin = nodes.len() - 1;
    nodes[0]["children"].as_array_mut().unwrap().push(json!(twin));
    let key = json!([{"time": 0.0, "value": 1.0, "in_tangent": 0.0, "out_tangent": 0.0}]);
    let curves = (names.iter())
        .map(|n| json!({"binding": {"path": "Body", "property": {"Material": n}}, "keys": key}))
        .collect();
    doc["extensions"]["X_animator"]["clips"][1]["curves"] = Value::Array(curves);
    import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files)
        .unwrap()
        .avatar
}

/// The emission and shade colour of the first material of the renderer called `name`.
fn emission_and_shade(a: &Document, name: &str) -> [Vec3; 2] {
    let mesh = a.meshes.iter().find(|m| m.name == name).unwrap();
    let MaterialModel::Toon(t) = &a.materials[mesh.submeshes[0].material as usize].model else {
        panic!("a toon material");
    };
    [t.emission.unwrap().color, t.shade_color]
}

fn close(a: Vec3, b: Vec3) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
}

/// Unity converts the saved value of an `[HDR]` colour from gamma once a curve binds it (0.5 renders 0.214) and passes
/// it as saved otherwise (ADRs 0067, 0173); plain colours are converted either way.
#[test]
fn hdr_colours_are_converted_only_where_a_curve_binds_them() {
    let half = 0.214_041_14; // 0.5 from gamma
    let uts2 = json!({
        "shader": "UnityChanToonShader/Toon_DoubleShadeWithFeather", "floats": {"_utsVersion": 2},
        "colors": {"_Emissive_Color": [0.5, 5.0, 0.0, 1], "_1st_ShadeColor": [0.5, 0.5, 0.5, 1]},
    });
    let saved = [0.5, 5.0, 0.0];
    let shade = |a: &Document, name: &str| emission_and_shade(a, name)[1];
    let emission = |a: &Document, name: &str| emission_and_shade(a, name)[0];

    let unbound = curves_on_a_shared_material(&uts2, &[]);
    assert_eq!([emission(&unbound, "Body"), emission(&unbound, "Twin")], [saved; 2]);
    let plain = shade(&unbound, "Body");

    let rgb = ["_Emissive_Color.r", "_Emissive_Color.g", "_Emissive_Color.b"];
    let shades = ["_1st_ShadeColor.r", "_1st_ShadeColor.g", "_1st_ShadeColor.b"];
    let bound = curves_on_a_shared_material(&uts2, &[&rgb[..], &shades].concat());
    let body = emission(&bound, "Body");
    assert!(close(body, [half, to_linear(5.0), 0.0]), "{body:?}");
    assert_eq!(emission(&bound, "Twin"), saved, "no curve binds this renderer");
    assert_eq!([shade(&bound, "Body"), shade(&bound, "Twin")], [plain; 2]);
    // The runtime's default is the saved value, in the curve's units.
    let b = civbb_anim::bind(&bound).bindings;
    let default = |field, component| {
        let t = civbb_anim::Target::Material(0, field, component, true);
        b.defaults[b.targets.iter().position(|x| *x == t).unwrap()]
    };
    let defaults = [0, 1, 2].map(|c| default(MaterialField::Emission, c));
    assert!(close(defaults, saved), "{defaults:?}");

    // A component no curve animates is 0 (ADR 0067).
    let red = emission(&curves_on_a_shared_material(&uts2, &rgb[..1]), "Body");
    assert!(close(red, [half, 0.0, 0.0]), "{red:?}");

    // The shader's own factors stay outside the conversion.
    let poiyomi = json!({
        "shader": "Hidden/.poiyomi/Poiyomi Toon/Body", "floats": {"_EnableEmission": 1, "_EmissionStrength": 3},
        "colors": {"_EmissionColor": [0.5, 0.5, 0.5, 1]},
    });
    let names = ["_EmissionColor.r", "_EmissionColor.g", "_EmissionColor.b"];
    let bound = curves_on_a_shared_material(&poiyomi, &names);
    let body = emission(&bound, "Body");
    assert!(close(body, [half * 3.0; 3]), "{body:?}");
    assert_eq!(emission(&bound, "Twin"), [1.5; 3]);

    // MToon's is `[HDR]` too, and so is its rim.
    let mtoon = json!({
        "shader": "VRM/MToon", "floats": {"_MToonVersion": 38},
        "colors": {"_EmissionColor": [0.5, 0.5, 0.5, 1], "_RimColor": [0.5, 0.5, 0.5, 1]},
    });
    let rim = |a: &Document, name: &str| {
        let mesh = a.meshes.iter().find(|m| m.name == name).unwrap();
        let material = &a.materials[mesh.submeshes[0].material as usize];
        let [r, g, b, _] = civbb_anim::material::get(material, MaterialField::RimColor).unwrap();
        [r, g, b]
    };
    let bound = curves_on_a_shared_material(&mtoon, &names);
    let body = emission(&bound, "Body");
    assert!(close(body, [half; 3]), "{body:?}");
    assert_eq!(emission(&bound, "Twin"), [0.5; 3]);
    assert_eq!(rim(&bound, "Body"), [0.5; 3], "only the emission is bound");
    let bound = curves_on_a_shared_material(&mtoon, &["_RimColor.r", "_RimColor.g", "_RimColor.b"]);
    assert!(close(rim(&bound, "Body"), [half; 3]), "{:?}", rim(&bound, "Body"));
    assert_eq!((rim(&bound, "Twin"), emission(&bound, "Body")), ([0.5; 3], [0.5; 3]));
}

/// The dialect fixture with `materials` as the `X_toon_material`s of `Body`'s submeshes, played with the `clips`' material
/// curves on `Body` (one clip each), and the warnings about emission.
pub(crate) fn emission_clips(materials: &[Value], clips: &[Value]) -> (Document, Vec<String>) {
    import_emission(&emission_file(materials, clips))
}

/// The file [`emission_clips`] imports.
pub(crate) fn emission_file(materials: &[Value], clips: &[Value]) -> Value {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    doc["extensionsUsed"]
        .as_array_mut()
        .unwrap()
        .push(json!("X_toon_material"));
    // A gradient of one colour: linear 0.214, 1, 0.
    let mut png = std::io::Cursor::new(Vec::new());
    let image = image::RgbImage::from_pixel(1, 1, image::Rgb([128, 255, 0]));
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = base64::engine::general_purpose::STANDARD.encode(png.get_ref());
    doc["images"] = json!([{"uri": format!("data:image/png;base64,{png}")}]);
    doc["textures"] = json!([{"source": 0}]);
    let primitive = doc["meshes"][0]["primitives"][0].clone();
    let mut primitives = Vec::new();
    for (i, x) in materials.iter().enumerate() {
        let list = doc["materials"].as_array_mut().unwrap();
        list.push(json!({"name": format!("M{i}"), "extensions": {"X_toon_material": x}}));
        let mut primitive = primitive.clone();
        primitive["material"] = json!(list.len() - 1);
        primitives.push(primitive);
    }
    doc["meshes"][0]["primitives"] = Value::Array(primitives);
    let list = doc["extensions"]["X_animator"]["clips"].as_array_mut().unwrap();
    let base = list[1].clone();
    list.truncate(1);
    for curves in clips {
        let mut clip = base.clone();
        let curve = |(name, keys): (&String, &Value)| json!({"binding": {"path": "Body", "property": {"Material": name}}, "keys": keys});
        clip["curves"] = curves.as_object().unwrap().iter().map(curve).collect();
        list.push(clip);
    }
    // The fixture's animator names its two clips.
    let short = 2usize.saturating_sub(list.len());
    list.extend(vec![base; short]);
    doc
}

/// `doc`, and the warnings about emission.
pub(crate) fn import_emission(doc: &Value) -> (Document, Vec<String>) {
    let mut i = import(&serde_json::to_vec(doc).unwrap(), &Limits::default(), no_files).unwrap();
    i.warnings
        .retain(|w| w.contains("emission") || w.contains("curves dropped: no such material"));
    (i.avatar, i.warnings)
}

/// The emission colour of `Body`'s first material `t` seconds into the clip after the fixture's own, as the runtime shows it.
fn emission_at(a: &Document, clip: usize, t: f32) -> Vec3 {
    let stored = emission_and_shade(a, "Body")[0];
    std::array::from_fn(|c| {
        let curve = |x: &&civbb_format::animator::Curve| {
            matches!(x.target, Target::Mesh { mesh: 0, property: MeshProperty::Material { field: MaterialField::Emission,
                component, .. } } if component as usize == c)
        };
        match a.clips[1 + clip].curves.iter().find(curve) {
            Some(x) => {
                let srgb = matches!(
                    x.target,
                    Target::Mesh {
                        property: MeshProperty::Material { srgb: true, .. },
                        ..
                    }
                );
                let v = eval(&x.keys, t);
                if srgb { to_linear(v) } else { v }
            }
            None => stored[c],
        }
    })
}

/// The largest distance between what the clip shows over two seconds and `want`.
fn emission_off(a: &Document, clip: usize, want: impl Fn(f32) -> Vec3) -> f32 {
    let off = |i: u16| {
        let t = f32::from(i) / 1000.0;
        let (got, want) = (emission_at(a, clip, t), want(t));
        (0..3).map(|c| (got[c] - want[c]).abs()).fold(0.0, f32::max)
    };
    (0..=2000).map(off).fold(0.0, f32::max)
}

pub(crate) fn flat_key(value: f32) -> Value {
    json!([{"time": 0.0, "value": value, "in_tangent": 0.0, "out_tangent": 0.0}])
}

fn poiyomi(color: [f32; 4], strength: f32) -> Value {
    json!({"shader": "Hidden/.poiyomi/Poiyomi Toon/Body", "floats": {"_EnableEmission": 1, "_EmissionStrength": strength},
        "colors": {"_EmissionColor": color}})
}

/// Unity shows an animated emission as the colour from gamma times Poiyomi's strength (ADR 0203).
#[test]
fn animated_emission_keeps_poiyomis_strength() {
    let slope =
        |time: f32, value: f32, s: f32| json!({"time": time, "value": value, "in_tangent": s, "out_tangent": s});
    let names = ["_EmissionColor.r", "_EmissionColor.g", "_EmissionColor.b"];
    let rgb = |keys: [Value; 3]| Value::Object(names.iter().map(|n| n.to_string()).zip(keys).collect());
    let steps = json!([{"time": 0.0, "value": 0.2, "in_tangent": null, "out_tangent": null},
        {"time": 1.0, "value": 2.0, "in_tangent": null, "out_tangent": null}]);
    let rising = json!([slope(0.0, 0.0, 0.0), slope(1.5, 1.0, 0.0)]);
    let read = |v: &Value| serde_json::from_value::<Vec<Key>>(v.clone()).unwrap();
    for strength in [3.0, 0.3, 1.0] {
        let x = [poiyomi([0.5, 0.5, 0.5, 1.0], strength)];
        let curves = rgb([flat_key(0.5), steps.clone(), rising.clone()]);
        let (a, lost) = emission_clips(&x, &[curves]);
        assert!(lost.is_empty(), "{lost:?}");
        let shown = |t: f32| {
            let c = [0.5, eval(&read(&steps), t), eval(&read(&rising), t)];
            c.map(|c| to_linear(c) * strength)
        };
        let mut keys = emission_at(&a, 0, 0.0);
        assert!(close(keys, shown(0.0)), "{keys:?}");
        keys = emission_at(&a, 0, 1.5);
        assert!(
            keys.iter().zip(shown(1.5)).all(|(a, b)| (a - b).abs() < 1e-4),
            "{keys:?}"
        );
        // Between the keys of a moving colour, within a fiftieth of the strength.
        let off = emission_off(&a, 0, shown);
        assert!(off < 0.02 * strength, "strength {strength}: {off}");
        // The default is the saved colour, also from gamma now.
        let stored = emission_and_shade(&a, "Body")[0];
        assert!(close(stored, [to_linear(0.5) * strength; 3]), "{stored:?}");
    }

    // The strength alone: the colour stays as saved, which `[HDR]` ones reach the shader as. Exact.
    let pulse = json!([slope(0.0, 0.0, 1.0), slope(0.7, 3.0, 0.0), slope(1.5, 1.0, -2.0)]);
    let strength = |t: f32| eval(&read(&pulse), t);
    let x = [poiyomi([0.5, 2.0, 0.0, 1.0], 3.0)];
    let (a, lost) = emission_clips(&x, &[json!({"_EmissionStrength": pulse})]);
    assert!(lost.is_empty(), "{lost:?}");
    let off = emission_off(&a, 0, |t| [0.5, 2.0, 0.0].map(|c| c * strength(t)));
    assert!(off < 1e-5, "{off}");
    assert_eq!(emission_and_shade(&a, "Body")[0], [1.5, 6.0, 0.0]);

    // Both, keyed at different times: exact where the colour rests or steps. A clip with the strength alone holds the
    // default colour, which the other clip binds.
    let mut both = rgb([flat_key(0.5), steps.clone(), flat_key(1.0)]);
    both["_EmissionStrength"] = pulse.clone();
    let mut moving = rgb([rising.clone(), rising.clone(), rising.clone()]);
    let stronger = json!([slope(0.0, 1.0, 0.0), slope(1.5, 3.0, 0.0)]);
    moving["_EmissionStrength"] = stronger.clone();
    let (a, lost) = emission_clips(&x, &[both, json!({"_EmissionStrength": pulse}), moving]);
    assert!(lost.is_empty(), "{lost:?}");
    let off = emission_off(&a, 0, |t| {
        [0.5, eval(&read(&steps), t), 1.0].map(|c| to_linear(c) * strength(t))
    });
    assert!(off < 1e-4, "{off}");
    let off = emission_off(&a, 1, |t| [0.5, 2.0, 0.0].map(|c| to_linear(c) * strength(t)));
    assert!(off < 1e-4, "{off}");
    // Both moving.
    let off = emission_off(&a, 2, |t| {
        [to_linear(eval(&read(&rising), t)) * eval(&read(&stronger), t); 3]
    });
    assert!(off < 0.02, "{off}");
}

/// lilToon's alpha multiplies its emission's curves, its gradient stays on the material; the alpha is part of the colour, so Unity writes it with the colour.
#[test]
fn animated_emission_keeps_liltoons_alpha() {
    let x = json!({"shader": "lilToon", "floats": {"_UseEmission": 1, "_EmissionUseGrad": 1},
        "colors": {"_EmissionColor": [1, 1, 1, 0.5]}, "textures": {"_EmissionGradTex": {"index": 0, "scale_offset": [1, 1, 0, 0]}}});
    let clip = |alpha: Option<f32>| {
        let mut c = json!({"_EmissionColor.r": flat_key(0.5), "_EmissionColor.g": flat_key(2.0), "_EmissionColor.b": flat_key(1.0)});
        if let Some(a) = alpha {
            c["_EmissionColor.a"] = flat_key(a);
        }
        c
    };
    let shown = |alpha: f32| [to_linear(0.5) * alpha, to_linear(2.0) * alpha, alpha];
    let near = |a: Vec3, b: Vec3| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
    // The saved alpha, another one, and a clip that leaves it to the default because the other has it.
    for alpha in [0.5, 0.25] {
        let (a, lost) = emission_clips(std::slice::from_ref(&x), &[clip(Some(alpha)), clip(None)]);
        assert!(lost.is_empty(), "{lost:?}");
        assert!(
            near(emission_at(&a, 0, 0.0), shown(alpha)),
            "{:?}",
            emission_at(&a, 0, 0.0)
        );
        assert!(
            near(emission_at(&a, 1, 0.0), shown(0.5)),
            "{:?}",
            emission_at(&a, 1, 0.0)
        );
    }
    // No clip animates the alpha: Unity writes it as 0 (ADR 0067).
    let (a, _) = emission_clips(&[x], &[clip(None)]);
    assert_eq!(
        [emission_at(&a, 0, 0.0), emission_and_shade(&a, "Body")[0]],
        [[0.0; 3]; 2]
    );
}

/// A curve drives a whole renderer, a strength is one material's: where the materials differ, it is reported.
#[test]
fn emission_strengths_that_differ_within_a_renderer_are_reported() {
    let colour = json!({"_EmissionColor.r": flat_key(1.0)});
    let strength = json!({"_EmissionStrength": flat_key(2.0)});
    let (white, red) = ([1.0; 4], [1.0, 0.0, 0.0, 1.0]);
    let warnings = |a: Value, b: Value, clip: &Value| emission_clips(&[a, b], std::slice::from_ref(clip)).1;
    let none: [&str; 0] = [];
    assert_eq!(warnings(poiyomi(white, 3.0), poiyomi(red, 3.0), &colour), none);
    assert_eq!(
        warnings(poiyomi(white, 3.0), poiyomi(red, 1.0), &colour),
        ["renderer `Body`: its materials' emission strengths differ; while animated, all have the first one's"]
    );
    assert_eq!(warnings(poiyomi(white, 3.0), poiyomi(white, 1.0), &strength), none);
    assert_eq!(
        warnings(poiyomi(white, 3.0), poiyomi(red, 3.0), &strength),
        ["renderer `Body`: animated _EmissionStrength dropped: its materials' emission colours differ"]
    );
}

/// MToon 0.x's shade shift and toony each move both of the model's: lit from `n . l` = shift to `lerp(1, shift, toony)`,
/// which 1.0 writes as `toony - 1 - shift` to `1 - toony - shift`.
#[test]
fn mtoon0_shade_curves_drive_both_native_fields() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    doc["materials"][0]["extensions"] = json!({"X_toon_material": {
        "shader": "VRM/MToon", "floats": {"_ShadeShift": -0.5, "_ShadeToony": 0.9}}});
    doc["extensionsUsed"]
        .as_array_mut()
        .unwrap()
        .push(json!("X_toon_material"));
    let key = |time: f32, value: f32, slope: f32| json!({"time": time, "value": value, "in_tangent": slope, "out_tangent": slope});
    let curve =
        |name: &str, keys: Value| json!({"binding": {"path": "Body", "property": {"Material": name}}, "keys": keys});
    let mut import = |curves: Value| {
        doc["extensions"]["X_animator"]["clips"][1]["curves"] = curves;
        let i = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap();
        let curves = i.avatar.clips.last().unwrap().curves.clone();
        let field = |f| {
            let is = |t: &Target| matches!(t, Target::Mesh { property: MeshProperty::Material { field, .. }, .. } if *field == f);
            curves.iter().find(|c| is(&c.target)).expect("a curve").keys.clone()
        };
        (
            field(MaterialField::ShadeShift),
            field(MaterialField::ShadeToony),
            i.warnings,
        )
    };
    // Where the light starts and ends, and how fast both move, from the native values and back.
    let range = |shift: f32, toony: f32| [toony - 1.0 - shift, 1.0 - toony - shift];
    let slopes = |shift: f32, toony: f32| [toony - shift, -toony - shift];
    let near = |a: [f32; 2], b: [f32; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);

    // One alone: the other holds the material's value.
    let (shift, toony, _) = import(json!([curve("_ShadeShift", json!([key(0.0, 0.2, 1.0)]))]));
    assert!(near(range(shift[0].value, toony[0].value), [0.2, 1.0 - 0.8 * 0.9]));
    assert!(near(slopes(shift[0].in_tangent, toony[0].in_tangent), [1.0, 0.9]));
    let (shift, toony, _) = import(json!([curve("_ShadeToony", json!([key(0.0, 0.4, 1.0)]))]));
    assert!(near(range(shift[0].value, toony[0].value), [-0.5, 1.0 - 1.5 * 0.4]));
    assert!(near(slopes(shift[0].out_tangent, toony[0].out_tangent), [0.0, -1.5]));

    // Both, with a step in one.
    let mut step = key(1.0, 0.5, 0.0);
    step["out_tangent"] = json!(null);
    let shifts = json!([key(0.0, 0.0, 2.0), key(1.0, -1.0, 0.0)]);
    let (shift, toony, _) = import(json!([
        curve("_ShadeToony", json!([key(0.0, 0.5, 1.0), key(1.0, 1.0, 0.0)])),
        curve("_ShadeShift", shifts.clone()),
    ]));
    assert_eq!((shift.len(), toony.len()), (2, 2));
    assert!(near(range(shift[0].value, toony[0].value), [0.0, 0.5]));
    assert!(near(slopes(shift[0].out_tangent, toony[0].out_tangent), [2.0, 0.0])); // 2 * 0.5 - 1 * 1
    assert!(near(range(shift[1].value, toony[1].value), [-1.0, -1.0]));

    // Keyed at different times, compared with Unity's own curves over the whole clip. `at` samples the merged curves;
    // the largest distance is returned.
    let mut merged = |shifts: Value, toonies: Value, keys: usize| {
        let read = |v: &Value| serde_json::from_value::<Vec<Key>>(v.clone()).unwrap();
        let (s, t) = (read(&shifts), read(&toonies));
        let curves = json!([curve("_ShadeToony", toonies), curve("_ShadeShift", shifts)]);
        let (shift, toony, warnings) = import(curves);
        assert!(!warnings.iter().any(|w| w.contains("shade")), "{warnings:?}");
        assert_eq!((shift.len(), toony.len()), (keys, keys));
        let off = |i: u16| {
            let at = f32::from(i) / 1000.0;
            let (s, t) = (eval(&s, at), eval(&t, at));
            let got = range(eval(&shift, at), eval(&toony, at));
            let want = [s, 1.0 + (s - 1.0) * t];
            (got[0] - want[0]).abs().max((got[1] - want[1]).abs())
        };
        (0..=2000).map(off).fold(0.0, f32::max)
    };
    // One moves while the other rests, before its first key or after its last (whose outer tangents say nothing): exact.
    let rising = json!([key(0.2, 0.0, 3.0), key(0.8, -0.6, 2.0)]);
    let off = merged(rising.clone(), json!([key(0.8, 0.9, 5.0), key(1.5, 0.3, -4.0)]), 3);
    assert!(off < 1e-5, "{off}");
    // Both move: the product of two cubics, which one cubic between the keys follows closely.
    let off = merged(
        rising.clone(),
        json!([key(0.0, 0.9, 0.0), key(0.5, 0.6, -0.5), key(1.5, 0.9, 0.2)]),
        5,
    );
    assert!(off < 0.01, "{off}");
    // The shift steps at 0.5 and 1 while the toony moves on; both step at their own times.
    let held = |time: f32, value: f32| json!({"time": time, "value": value, "in_tangent": null, "out_tangent": null});
    let steps = json!([held(0.0, 0.0), held(0.5, -0.5), held(1.0, 0.5)]);
    let off = merged(steps.clone(), json!([key(0.0, 0.1, 0.3), key(1.5, 0.9, 1.0)]), 6);
    assert!(off < 1e-5, "{off}");
    let off = merged(steps, json!([held(0.25, 0.1), held(1.0, 0.9)]), 4);
    assert!(off < 1e-5, "{off}");
}

/// The stored V offset is `1 - scale - offset` of Unity's, whenever either is keyed.
#[test]
fn v_scale_and_offset_curves_may_be_keyed_at_different_times() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    let key = |time: f32, value: f32, slope: Option<f32>| json!({"time": time, "value": value, "in_tangent": slope, "out_tangent": slope});
    // The largest distance from Unity's own curves over the clip, and the number of offset keys.
    let mut off = |scale: Value, offset: Value| {
        let read = |v: &Value| serde_json::from_value::<Vec<Key>>(v.clone()).unwrap();
        let (s, o) = (read(&scale), read(&offset));
        let curve = |name: &str, keys: Value| json!({"binding": {"path": "Body", "property": {"Material": name}}, "keys": keys});
        doc["extensions"]["X_animator"]["clips"][1]["curves"] =
            json!([curve("_MainTex_ST.y", scale), curve("_MainTex_ST.w", offset)]);
        let i = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap();
        assert!(!i.warnings.iter().any(|w| w.contains("V scale")), "{:?}", i.warnings);
        let curves = &i.avatar.clips.last().unwrap().curves;
        let stored = |c: u8| {
            let is = |t: &Target| {
                matches!(t, Target::Mesh { property: MeshProperty::Material { field: MaterialField::BaseColorTransform,
                    component, .. }, .. } if *component == c)
            };
            &curves.iter().find(|x| is(&x.target)).expect("a curve").keys
        };
        let at = |i: u16| {
            let t = f32::from(i) / 1000.0;
            let want = [eval(&s, t), 1.0 - eval(&s, t) - eval(&o, t)];
            let got = [eval(stored(1), t), eval(stored(3), t)];
            (got[0] - want[0]).abs().max((got[1] - want[1]).abs())
        };
        ((0..=2000).map(at).fold(0.0, f32::max), stored(3).len())
    };
    let moving = json!([key(0.2, 1.0, Some(3.0)), key(0.8, 2.0, Some(-1.0))]);
    let (far, keys) = off(
        moving.clone(),
        json!([
            key(0.0, 0.0, Some(1.0)),
            key(0.5, 0.7, Some(0.5)),
            key(1.5, 0.1, Some(2.0))
        ]),
    );
    assert!(far < 1e-5 && keys == 5, "{far}, {keys} keys");
    // A flipbook's steps beside a moving scale, also where both have the same keys.
    for steps in [
        json!([key(0.1, 0.0, None), key(0.5, 0.25, None)]),
        json!([key(0.2, 0.0, None), key(0.8, 0.5, None)]),
    ] {
        let (far, _) = off(moving.clone(), steps);
        assert!(far < 1e-5, "{far}");
    }
}

/// A normal map that only a material-slot animation brings in needs tangents as the drawn material's does (ADR 0186).
#[test]
fn a_swapped_in_normal_map_gets_tangents() {
    let tangents = |swapped: f32| {
        let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
        let materials = doc["materials"].as_array_mut().unwrap();
        materials.push(json!({"name": "Bumpy", "normalTexture": {"index": 0}}));
        // The fixture's UVs are all 0: take the positions' X and Y.
        let views = doc["bufferViews"].as_array_mut().unwrap();
        views.push(json!({"buffer": 0, "byteLength": 36, "byteStride": 12}));
        let view = views.len() - 1;
        let accessors = doc["accessors"].as_array_mut().unwrap();
        accessors.push(json!({"bufferView": view, "componentType": 5126, "count": 3, "type": "VEC2"}));
        let uv = accessors.len() - 1;
        doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"] = json!(uv);
        doc["images"] = json!([{"uri": "data:image/png;base64,iVBORw0KGgo="}]);
        doc["textures"] = json!([{"source": 0}]);
        let key =
            |time: f32, value: f32| json!({"time": time, "value": value, "in_tangent": null, "out_tangent": null});
        doc["extensions"]["X_animator"]["clips"][1]["curves"] = json!([{
            "binding": {"path": "Body", "property": {"MaterialSlot": 0}}, "keys": [key(0.0, 0.0), key(0.5, swapped)]}]);
        let i = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap();
        i.avatar.meshes[0].tangents.clone()
    };
    assert_eq!(tangents(1.0).iter().map(|t| t[0]).collect::<Vec<_>>(), [1.0; 3]);
    for other in [0.0, 0.5, -1.0, 2.0, 1e30] {
        assert_eq!(tangents(other), [[0.0; 4]; 0], "material {other}");
    }
}

/// Audio came after the dialect was frozen (ADR 0162): `X_audio` and the `Audio` behaviour carry the native shapes.
#[test]
fn unity_audio_reads_as_the_native_model() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    let source = json!({
        "node": 1, "play_on_active": true, "looping": false, "volume": 0.5, "pitch": 1.0, "spatial_blend": 1.0,
        "rolloff": {"type": "logarithmic"}, "min_distance": 1.0, "max_distance": 5.0, "doppler": 0.0
    });
    let action = json!({
        "source": 0, "pitch": {"min": 0.5, "max": 2.0, "if_stopped": false}, "stop_on_enter": false,
        "play_on_enter": true, "delay": 0.0, "stop_on_exit": true, "play_on_exit": false
    });
    let ext = &mut doc["extensions"];
    ext["X_audio"] = json!({"clips": [], "sources": [source]});
    let state = &mut ext["X_animator"]["animator"]["layers"][0]["state_machine"]["states"][0];
    state["behaviours"] = json!([{"Audio": action}]);
    let a = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files)
        .unwrap()
        .avatar;
    assert_eq!((a.audio.sources.len(), a.audio.sources[0].volume), (1, 0.5));
    let [Action::Audio(x)] = &a.animator.as_ref().unwrap().layers[0].state_machine.states[0].actions[..] else {
        panic!("not one audio action");
    };
    assert_eq!((x.source, x.pitch.unwrap().max, x.volume), (0, 2.0, None));
    assert!(x.play_on_enter && x.stop_on_exit);
}

/// The hands that push chains, and which chains let them (ADR 0256): their nodes are mapped as the colliders' are.
#[test]
fn hands_and_who_they_push_are_imported() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    let dynamics = &mut doc["extensions"]["X_dynamics"];
    dynamics["chains"][0]["touch"] = json!({"own": true, "others": false});
    let mut hand = dynamics["colliders"][0].clone();
    hand["shape"] = json!({"Sphere": {"radius": 0.05}});
    hand["inside"] = json!(false);
    dynamics["global"] = json!([hand]);
    let a = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files)
        .unwrap()
        .avatar;
    let d = &a.dynamics;
    assert!(d.chains[0].touch.own && !d.chains[0].touch.others && d.chains[1].touch.is_none());
    assert_eq!(d.global[0].node, d.colliders[0].node);
}
