//! An animated main tiling (`_MainTex_ST`, ADR 0224) from the import to the avatar's materials: it moves the shaded side with the
//! lit one where that takes the same texture, and what stays behind is reported.

use std::path::Path;
use std::sync::Arc;

use civbb_client::{Island, Model};
use civbb_core::math::Pose;
use civbb_format::Document;
use civbb_format::material::{Material, MaterialModel, Toon};
use civbb_pipeline::gltf_import::{Imported, Limits, import};
use serde_json::{Value, json};

/// The main texture's saved `_ST`, in Unity's terms and as stored.
const SAVED: [f32; 4] = [2.0, 3.0, 0.25, 0.5];
const STORED: [f32; 4] = [2.0, 3.0, 0.25, -2.5];
const IDENTITY: [f32; 4] = [1.0, 1.0, 0.0, 0.0];

fn doc() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/unity-dialect-1.gltf");
    let mut doc: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let image = json!({"uri": "data:image/png;base64,iVBORw0KGgo="});
    doc["images"] = json!([image, image]);
    doc["textures"] = json!([{"source": 0}, {"source": 1}]);
    doc
}

fn load(doc: &Value) -> Imported {
    import(&serde_json::to_vec(doc).unwrap(), &Limits::default(), |_| None).unwrap()
}

/// The fixture's body in `material`, its second clip with `curves` of material properties.
fn body(material: Value, curves: &[(&str, Value)]) -> Value {
    let mut doc = doc();
    doc["materials"][0]["extensions"] = json!({"X_toon_material": material});
    let used = doc["extensionsUsed"].as_array_mut().unwrap();
    used.push(json!("X_toon_material"));
    let curve = |(name, keys): &(&str, Value)| json!({"binding": {"path": "Body", "property": {"Material": name}}, "keys": keys});
    doc["extensions"]["X_animator"]["clips"][1]["curves"] = curves.iter().map(curve).collect();
    doc
}

/// `material` whose main tiling goes evenly from the saved one through the identity in a second, played by a parameter with
/// a blend of half a second there and back.
fn scrolling(material: Value) -> Imported {
    let curve = |c: usize| {
        let (from, to) = (SAVED[c], 2.0 * IDENTITY[c] - SAVED[c]);
        let key = |time: f32, value: f32| json!({"time": time, "value": value, "in_tangent": to - from, "out_tangent": to - from});
        json!([key(0.0, from), key(1.0, to)])
    };
    let names = ["_MainTex_ST.x", "_MainTex_ST.y", "_MainTex_ST.z", "_MainTex_ST.w"];
    let curves: Vec<_> = names.into_iter().enumerate().map(|(c, n)| (n, curve(c))).collect();
    let mut doc = body(material, &curves);
    // Its chains and contacts write the parameter too.
    let parts = doc["extensions"].as_object_mut().unwrap();
    parts.retain(|name, _| name != "X_dynamics" && name != "X_contacts");
    // An empty clip writes the defaults, no clip would not (ADR 0067).
    doc["extensions"]["X_animator"]["clips"][0]["curves"] = json!([]);
    let animator = &mut doc["extensions"]["X_animator"]["animator"];
    let machine = &mut animator["layers"][0]["state_machine"];
    machine["entry_transitions"] = json!([]);
    machine["any_state_transitions"] = json!([]);
    let state = |name: &str, clip: u32, to: u32, mode: &str| {
        let mut s = machine["states"][0].clone();
        s["name"] = json!(name);
        s["motion"] = json!({"Clip": clip});
        let t = &mut s["transitions"][0];
        t["dest"] = json!({"State": to});
        t["conditions"] = json!([{"param": 0, "mode": mode, "threshold": 0.0}]);
        t["has_exit_time"] = json!(false);
        t["fixed_duration"] = json!(true);
        t["duration"] = json!(0.5);
        t["offset"] = json!(0.0);
        t["interruption"] = json!("None");
        s
    };
    let states = [state("Still", 0, 1, "If"), state("Scrolls", 1, 0, "IfNot")];
    machine["states"] = json!(states);
    animator["layers"] = json!([animator["layers"][0]]);
    animator["parameters"][0]["default"] = json!(0.0);
    load(&doc)
}

fn toon(m: &Material) -> &Toon {
    match &m.model {
        MaterialModel::Toon(t) => t,
        m => panic!("{m:?}"),
    }
}

/// The tiling of the lit and of the shaded side after each of the frames of: off, on, off.
fn shown(avatar: &Document) -> Vec<[[f32; 4]; 2]> {
    let mut island = Island::new(Arc::new(Model::new(avatar)), 0, true, Pose::IDENTITY);
    let toggle = avatar.state.entries.iter().position(|e| e.name == "Toggle").unwrap();
    let (mut counters, mut out) = (Default::default(), Vec::new());
    let mut frames = Vec::new();
    for f in 0..270 {
        island.animator_mut().unwrap().params[toggle] = f32::from(u8::from((10..150).contains(&f)));
        island.step(1.0 / 90.0, &mut counters);
        island.materials(&mut out);
        let t = toon(&out[0]);
        frames.push([t.base_color_tex, t.shade_tex].map(|s| s.unwrap().scale_offset));
    }
    frames
}

fn material(shader: &str, floats: Value, textures: Value) -> Value {
    json!({"shader": shader, "floats": floats, "textures": textures})
}

#[test]
fn a_scrolling_texture_moves_on_both_sides() {
    let saved = |index: u32| json!({"index": index, "scale_offset": SAVED});
    let plain = |index: u32| json!({"index": index, "scale_offset": IDENTITY});
    let main = json!({"_MainTex": saved(0)});
    for m in [
        material("Hidden/lilToonOutline", json!({"_UseShadow": 1}), main.clone()),
        material("Hidden/lilToonOutline", json!({}), main.clone()),
        // Both shaders tile it by `_MainTex_ST`.
        material(
            "_lil/lilToon",
            json!({"_UseShadow": 1}),
            json!({"_MainTex": saved(0), "_ShadowColorTex": plain(0)}),
        ),
        material(
            "VRM/MToon",
            json!({}),
            json!({"_MainTex": saved(0), "_ShadeTexture": plain(0)}),
        ),
        material(".poiyomi/Poiyomi Toon", json!({}), main.clone()),
        material("VRChat/Mobile/Toon Lit", json!({}), main.clone()),
        material("Somebody/Else", json!({}), main.clone()),
        material(
            "UnityChanToonShader/Toon_DoubleShadeWithFeather",
            json!({"_Use_BaseAs1st": 1}),
            main.clone(),
        ),
        material(
            "UnityChanToonShader/Toon_DoubleShadeWithFeather",
            json!({"_Use_BaseAs1st": 1}),
            json!({"_MainTex": saved(0), "_1st_ShadeMap": saved(0)}),
        ),
    ] {
        let i = scrolling(m.clone());
        assert!(
            !i.warnings.iter().any(|w| w.contains("_MainTex_ST")),
            "{m}: {:?}",
            i.warnings
        );
        let frames = shown(&i.avatar);
        assert!(frames.iter().all(|[lit, shaded]| lit == shaded), "{m}");
        assert_eq!(frames[5][0], STORED, "{m}: at rest");
        // Blending in, scrolling, blending out.
        for f in [30, 80, 170] {
            assert!(
                (0..4).all(|c| (frames[f][0][c] - STORED[c]).abs() > 1e-3),
                "{m}: {:?}",
                frames[f]
            );
        }
        let off = frames.last().unwrap()[0];
        assert!((0..4).all(|c| (off[c] - STORED[c]).abs() < 1e-5), "{m}: {off:?}");
    }
}

/// UTS2 tiles its shade map by `_1st_ShadeMap_ST`: of the same image too it stays, whatever tiling the lit side passes.
#[test]
fn a_shaded_side_with_its_own_tiling_stands_still() {
    for (index, st, stored) in [(0, IDENTITY, IDENTITY), (0, SAVED, STORED), (1, IDENTITY, IDENTITY)] {
        let textures = json!({"_MainTex": {"index": 0, "scale_offset": SAVED}, "_1st_ShadeMap": {"index": index, "scale_offset": st}});
        let i = scrolling(material(
            "UnityChanToonShader/Toon_DoubleShadeWithFeather",
            json!({}),
            textures,
        ));
        assert!(
            !i.warnings.iter().any(|w| w.contains("_MainTex_ST")),
            "{:?}",
            i.warnings
        );
        let frames = shown(&i.avatar);
        assert!(frames.iter().all(|f| f[1] == stored), "{index} {st:?}");
        assert!(frames[80][0] != STORED);
        let t = toon(&i.avatar.materials[0]);
        let blob = |s: Option<_>| {
            i.avatar.textures[Option::<civbb_format::material::TextureSlot>::unwrap(s).texture as usize].blob
        };
        assert_eq!(blob(t.base_color_tex), blob(t.shade_tex), "one image");
    }
}

/// A native avatar says by the tiling whether the shaded side follows; nothing is copied where no clip moves the texture.
#[test]
fn a_native_shaded_side_follows_when_it_is_tiled_alike() {
    let load = |shade: [f32; 4], field: &str| {
        let mut doc = doc();
        let shading = json!({"version": 1, "base_color": [1, 1, 1, 1], "shade_color": [0.5, 0.5, 0.5], "shade_shift": 0.0,
            "shade_toony": 0.9, "matcaps": [], "base_color_tex": {"texture": 0, "uv_set": 0, "scale_offset": IDENTITY},
            "shade_tex": {"texture": 0, "uv_set": 0, "scale_offset": shade}});
        doc["materials"][0]["extensions"] = json!({"CIVBB_materials_toon": shading});
        let key = json!([{"time": 0.0, "value": 0.5, "in_tangent": 0.0, "out_tangent": 0.0}]);
        // A mesh is named by the node that carries it.
        let property = json!({"type": "material", "field": field, "component": 2, "srgb": false});
        let target = json!({"type": "mesh", "mesh": 6, "property": property});
        let clip = json!({"name": "c", "length": 1.0, "looping": true, "curves": [{"target": target, "keys": key}]});
        doc["extensions"] = json!({"CIVBB_behaviour": {"version": 1, "clips": [clip]}});
        doc["extensionsUsed"] = json!(["CIVBB_materials_toon", "CIVBB_behaviour"]);
        let a = load(&doc).avatar;
        let t = toon(&a.materials[0]);
        assert_eq!(t.shade_tex.unwrap().scale_offset, shade);
        (t.shade_follows_base(), a.textures.len())
    };
    assert_eq!(load(IDENTITY, "base_color_transform"), (true, 1));
    assert_eq!(load(SAVED, "base_color_transform"), (false, 2));
    assert_eq!(load(SAVED, "base_color"), (true, 1));
}

/// MToon 0.x moves every texture but the matcap by the main one's tiling, lilToon what it samples at the main coordinates; the
/// native curve moves the base texture and a shaded side that takes it.
#[test]
fn what_an_animated_main_tiling_leaves_behind_is_reported() {
    let load = |shader: &str, textures: &[&str], property: &str| {
        let slot = |k: &str| json!({"index": u8::from(k == "_ShadowColorTex"), "scale_offset": IDENTITY});
        let textures: serde_json::Map<_, _> = textures.iter().map(|k| (k.to_string(), slot(k))).collect();
        let floats = json!({"_UseShadow": 1, "_UseBumpMap": 1, "_UseMatCap": 1, "_UseEmission": 1});
        let key = json!([{"time": 0.0, "value": 0.5, "in_tangent": 0.0, "out_tangent": 0.0}]);
        let mut warnings = load(&body(material(shader, floats, textures.into()), &[(property, key)])).warnings;
        warnings.retain(|w| w.contains("_MainTex_ST"));
        warnings
    };
    let still = |what: &str| {
        [format!(
            "material `Plain`: the animated _MainTex_ST moves _MainTex, not {what}"
        )]
    };
    let none: [&str; 0] = [];
    let all = ["_MainTex", "_ShadeTexture", "_BumpMap", "_SphereAdd"];
    assert_eq!(
        load("VRM/MToon", &all, "_MainTex_ST.z"),
        still("_BumpMap"),
        "one texture for both sides"
    );
    assert_eq!(load("VRM/MToon", &["_MainTex", "_SphereAdd"], "_MainTex_ST.z"), none);
    assert_eq!(
        load("VRM/MToon", &["_ShadeTexture"], "_MainTex_ST.z"),
        still("_ShadeTexture")
    );
    assert_eq!(load("VRM/MToon", &all, "_Color.r"), none);
    assert_eq!(load("Standard", &all, "_MainTex_ST.z"), none);
    let lil = [
        "_MainTex",
        "_BumpMap",
        "_MatCapBlendMask",
        "_OutlineWidthMask",
        "_EmissionMap",
    ];
    let shader = "Hidden/lilToonOutline";
    assert_eq!(
        load(shader, &lil, "_MainTex_ST.z"),
        still("_BumpMap, _MatCapBlendMask, _OutlineWidthMask")
    );
    assert_eq!(load(shader, &["_MainTex"], "_MainTex_ST.z"), none);
    assert_eq!(
        load(shader, &["_MainTex", "_ShadowColorTex"], "_MainTex_ST.z"),
        still("_ShadowColorTex")
    );
    assert_eq!(load(shader, &["_BumpMap"], "_MainTex_ST.z"), still("_BumpMap"));
    assert_eq!(
        load(".poiyomi/Poiyomi Toon", &["_MainTex", "_BumpMap"], "_MainTex_ST.z"),
        none
    );
}

/// lilToon's shadow has `_Color` in it unless a texture is all of it: a clip on `_Color` reaches the lit side alone, and that is
/// reported.
#[test]
fn an_animated_colour_that_leaves_the_shadow_behind_is_reported() {
    let load = |shader: &str, textures: &[&str]| {
        let textures: serde_json::Map<_, _> = (textures.iter())
            .map(|k| {
                (
                    k.to_string(),
                    json!({"index": u8::from(*k == "_ShadowColorTex"), "scale_offset": IDENTITY}),
                )
            })
            .collect();
        let key = json!([{"time": 0.0, "value": 0.5, "in_tangent": 0.0, "out_tangent": 0.0}]);
        let material = material(shader, json!({"_UseShadow": 1}), textures.into());
        let mut warnings = load(&body(material, &[("_Color.r", key)])).warnings;
        warnings.retain(|w| w.contains("animated _Color"));
        warnings
    };
    let behind = ["material `Plain`: the animated _Color colours the lit side, not the shadow"];
    assert_eq!(load("lilToon", &["_MainTex"]), behind);
    let none: [&str; 0] = [];
    assert_eq!(load("lilToon", &["_MainTex", "_ShadowColorTex"]), none);
    assert_eq!(load("VRM/MToon", &["_MainTex"]), none);
}
