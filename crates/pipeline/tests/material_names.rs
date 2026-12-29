//! The property names a world's scripts may set a material by (ADR 0311): which each shader family lists, and that
//! the start values, set again, change nothing.

use std::io::Cursor;

use civbb_anim::material::{Given, give};
use civbb_format::material::Material;
use civbb_format::world::{Asset, MaterialName, StartValue};
use civbb_pipeline::gltf_import::{Imported, Limits, import};
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{Value, json};

use crate::unity_material::{gltf_png, tex};

/// The material of `x`, listed for scripts.
fn scripted(x: Value) -> Imported {
    let mut png = Cursor::new(Vec::new());
    let image = RgbaImage::from_pixel(4, 4, Rgba([200, 100, 50, 255]));
    image.write_to(&mut png, ImageFormat::Png).unwrap();
    let mut doc: Value = serde_json::from_slice(&gltf_png(x, png.get_ref())).unwrap();
    doc["extensions"] = json!({"X_scripts": {"assets": [{"material": 0}]}});
    doc["extensionsUsed"] = json!(["X_toon_material", "X_scripts"]);
    import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), |_| None).unwrap()
}

fn listed(imported: &Imported) -> (&[Asset], &[MaterialName]) {
    let (assets, _, names) = imported.scripted.as_ref().expect("X_scripts");
    (assets, names)
}

/// A material of each family with what names a colour or number it can, none of them black, white or grey; and the names
/// it is to list.
fn families() -> Vec<(&'static str, Value, Vec<&'static str>)> {
    let main = || tex([2.0, 2.0, 0.25, 0.5]);
    let textures = || json!({"_MainTex": main(), "_EmissionMap": main()});
    let colors = || {
        json!({
            "_Color": [0.8, 0.4, 0.2, 0.5], "_BaseColor": [0.2, 0.7, 0.9, 0.5], "_Colour": [1, 0, 0, 1],
            "_EmissionColor": [2.0, 0.5, 0.25, 0.5], "_Emissive_Color": [1.5, 0.3, 0.6, 1.0],
        })
    };
    let x = |shader: &str, guid: &str, floats: Value, keywords: Value, queue: i32| {
        json!({"shader": shader, "shader_guid": guid, "render_queue": queue, "keywords": keywords,
            "floats": floats, "colors": colors(), "textures": textures()})
    };
    let floats = || {
        json!({"_Metallic": 0.3, "_Glossiness": 0.8, "_Cutoff": 0.4, "_EmissionStrength": 1.5,
            "_EmissionBlend": 0.7, "_UseEmission": 1, "_EnableEmission": 1})
    };
    let plain = |shader: &str| x(shader, "", floats(), json!([]), 2450);
    let all = vec!["_Color", "_Cutoff", "_EmissionColor", "_EmissionMap", "_MainTex"];
    let few = vec!["_Color", "_Cutoff", "_MainTex"];
    vec![
        (
            "Standard that glows",
            x("Standard", "", floats(), json!(["_EMISSION"]), 2450),
            vec![
                "_Color",
                "_Cutoff",
                "_EmissionColor",
                "_EmissionMap",
                "_Glossiness",
                "_MainTex",
                "_Metallic",
            ],
        ),
        (
            "Standard",
            x("Standard", "", floats(), json!([]), -1),
            vec!["_Color", "_Glossiness", "_MainTex", "_Metallic"],
        ),
        (
            "lilToon",
            x(
                "Hidden/lilToonCutout",
                "85d6126cae43b6847aff4b13f4adb8ec",
                floats(),
                json!([]),
                2450,
            ),
            vec!["_Color", "_Cutoff", "_EmissionColor", "_MainTex"],
        ),
        ("Poiyomi", plain(".poiyomi/Poiyomi Toon"), all.clone()),
        ("MToon", plain("VRM/MToon"), all.clone()),
        (
            "UTS2",
            plain("UnityChanToonShader/Toon_DoubleShadeWithFeather"),
            vec!["_BaseColor", "_Cutoff", "_Emissive_Color", "_MainTex"],
        ),
        ("Toon Standard", plain("VRChat/Mobile/Toon Standard"), all),
        ("Toon Lit", plain("VRChat/Mobile/Toon Lit"), vec!["_Cutoff", "_MainTex"]),
        ("Unlit", plain("Unlit/Transparent Cutout"), few.clone()),
        ("unknown", plain("Toony/Unknown"), few),
    ]
}

#[test]
fn each_family_lists_the_names_it_reads() {
    for (family, x, expected) in families() {
        let imported = scripted(x);
        let (assets, names) = listed(&imported);
        let found: Vec<&str> = names.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(found, expected, "{family}: {:?}", imported.warnings);
        let main = names.iter().find(|n| n.name == "_MainTex").unwrap();
        let Some(StartValue::Asset(a)) = main.start else {
            panic!("{family}: {main:?}");
        };
        assert!(matches!(assets[a as usize], Asset::Texture(_)), "{family}: {assets:?}");
    }
    let bare = scripted(json!({"shader": "Unlit/Color"}));
    assert_eq!(
        listed(&bare).1.iter().map(|n| &n.name).collect::<Vec<_>>(),
        ["_Color", "_MainTex"]
    );
    assert_eq!(listed(&bare).1[1].start, None, "no texture");
}

/// Equal within `1e-6`.
fn close(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() <= 1e-6,
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| close(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, a)| b.get(k).is_some_and(|b| close(a, b)))
        }
        _ => a == b,
    }
}

#[test]
fn start_values_put_back_change_nothing() {
    for (family, x, _) in families() {
        let imported = scripted(x);
        let (assets, names) = listed(&imported);
        let original: &Material = &imported.avatar.materials[0];
        let mut put_back = original.clone();
        for n in names {
            let value = match n.start {
                Some(StartValue::Color(c)) => Given::Color(c),
                Some(StartValue::Number(v)) => Given::Number(v),
                Some(StartValue::Asset(a)) => match assets[a as usize] {
                    Asset::Texture(t) => Given::Texture(Some(t)),
                    other => panic!("{other:?}"),
                },
                None => Given::Texture(None),
                _ => panic!("{n:?}"),
            };
            assert!(give(&mut put_back, &n.means, value), "{family}: {n:?}");
            let (now, then) = (
                serde_json::to_value(&put_back).unwrap(),
                serde_json::to_value(original).unwrap(),
            );
            assert!(close(&now, &then), "{family}: {} changes {then} to {now}", n.name);
        }
    }
}
