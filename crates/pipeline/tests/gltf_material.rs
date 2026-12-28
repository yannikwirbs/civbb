//! glTF and VRM materials: MToon 0.x values as MToon 1.0 has them (UniVRM's migration and `MToonCore.cginc`), texture
//! transforms, emissive strength, and MToon beside its unlit fallback (#251); its outline width channel and losses (#266).

use base64::Engine;
use civbb_format::Document;
use civbb_format::material::{AlphaMode, ColorSpace, MaterialModel, Pbr, Toon};
use civbb_pipeline::gltf_import::{Imported, Limits, import};
use serde_json::{Value, json};

/// A triangle with `material` and one texture, and the document's `extensions`.
fn load(material: Value, extensions: Value) -> Imported {
    load_png(material, extensions, b"\x89PNG\r\n\x1a\n\0\0\0\0")
}

/// [`load`] with `png` as the texture's image.
fn load_png(material: Value, extensions: Value, png: &[u8]) -> Imported {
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
        "images": [{"uri": data(png)}],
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
    mtoon0_with(floats, vectors, textures, b"\x89PNG\r\n\x1a\n\0\0\0\0").avatar
}

fn mtoon0_with(floats: Value, vectors: Value, textures: Value, png: &[u8]) -> Imported {
    let vrm = json!({"VRM": {
        "humanoid": {"humanBones": []},
        "materialProperties": [{"name": "Skin", "shader": "VRM/MToon", "renderQueue": 2000,
            "floatProperties": floats, "vectorProperties": vectors, "textureProperties": textures}],
    }});
    load_png(json!({"name": "Skin"}), vrm, png)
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

/// `_EmissionColor` and `_RimColor` are `[HDR]`: saved linear. The shade colour is not.
#[test]
fn mtoon0_emission_and_rim_are_linear_as_saved() {
    let a = mtoon0(
        json!({}),
        json!({"_EmissionColor": [2.86, 2.13, 0.5, 1.0], "_RimColor": [0.5, 0.25, 3.0, 1.0], "_ShadeColor": [0.5, 0.5, 0.5, 1.0]}),
    );
    assert_eq!(toon(&a).emission.unwrap().color, [2.86, 2.13, 0.5]);
    assert_eq!(toon(&a).rim.unwrap().color, [0.5, 0.25, 3.0]);
    assert!((toon(&a).shade_color[0] - 0.214).abs() < 1e-3);
}

fn png(texels: &[[u8; 3]]) -> Vec<u8> {
    let image = image::RgbImage::from_raw(texels.len() as u32, 1, texels.concat()).unwrap();
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// 0.x reads the outline width from the texture's R channel, the renderer from G: a texture where they differ gets a grey
/// copy of R for the outline, and its other uses keep it.
#[test]
fn mtoon0_outline_width_is_the_red_channel() {
    let textures = json!({"_MainTex": 0, "_OutlineWidthTexture": 0});
    let load = |floats: Value, texels: &[[u8; 3]]| {
        let i = mtoon0_with(floats, json!({}), textures.clone(), &png(texels));
        assert!(!i.warnings.iter().any(|w| w.contains("width")), "{:?}", i.warnings);
        let t = toon(&i.avatar);
        let used = [t.base_color_tex, t.outline.unwrap().width_tex].map(|s| s.unwrap().texture);
        (i, used)
    };
    let on = json!({"_OutlineWidthMode": 1, "_OutlineWidth": 0.5});
    let (i, [base, width]) = load(on.clone(), &[[255, 0, 0], [128, 255, 7]]);
    assert_eq!((base, width), (0, 1));
    let texels = |t: u32| {
        let t = &i.avatar.textures[t as usize];
        // UniVRM reads the width texture as sRGB, like the colours.
        assert_eq!(t.color_space, ColorSpace::Srgb);
        image::load_from_memory(&i.blobs[&t.blob])
            .unwrap()
            .into_rgb8()
            .into_raw()
    };
    assert_eq!(texels(base), [255, 0, 0, 128, 255, 7]);
    assert_eq!(texels(width), [255, 255, 255, 128, 128, 128]);

    // The same channels, and no outline to draw: the texture itself.
    assert_eq!(load(on, &[[9, 9, 200]]).1, [0, 0]);
    assert_eq!(load(json!({}), &[[255, 0, 0]]).1, [0, 0]);
}

/// What the Toon model has no place for is reported by material and property, but only where it would show.
#[test]
fn mtoon0_losses_are_reported() {
    let textures = json!({"_RimTexture": 0, "_ShadingGradeTexture": 0});
    let warnings = |floats: Value, vectors: Value| {
        let mut w = mtoon0_with(floats, vectors, textures.clone(), b"").warnings;
        w.retain(|w| w.contains("MToon"));
        w
    };
    let all = warnings(
        json!({"_UvAnimScrollY": 0.5, "_UvAnimRotation": -1.0}),
        json!({"_RimColor": [0.0, 0.1, 0.0, 1.0]}),
    );
    assert_eq!(
        all,
        [
            "material `Skin`: MToon UV animation (_UvAnimScrollY, _UvAnimRotation) dropped",
            "material `Skin`: MToon rim texture (_RimTexture) dropped",
            "material `Skin`: MToon shading grade texture (_ShadingGradeTexture) dropped",
        ]
    );
    let none = warnings(json!({"_UvAnimScrollX": 0.0, "_ShadingGradeRate": 0.0}), json!({}));
    assert!(none.is_empty(), "{none:?}");

    // How the rim, the outline and the ambient light take the light.
    let mut lit = json!({"_ShadingGradeRate": 0.0, "_RimLift": 0.2, "_RimLightingMix": 0.5, "_OutlineWidthMode": 1,
        "_OutlineWidth": 0.5, "_OutlineColorMode": 1, "_LightColorAttenuation": 0.1, "_IndirectLightIntensity": 0.5});
    let coloured = json!({"_RimColor": [0.1, 0.0, 0.0, 1.0], "_OutlineColor": [0.1, 0.0, 0.0, 1.0]});
    let all = warnings(lit.clone(), coloured.clone());
    assert_eq!(
        all,
        [
            "material `Skin`: MToon rim texture (_RimTexture) dropped",
            "material `Skin`: MToon rim lift (_RimLift) dropped",
            "material `Skin`: MToon light on the rim (_RimLightingMix) dropped",
            "material `Skin`: MToon light on the outline (_OutlineLightingMix) dropped",
            "material `Skin`: MToon light colour attenuation (_LightColorAttenuation) dropped",
            "material `Skin`: MToon ambient light by direction (_IndirectLightIntensity) dropped",
        ]
    );
    // A black rim and a black or unlit outline show no loss, nor do the light's defaults.
    lit["_LightColorAttenuation"] = json!(0.0);
    lit["_IndirectLightIntensity"] = json!(0.1);
    let none = warnings(lit.clone(), json!({}));
    assert!(none.is_empty(), "{none:?}");
    for unlit in ["_OutlineColorMode", "_OutlineLightingMix", "_OutlineWidthMode"] {
        let mut floats = lit.clone();
        floats[unlit] = json!(0.0);
        let left = warnings(floats, coloured.clone());
        assert!(!left.iter().any(|w| w.contains("outline")), "{unlit}: {left:?}");
    }
}

/// The same of MToon 1.0, where the matcap is part of the rim.
#[test]
fn mtoon1_losses_are_reported() {
    let warnings = |mtoon: Value| {
        let material = json!({"name": "Skin", "extensions": {"VRMC_materials_mtoon": mtoon}});
        let vrm = json!({"VRMC_vrm": {"specVersion": "1.0", "humanoid": {"humanBones": {}}}});
        let mut w = load(material, vrm).warnings;
        w.retain(|w| w.contains("MToon"));
        w
    };
    let texture = json!({"index": 0});
    let all = warnings(json!({
        "shadingShiftTexture": texture, "parametricRimColorFactor": [0.1, 0.0, 0.0], "parametricRimLiftFactor": 0.2,
        "rimMultiplyTexture": texture, "outlineWidthMode": "worldCoordinates", "outlineWidthFactor": 0.01,
        "outlineColorFactor": [0.1, 0.0, 0.0], "giEqualizationFactor": 0.5,
    }));
    assert_eq!(
        all,
        [
            "material `Skin`: MToon shading shift texture (shadingShiftTexture) dropped",
            "material `Skin`: MToon rim texture (rimMultiplyTexture) dropped",
            "material `Skin`: MToon rim lift (parametricRimLiftFactor) dropped",
            "material `Skin`: MToon light on the rim and matcap (rimLightingMixFactor) dropped",
            "material `Skin`: MToon light on the outline (outlineLightingMixFactor) dropped",
            "material `Skin`: MToon ambient light by direction (giEqualizationFactor) dropped",
        ]
    );
    let matcap =
        warnings(json!({"matcapTexture": texture, "rimMultiplyTexture": texture, "rimLightingMixFactor": 0.0}));
    assert_eq!(
        matcap,
        ["material `Skin`: MToon rim texture (rimMultiplyTexture) dropped"]
    );
    // Nothing that shows: no rim, no outline, a texture without weight, the ambient light's default.
    let none = warnings(json!({
        "shadingShiftTexture": {"index": 0, "scale": 0.0}, "rimMultiplyTexture": texture, "parametricRimLiftFactor": 0.2,
        "outlineColorFactor": [0.1, 0.0, 0.0],
    }));
    assert!(none.is_empty(), "{none:?}");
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

/// 1.0's `matcapFactor` is a linear colour that tints the matcap.
#[test]
fn mtoon1_matcap_factor_tints_the_matcap() {
    let matcap = |mtoon: Value| {
        let material = json!({"extensions": {"VRMC_materials_mtoon": mtoon}});
        let vrm = json!({"VRMC_vrm": {"specVersion": "1.0", "humanoid": {"humanBones": {}}}});
        let m = toon(&load(material, vrm).avatar).matcaps[0];
        (m.strength, m.color)
    };
    let tinted = json!({"matcapTexture": {"index": 0}, "matcapFactor": [0.2, 0.0, 0.7]});
    assert_eq!(matcap(tinted), (1.0, [0.2, 0.0, 0.7]));
    assert_eq!(matcap(json!({"matcapTexture": {"index": 0}})), (1.0, [1.0; 3]));
}

/// Both versions have a transparent mode that writes depth.
#[test]
fn mtoon_transparent_with_z_write_writes_depth() {
    let alpha = |imported: Imported| imported.avatar.materials[0].alpha;
    let v0 = |mode: i32| alpha(mtoon0_with(json!({"_BlendMode": mode}), json!({}), json!({}), b""));
    assert_eq!(v0(2), AlphaMode::Blend { writes_depth: false });
    assert_eq!(v0(3), AlphaMode::Blend { writes_depth: true });
    let v1 = |mode: &str, mtoon: Value| {
        let material = json!({"alphaMode": mode, "extensions": {"VRMC_materials_mtoon": mtoon}});
        let vrm = json!({"VRMC_vrm": {"specVersion": "1.0", "humanoid": {"humanBones": {}}}});
        alpha(load(material, vrm))
    };
    let on = json!({"transparentWithZWrite": true});
    assert_eq!(v1("BLEND", json!({})), AlphaMode::Blend { writes_depth: false });
    assert_eq!(v1("BLEND", on.clone()), AlphaMode::Blend { writes_depth: true });
    assert_eq!(v1("OPAQUE", on), AlphaMode::Opaque);
}
