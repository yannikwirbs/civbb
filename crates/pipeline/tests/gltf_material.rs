//! glTF and VRM materials: MToon 0.x values as MToon 1.0 has them (UniVRM's migration and `MToonCore.cginc`), texture
//! transforms, emissive strength, and MToon beside its unlit fallback (#251).

use base64::Engine;
use civbb_format::Document;
use civbb_format::material::{MaterialModel, Pbr, Toon};
use civbb_pipeline::gltf_import::{Imported, Limits, import};
use serde_json::{Value, json};

/// A triangle with `material` and one texture, and the document's `extensions`.
fn load(material: Value, extensions: Value) -> Imported {
    let bin: Vec<u8> = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let data = |b: &[u8]| {
        let b = base64::engine::general_purpose::STANDARD.encode(b);
        format!("data:application/octet-stream;base64,{b}")
    };
    let doc = json!({
        "asset": {"version": "2.0"},
        "extensionsUsed": ["KHR_texture_transform", "KHR_materials_emissive_strength", "KHR_materials_unlit"],
        "extensionsRequired": ["KHR_materials_emissive_strength"],
        "extensions": extensions,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "Body", "mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]}],
        "materials": [material],
        "images": [{"uri": data(b"\x89PNG\r\n\x1a\n\0\0\0\0")}],
        "textures": [{"source": 0}],
        "buffers": [{"byteLength": 36, "uri": data(&bin)}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0]}],
    });
    import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), |_| None).unwrap()
}

fn toon(a: &Document) -> &Toon {
    match &a.materials[0].model {
        MaterialModel::Toon(t) => t,
        m => panic!("not toon: {m:?}"),
    }
}

fn pbr(a: &Document) -> &Pbr {
    match &a.materials[0].model {
        MaterialModel::Pbr(p) => p,
        m => panic!("not PBR: {m:?}"),
    }
}

fn mtoon0(floats: Value, vectors: Value) -> Document {
    let textures = json!({"_MainTex": 0, "_ShadeTexture": 0, "_BumpMap": 0, "_EmissionMap": 0,
        "_OutlineWidthTexture": 0, "_SphereAdd": 0});
    let vrm = json!({"VRM": {
        "humanoid": {"humanBones": []},
        "materialProperties": [{"name": "Skin", "shader": "VRM/MToon", "renderQueue": 2000,
            "floatProperties": floats, "vectorProperties": vectors, "textureProperties": textures}],
    }});
    load(json!({"name": "Skin"}), vrm).avatar
}

/// 0.x is lit from `n . l` = shift to `lerp(1, shift, toony)`, in 1.0's terms from `toony - 1 - shift` to
/// `1 - toony - shift`. The first are a common face material's values, the second a hair's.
#[test]
fn mtoon0_shade_shift_and_toony_keep_where_the_light_ends() {
    for (shift, toony, want) in [
        (-0.5, 0.9, [0.425, 0.925]),
        (0.0, 0.0, [-0.5, 0.5]),
        (0.0, 0.9, [-0.05, 0.95]),
        (0.3, 1.0, [-0.3, 1.0]),
    ] {
        let a = mtoon0(json!({"_ShadeShift": shift, "_ShadeToony": toony}), json!({}));
        let got = [toon(&a).shade_shift, toon(&a).shade_toony];
        let close = got.iter().zip(want).all(|(a, b): (&f32, f32)| (a - b).abs() < 1e-6);
        assert!(close, "0.x ({shift}, {toony}): got {got:?}, want {want:?}");
    }
}

/// `_MainTex` is Unity's [offset, scale], V up, and the shader uses it for every texture but the matcap.
#[test]
fn mtoon0_tiles_every_texture_but_the_matcap_as_the_main_one() {
    let a = mtoon0(
        json!({"_OutlineWidthMode": 1}),
        json!({"_MainTex": [0.0, 0.5, 0.5, 0.25], "_BumpMap": [0.0, 0.0, 9.0, 9.0]}),
    );
    let t = toon(&a);
    let tiled = [
        t.base_color_tex,
        t.shade_tex,
        t.normal.map(|n| n.tex),
        t.emission.unwrap().tex,
        t.outline.unwrap().width_tex,
    ];
    assert_eq!(tiled.map(|t| t.unwrap().scale_offset), [[0.5, 0.25, 0.0, 0.25]; 5]);
    assert_eq!(t.matcaps[0].tex.unwrap().scale_offset, [1.0, 1.0, 0.0, 0.0]);
}

/// `_EmissionColor` is `[HDR]`: saved linear. The shade colour is not.
#[test]
fn mtoon0_emission_is_linear_as_saved() {
    let a = mtoon0(
        json!({}),
        json!({"_EmissionColor": [2.86, 2.13, 0.5, 1.0], "_ShadeColor": [0.5, 0.5, 0.5, 1.0]}),
    );
    assert_eq!(toon(&a).emission.unwrap().color, [2.86, 2.13, 0.5]);
    assert!((toon(&a).shade_color[0] - 0.214).abs() < 1e-3);
}

fn tiled(scale: f32) -> Value {
    json!({"index": 0, "extensions": {"KHR_texture_transform": {"scale": [scale, scale], "offset": [0.5, 0.25]}}})
}

#[test]
fn texture_transforms_apply_to_normal_and_occlusion_maps() {
    let i = load(
        json!({"name": "Cloth", "normalTexture": tiled(8.0), "occlusionTexture": tiled(4.0)}),
        json!({}),
    );
    let p = pbr(&i.avatar);
    assert_eq!(p.normal_tex.unwrap().scale_offset, [8.0, 8.0, 0.5, 0.25]);
    assert_eq!(p.occlusion_tex.unwrap().scale_offset, [4.0, 4.0, 0.5, 0.25]);
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);

    // The transform's own UV set wins; a rotation and a transform that cannot be read are reported.
    let with = |t: Value| {
        let normal = json!({"index": 0, "extensions": {"KHR_texture_transform": t}});
        let i = load(json!({"name": "Cloth", "normalTexture": normal}), json!({}));
        (pbr(&i.avatar).normal_tex.unwrap(), i.warnings)
    };
    let (slot, warnings) = with(json!({"texCoord": 1, "rotation": 1.0}));
    assert_eq!((slot.uv_set, slot.scale_offset), (1, [1.0, 1.0, 0.0, 0.0]));
    assert!(warnings.iter().any(|w| w.contains("rotation")), "{warnings:?}");
    let (slot, warnings) = with(json!({"scale": "big"}));
    assert_eq!(slot.scale_offset, [1.0, 1.0, 0.0, 0.0]);
    assert!(
        warnings.iter().any(|w| w.contains("KHR_texture_transform")),
        "{warnings:?}"
    );
}

#[test]
fn emissive_strength_scales_the_emission() {
    let glow = |strength: f32| {
        let extensions = json!({"KHR_materials_emissive_strength": {"emissiveStrength": strength}});
        let material = json!({"name": "Glow", "emissiveFactor": [1.0, 0.5, 0.0], "extensions": extensions});
        pbr(&load(material, json!({})).avatar).emissive
    };
    assert_eq!(glow(4.0), [4.0, 2.0, 0.0]);
}

/// UniVRM writes `KHR_materials_unlit` beside `VRMC_materials_mtoon` for viewers without MToon. The normal map and the
/// emission are the glTF material's all the same, and every MToon texture has its transform.
#[test]
fn mtoon1_keeps_the_normal_map_emission_and_transforms_beside_its_unlit_fallback() {
    let material = json!({
        "name": "Face", "normalTexture": tiled(2.0), "emissiveFactor": [0.0, 1.0, 0.5], "emissiveTexture": tiled(3.0),
        "extensions": {
            "KHR_materials_unlit": {},
            "KHR_materials_emissive_strength": {"emissiveStrength": 2.0},
            "VRMC_materials_mtoon": {
                "specVersion": "1.0", "shadingShiftFactor": -0.1, "shadingToonyFactor": 0.8,
                "shadeMultiplyTexture": tiled(4.0), "matcapTexture": tiled(5.0),
                "outlineWidthMode": "worldCoordinates", "outlineWidthMultiplyTexture": tiled(6.0),
            },
        },
    });
    let vrm = json!({"VRMC_vrm": {"specVersion": "1.0", "humanoid": {"humanBones": {}}}});
    let i = load(material, vrm);
    let t = toon(&i.avatar);
    assert_eq!((t.shade_shift, t.shade_toony), (-0.1, 0.8), "1.0's values as they are");
    let emission = t.emission.unwrap();
    assert_eq!(emission.color, [0.0, 2.0, 1.0]);
    let scales = [
        t.normal.expect("a normal map").tex,
        emission.tex.expect("an emission map"),
        t.shade_tex.unwrap(),
        t.matcaps[0].tex.unwrap(),
        t.outline.unwrap().width_tex.unwrap(),
    ];
    assert_eq!(scales.map(|s| s.scale_offset[0]), [2.0, 3.0, 4.0, 5.0, 6.0]);
}
