//! Unity materials from `X_toon_material` (ADR 0043): shader families fingerprinted by GUID, name and markers, and
//! each family's mapping to the native Toon, PBR and Unlit models, on hand-written saved properties.

use base64::Engine;
use civbb_format::material::{Accents, AlphaMode, LightClamp, MatcapBlend, Material, MaterialModel, Rim, Toon};
use civbb_format::math::Vec3;
use civbb_pipeline::gltf_import::{Imported, Limits, import};
use serde_json::{Value, json};

use crate::unity_dialect::{emission_clips, flat_key};

/// lilToon's `lts_trans_o` (transparent, outline) shader GUID.
const LTS_TRANS_O: &str = "3c79b10c7e0b2784aaa4c2f8dd17d55e";

/// One triangle whose material carries `x` as its `X_toon_material`, with one embedded PNG as texture 0.
fn gltf(x: Value) -> Vec<u8> {
    gltf_png(x, b"\x89PNG\r\n\x1a\n\0\0\0\0")
}

/// [`gltf`] with `png` as texture 0's image.
pub(crate) fn gltf_png(x: Value, png: &[u8]) -> Vec<u8> {
    let mut bin: Vec<u8> = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    bin.extend_from_slice(png);
    let doc = json!({
        "asset": {"version": "2.0"},
        "extensionsUsed": ["X_toon_material"],
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]}],
        "materials": [{"name": "m", "extensions": {"X_toon_material": x}}],
        "textures": [{"source": 0}],
        "images": [{"bufferView": 1, "mimeType": "image/png"}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": png.len()}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0]}],
        "buffers": [{"byteLength": bin.len(), "uri": format!("data:application/octet-stream;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&bin))}],
    });
    serde_json::to_vec(&doc).unwrap()
}

fn import_material(x: Value) -> Imported {
    import(&gltf(x), &Limits::default(), |_| None).unwrap()
}

fn material(x: Value) -> Material {
    import_material(x).avatar.materials[0].clone()
}

pub(crate) fn toon(m: &Material) -> &Toon {
    match &m.model {
        MaterialModel::Toon(t) => t,
        other => panic!("not toon: {other:?}"),
    }
}

/// The emission colour; black without emission.
fn emissive(t: &Toon) -> Vec3 {
    t.emission.map_or([0.0; 3], |e| e.color)
}

/// The rim colour; black without a rim.
fn rim_color(t: &Toon) -> Vec3 {
    t.rim.map_or([0.0; 3], |r| r.color)
}

/// The outline width; 0 without an outline.
fn outline_width(t: &Toon) -> f32 {
    t.outline.map_or(0.0, |o| o.width)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

/// `texture` as a saved texture property on texture 0 with Unity tiling.
pub(crate) fn tex(st: [f32; 4]) -> Value {
    json!({"index": 0, "scale_offset": st})
}

#[test]
fn liltoon_by_guid_maps_its_variant_and_enabled_features() {
    let m = material(json!({
        "shader": "Hidden/InternalErrorShader", "shader_guid": LTS_TRANS_O, "render_queue": -1,
        "floats": {"_lilToonVersion": 45, "_Cull": 0, "_UseShadow": 1, "_ShadowStrength": 0.5, "_ShadowBorder": 0.6,
            "_ShadowBlur": 0.2, "_UseRim": 0, "_UseMatCap": 1, "_MatCapBlend": 0.7, "_UseEmission": 0,
            "_OutlineWidth": 0.1, "_BumpScale": 0.8, "_UseBumpMap": 0, "_UseRimShade": 1, "_RimShadeBorder": 0.6,
            "_LightMaxLimit": 0.8},
        "colors": {"_Color": [0.5, 0.5, 0.5, 1], "_ShadowColor": [0.5, 0.5, 0.5, 1], "_OutlineColor": [1, 0, 0, 1],
            "_RimColor": [1, 1, 1, 1], "_EmissionColor": [1, 1, 1, 1], "_MatCapColor": [0.5, 0.5, 0.5, 0.5]},
        "textures": {"_MainTex": tex([2.0, 3.0, 0.25, 0.5]), "_MatCapTex": tex([1.0, 1.0, 0.0, 0.0]),
            "_BumpMap": tex([1.0, 1.0, 0.0, 0.0]), "_MatCapBlendMask": tex([1.0, 1.0, 0.0, 0.0]),
            "_OutlineTex": tex([1.0, 1.0, 0.0, 0.0])},
    }));
    assert_eq!(m.name, "m");
    assert_eq!(
        (m.alpha, m.queue(), m.double_sided),
        (AlphaMode::Blend { writes_depth: true }, 3000, true)
    );
    let t = toon(&m);
    let half = 0.21404114; // sRGB 0.5 in linear
    assert!(
        close(t.base_color[0], half) && t.base_color[3] == 1.0,
        "{:?}",
        t.base_color
    );
    // Unity's V-up tiling becomes V-down: offset 1 - 3 - 0.5.
    assert_eq!(t.base_color_tex.unwrap().scale_offset, [2.0, 3.0, 0.25, -2.5]);
    // Shadow: albedo times shadow colour, mixed in by strength; the half-Lambert ramp 0.5 to 0.7 is n . l 0 to 0.4,
    // MToon's shift -0.2 and toony 0.8.
    assert!(close(t.shade_color[0], half * half), "{:?}", t.shade_color);
    assert!(close(t.shade_shift, -0.2) && close(t.shade_toony, 0.8));
    let bands = t.shade.expect("shadow on");
    assert!(bands.strength == 0.5 && bands.main_strength == 0.0 && bands.second_border == 0.15);
    assert_eq!(t.shade_tex, t.base_color_tex, "no shadow texture: the main one");
    // The tint's alpha scales the strength; its colour tints the matcap.
    assert!(
        t.matcaps.first().and_then(|m| m.tex).is_some()
            && close(t.matcaps[0].strength, 0.35)
            && close(t.matcaps[0].color[0], half)
    );
    assert!(t.matcaps[0].mask_tex.is_some());
    assert_eq!(
        t.light_clamp,
        Some(LightClamp {
            min: 0.05,
            max: 0.8,
            accents: Accents {
                rim: 1.0,
                matcap: 1.0,
                outline: 1.0
            }
        }),
        "lilToon's light limits, the lower one by default"
    );
    assert_eq!(
        t.matcaps[0].blend,
        MatcapBlend::Add,
        "lilToon's default blend mode adds"
    );
    let rim_shade = t.rim_shade.expect("rim shade on");
    assert!(close(rim_shade.color[0], half) && rim_shade.border == 0.6 && rim_shade.blur == 1.0);
    assert_eq!(
        (rim_color(t), emissive(t)),
        ([0.0; 3], [0.0; 3]),
        "rim and emission are off"
    );
    assert!(t.normal.map(|n| n.tex).is_none(), "normal map off");
    assert!(close(outline_width(t), 0.001) && t.outline.unwrap().color == [1.0, 0.0, 0.0]);
    assert!(t.outline.unwrap().tex.is_some(), "the outline colour times _OutlineTex");
}

#[test]
fn liltoon_rim_and_emission_take_their_ramp_and_main_strength() {
    let m = material(json!({
        "shader": "Hidden/InternalErrorShader", "shader_guid": LTS_TRANS_O, "render_queue": -1,
        "floats": {"_lilToonVersion": 45, "_UseRim": 1, "_RimBorder": 0.9, "_RimBlur": 0.2, "_RimShadowMask": 1,
            "_RimMainStrength": 0.25, "_RimFresnelPower": 0.2, "_UseEmission": 1, "_EmissionMainStrength": 1},
        "colors": {"_Color": [0.5, 0.5, 0.5, 1], "_RimColor": [1, 1, 1, 0.5], "_EmissionColor": [1, 1, 1, 1]},
    }));
    let t = toon(&m);
    let rim = t.rim.expect("rim on");
    assert_eq!(
        Rim {
            color: [0.0; 3],
            power: 0.0,
            ..rim
        },
        Rim {
            color: [0.0; 3],
            power: 0.0,
            border: 0.9,
            blur: 0.2,
            shadow_mask: 1.0,
            main_strength: 0.25
        }
    );
    assert!(close(rim.color[0], 0.5) && close(rim.power, 0.2));
    // The shader multiplies by the albedo, main texture included; the colour stays as saved.
    assert!(emissive(t) == [1.0; 3] && t.emission.unwrap().main_strength == 1.0);
    assert!(t.shade.is_none(), "shadow off");
}

#[test]
fn liltoon_tone_correction_needs_the_keyword_only_on_the_multi_shader() {
    let hsvg = [-0.05, 0.9, 1.24, 1.0];
    let tone = |shader: &str, keywords: &[&str]| {
        toon(&material(json!({
            "shader": shader, "keywords": keywords,
            "floats": {"_lilToonVersion": 45},
            "colors": {"_MainTexHSVG": hsvg},
        })))
        .color_adjust
        .map(|c| [c.hue, c.saturation, c.value, c.gamma])
    };
    assert_eq!(tone("lilToon", &[]), Some(hsvg), "as saved, not linearised");
    assert_eq!(tone("_lil/lilToonMulti", &[]), None);
    assert_eq!(tone("_lil/lilToonMulti", &["EFFECT_HUE_VARIATION"]), Some(hsvg));
}

#[test]
fn liltoon_by_markers_takes_transparency_from_the_queue_and_leaves_the_outline_off() {
    let imported = import_material(json!({
        "shader": "Hidden/InternalErrorShader", "shader_guid": "", "render_queue": 2450,
        "floats": {"_lilToonVersion": 33, "_utsVersion": 2.08, "_Cutoff": 0.3, "_OutlineWidth": 0.1, "_Cull": 2},
    }));
    let m = &imported.avatar.materials[0];
    assert_eq!(
        (m.alpha, m.queue(), m.double_sided),
        (AlphaMode::Mask { cutoff: 0.3 }, 2450, false)
    );
    assert_eq!(outline_width(toon(m)), 0.0);
    assert!(
        imported
            .warnings
            .iter()
            .any(|w| w.contains("lilToon shader") && w.contains("outline left off"))
    );
    // The multi shader reads `_TransparentMode` when the queue is the shader's own.
    let m = material(
        json!({"shader": "Hidden/InternalErrorShader", "shader_guid": "9294844b15dca184d914a632279b24e1",
        "floats": {"_TransparentMode": 2}}),
    );
    assert_eq!(m.alpha, AlphaMode::Blend { writes_depth: true });
}

#[test]
fn a_shader_name_wins_over_leftover_markers() {
    // A Poiyomi material that once used lilToon keeps `_lilToonVersion`.
    let m = material(json!({
        "shader": "Hidden/.poiyomi/• Poiyomi Toon •/Body-Body", "render_queue": 3000,
        "floats": {"_lilToonVersion": 45, "_ShaderOptimizerEnabled": 1, "_EnableEmission": 1, "_EmissionStrength": 2,
            "_MatcapEnable": 0, "_Cull": 2, "_ZWrite": 1},
        "colors": {"_EmissionColor": [1, 1, 1, 1]},
    }));
    assert_eq!(m.alpha, AlphaMode::Blend { writes_depth: true });
    let t = toon(&m);
    assert_eq!(
        (
            emissive(t),
            t.matcaps.first().and_then(|m| m.tex).is_none(),
            outline_width(t)
        ),
        ([2.0; 3], true, 0.0)
    );
}

#[test]
fn unity_toon_families_clamp_the_light_while_mtoon_and_mobile_add_the_ambient() {
    // ADR 0050.
    let clamped = |shader: &str| {
        toon(&material(json!({"shader": shader, "render_queue": -1})))
            .light_clamp
            .is_some()
    };
    assert!(!clamped("VRM/MToon"));
    assert!(!clamped("VRChat/Mobile/Toon Lit"));
    for shader in [
        "Hidden/.poiyomi/• Poiyomi Toon •/Body",
        "UnityChanToonShader/Toon_DoubleShadeWithFeather",
    ] {
        assert!(clamped(shader), "{shader}");
    }
}

/// MToon in Unity is 0.x: its shift and toony become 1.0's, `[HDR]` emission stays as saved, and the main texture's tiling is
/// every texture's but the matcap's (`MToon.shader`, `MToonCore.cginc`). Its rim is `[HDR]` too, its outline width the
/// texture's R channel (`tests/gltf_material.rs` tests the copy), and what has no place is reported.
#[test]
fn mtoon_shade_emission_and_tiling_are_mtoon_0s() {
    let m = material(json!({
        "shader": "VRM/MToon", "floats": {"_ShadeShift": -0.5, "_ShadeToony": 0.9, "_OutlineWidthMode": 1},
        "colors": {"_EmissionColor": [2.0, 0.5, 0, 1]},
        "textures": {"_MainTex": tex([2.0, 3.0, 0.25, 0.5]), "_ShadeTexture": tex([1.0, 1.0, 0.0, 0.0]),
            "_BumpMap": tex([1.0, 1.0, 0.0, 0.0]), "_EmissionMap": tex([1.0, 1.0, 0.0, 0.0]),
            "_OutlineWidthTexture": tex([1.0, 1.0, 0.0, 0.0]), "_SphereAdd": tex([5.0, 5.0, 0.0, 0.0])},
    }));
    let t = toon(&m);
    assert!(close(t.shade_shift, 0.425) && close(t.shade_toony, 0.925), "{t:?}");
    assert_eq!(emissive(t), [2.0, 0.5, 0.0]);
    let tiled = [
        t.base_color_tex,
        t.shade_tex,
        t.normal.map(|n| n.tex),
        t.emission.unwrap().tex,
        t.outline.unwrap().width_tex,
    ];
    assert_eq!(tiled.map(|t| t.unwrap().scale_offset), [[2.0, 3.0, 0.25, -2.5]; 5]);
    assert_eq!(t.matcaps[0].tex.unwrap().scale_offset, [1.0, 1.0, 0.0, 0.0]);

    let mut red = std::io::Cursor::new(Vec::new());
    let image = image::RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0]));
    image.write_to(&mut red, image::ImageFormat::Png).unwrap();
    let x = json!({
        "shader": "VRM/MToon", "floats": {"_OutlineWidthMode": 1, "_OutlineWidth": 0.5, "_UvAnimScrollX": 1.0},
        "colors": {"_RimColor": [0.5, 3.0, 0, 1]},
        "textures": {"_MainTex": tex([1.0, 1.0, 0.0, 0.0]), "_OutlineWidthTexture": tex([1.0, 1.0, 0.0, 0.0]),
            "_RimTexture": tex([1.0, 1.0, 0.0, 0.0]), "_ShadingGradeTexture": {"index": null, "scale_offset": [1, 1, 0, 0]}},
    });
    let i = import(&gltf_png(x, red.get_ref()), &Limits::default(), |_| None).unwrap();
    let t = toon(&i.avatar.materials[0]);
    assert_eq!(rim_color(t), [0.5, 3.0, 0.0]);
    let width = t.outline.unwrap().width_tex.unwrap().texture;
    assert_ne!(width, t.base_color_tex.unwrap().texture);
    assert_eq!(
        i.warnings,
        [
            "material `m`: MToon UV animation (_UvAnimScrollX) dropped",
            "material `m`: MToon rim texture (_RimTexture) dropped",
        ]
    );
}

#[test]
fn uts2_maps_shade_step_feather_and_outline() {
    let m = material(json!({
        "shader": "Hidden/InternalErrorShader", "keywords": ["_OUTLINE_NML"],
        "floats": {"_utsVersion": 2.08, "_BaseColor_Step": 0.7, "_BaseShade_Feather": 0.2, "_Outline_Width": 2,
            "_CullMode": 0, "_RimLight": 1, "_ShadeColor_Step": 0.4, "_1st2nd_Shades_Feather": 0.1},
        "colors": {"_BaseColor": [1, 1, 1, 1], "_1st_ShadeColor": [0, 0, 1, 1], "_RimLightColor": [1, 0, 0, 1],
            "_Color": [0, 1, 0, 1], "_2nd_ShadeColor": [1, 0, 0, 1]},
        "textures": {"_MainTex": tex([1.0, 1.0, 0.0, 0.0])},
    }));
    let t = toon(&m);
    assert_eq!(t.base_color, [1.0; 4], "UTS2 reads _BaseColor, not _Color");
    assert_eq!(t.shade_color, [0.0, 0.0, 1.0]);
    // Shaded below half-Lambert 0.5, lit above 0.7: MToon's shift -0.2 and toony 0.8 (as lilToon's test).
    assert!(close(t.shade_shift, -0.2) && close(t.shade_toony, 0.8));
    // The second shade below 0.3 to 0.4: lilToon's second band, border 0.35 and blur 0.1.
    let b = t.shade.expect("second shade");
    assert_eq!(
        (b.second_color, b.second_strength, b.strength),
        ([1.0, 0.0, 0.0], 1.0, 1.0)
    );
    assert!(close(b.second_border, 0.35) && close(b.second_blur, 0.1) && b.border_color == [0.0; 3]);
    assert!(close(outline_width(t), 0.002) && rim_color(t) == [1.0, 0.0, 0.0] && m.double_sided);
}

/// UTS2 shades with the main texture's sample where `_Use_BaseAs1st` is on, whatever `_1st_ShadeMap` holds
/// (`UCTS_DoubleShadeWithFeather.cginc`).
#[test]
fn uts2_shades_with_the_main_texture_where_it_says_so() {
    let shade = |values: Value| {
        let mut x = json!({"shader": "UnityChanToonShader/Toon_DoubleShadeWithFeather",
            "textures": {"_MainTex": tex([2.0, 3.0, 0.25, 0.5]), "_1st_ShadeMap": tex([1.0, 1.0, 0.0, 0.0])}});
        x.as_object_mut().unwrap().extend(values.as_object().unwrap().clone());
        toon(&material(x)).shade_tex.unwrap().scale_offset
    };
    let (own, main) = ([1.0, 1.0, 0.0, 0.0], [2.0, 3.0, 0.25, -2.5]);
    assert_eq!(shade(json!({})), own);
    assert_eq!(shade(json!({"floats": {"_Use_BaseAs1st": 0}})), own);
    assert_eq!(shade(json!({"floats": {"_Use_BaseAs1st": 1}})), main);
    assert_eq!(shade(json!({"ints": {"_Use_BaseAs1st": 1}})), main);
}

/// `_1st_ShadeMap ("1st_ShadeMap", 2D) = "white"` and `lerp(tex2D(_1st_ShadeMap, ..), _MainTex_var, _Use_BaseAs1st)`: without a map
/// UTS2 shades in the flat `_1st_ShadeColor`, unless it takes the main texture's sample.
#[test]
fn uts2_without_a_shade_map_shades_in_one_colour() {
    let main = tex([2.0, 3.0, 0.25, 0.5]);
    let empty = json!({"index": null, "scale_offset": [1, 1, 0, 0]});
    for shader in ["DoubleShadeWithFeather", "ShadingGradeMap"] {
        for textures in [
            json!({"_MainTex": main}),
            json!({"_MainTex": main, "_1st_ShadeMap": empty}),
        ] {
            let shade = |base_as_first: u32| {
                let i = import_material(json!({"shader": format!("UnityChanToonShader/Toon_{shader}"),
                    "floats": {"_Use_BaseAs1st": base_as_first}, "colors": {"_1st_ShadeColor": [1, 0, 0, 1]},
                    "textures": textures}));
                assert!(i.warnings.is_empty(), "{:?}", i.warnings);
                let t = toon(&i.avatar.materials[0]);
                assert_eq!((t.shade_color, i.avatar.textures.len()), ([1.0, 0.0, 0.0], 1));
                (t.shade_tex, t.base_color_tex)
            };
            let (flat, base) = shade(0);
            assert!(flat.is_none() && base.is_some(), "{shader} {textures}");
            let (followed, base) = shade(1);
            assert_eq!(followed, base, "{shader} {textures}");
        }
    }
}

/// `_OUTLINE_POS` doubles the width (`UCTS_Outline.cginc`); its direction is reported.
#[test]
fn uts2_outline_by_position_is_twice_as_wide() {
    let outline = |keywords: &[&str], width: f32| {
        let i = import_material(
            json!({"shader": "UnityChanToonShader/Toon_DoubleShadeWithFeather", "keywords": keywords,
            "floats": {"_Outline_Width": width}}),
        );
        (outline_width(toon(&i.avatar.materials[0])), i.warnings.len())
    };
    assert_eq!(outline(&["_OUTLINE_NML"], 1.0), (0.001, 0));
    assert_eq!(outline(&["_OUTLINE_POS"], 1.0), (0.002, 1));
    assert_eq!(outline(&["_OUTLINE_POS"], 0.0), (0.0, 0));
    assert_eq!(outline(&["_OUTLINE_NML", "_OUTLINE_POS"], 1.0), (0.001, 0));
}

#[test]
fn standard_vrchat_mobile_unlit_and_unknown_shaders() {
    let m = material(json!({
        "shader": "Standard", "render_queue": -1, "keywords": [],
        "floats": {"_Metallic": 0.25, "_Glossiness": 0.75, "_Mode": 1, "_Cutoff": 0.4},
        "colors": {"_EmissionColor": [1, 1, 1, 1]},
        "textures": {"_EmissionMap": tex([1.0, 1.0, 0.0, 0.0])},
    }));
    let MaterialModel::Pbr(p) = &m.model else {
        panic!("{m:?}")
    };
    assert_eq!((p.metallic, p.roughness), (0.25, 0.25));
    assert_eq!(
        (p.emissive, p.emissive_tex.is_none()),
        ([0.0; 3], true),
        "emission needs the _EMISSION keyword"
    );
    assert_eq!(m.alpha, AlphaMode::Mask { cutoff: 0.4 });

    let m = material(json!({"shader": "VRChat/Mobile/MatCap Lit", "textures": {"_MatCap": tex([1.0, 1.0, 0.0, 0.0])}}));
    assert!(toon(&m).matcaps.first().and_then(|m| m.tex).is_some() && toon(&m).matcaps[0].strength == 1.0);
    assert_eq!(
        toon(&m).matcaps[0].blend,
        MatcapBlend::Multiply,
        "MatCap Lit multiplies"
    );

    // Toon Lit and MatCap Lit are unshaded and have no colour or emission: leftovers of earlier
    // shaders are ignored (#101). Toon Standard keeps its emission.
    let leftovers = json!({"_Color": [0.5, 0.5, 0.5, 1], "_EmissionColor": [1, 0, 0, 1]});
    let emission = json!({"_MainTex": tex([1.0, 1.0, 0.0, 0.0]), "_EmissionMap": tex([1.0, 1.0, 0.0, 0.0])});
    for shader in ["VRChat/Mobile/Toon Lit", "VRChat/Mobile/MatCap Lit"] {
        let m = material(json!({"shader": shader, "colors": leftovers, "textures": emission}));
        let t = toon(&m);
        assert_eq!((t.base_color, t.shade_color), ([1.0; 4], [1.0; 3]), "{shader}");
        assert_eq!(t.shade_tex, t.base_color_tex, "{shader}");
        assert_eq!(
            (emissive(t), t.emission.and_then(|e| e.tex)),
            ([0.0; 3], None),
            "{shader}"
        );
    }
    let m = material(
        json!({"shader": "VRChat/Mobile/Toon Standard", "colors": leftovers, "textures": emission,
        "floats": {"_EmissionStrength": 1.5}}),
    );
    assert_eq!(emissive(toon(&m)), [1.5, 0.0, 0.0], "colour times strength");
    assert!(toon(&m).emission.and_then(|e| e.tex).is_some());

    let m = material(json!({"shader": "VRChat/Mobile/Particles/Additive"}));
    assert!(matches!(m.model, MaterialModel::Unlit(_)) && m.alpha == AlphaMode::Blend { writes_depth: false });

    let imported = import_material(json!({"shader": "Toony/Unknown", "floats": {"_Cull": 0}}));
    let m = &imported.avatar.materials[0];
    assert!(m.double_sided && toon(m).shade_color == [0.75; 3]);
    assert!(
        imported.warnings.iter().any(|w| w.contains("Toony/Unknown")),
        "{:?}",
        imported.warnings
    );
}

/// Malformed extensions fail the import; a texture index past the textures drops the slot with a warning.
#[test]
fn hostile_toon_materials() {
    for bad in [
        json!({"floats": {}}),
        json!({"shader": "x", "floats": {"_A": "one"}}),
        json!({"shader": "x", "extra": 1}),
    ] {
        let e = import(&gltf(bad), &Limits::default(), |_| None).expect_err("malformed");
        assert!(e.to_string().contains("X_toon_material"), "{e}");
    }
    let imported = import_material(
        json!({"shader": "Standard", "textures": {"_MainTex": {"index": 9, "scale_offset": [1, 1, 0, 0]}}}),
    );
    assert!(
        imported.warnings.iter().any(|w| w.contains("texture 9")),
        "{:?}",
        imported.warnings
    );
}

#[test]
fn liltoon_emission_gradient_stays_a_texture_on_the_material() {
    // A 2x1 gradient, white then black.
    let mut png = Vec::new();
    let img = image::RgbaImage::from_raw(2, 1, vec![255, 255, 255, 255, 0, 0, 0, 255]).unwrap();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let x = json!({
        "shader": "lilToon", "render_queue": -1,
        "floats": {"_UseEmission": 1, "_EmissionUseGrad": 1},
        "colors": {"_EmissionColor": [2, 2, 2, 1]},
        "textures": {"_EmissionGradTex": tex([1.0, 1.0, 0.0, 0.0])},
    });
    let imported = import(&gltf_png(x, &png), &Limits::default(), |_| None).unwrap();
    let t = toon(&imported.avatar.materials[0]);
    // `[HDR]` 2 reaches the shader as saved (ADR 0062); the shader multiplies the gradient in.
    assert!(close(emissive(t)[0], 2.0), "{:?}", emissive(t));
    let g = t.emission.and_then(|e| e.gradient).expect("the gradient");
    assert_eq!((g.scale_offset, g.scroll), ([0.0, 0.0, 0.0, 0.5], [1.0, 0.0]));
}

#[test]
fn hdr_emission_colours_stay_as_saved_and_plain_ones_linearise() {
    // UTS2 and Poiyomi declare their emission colours `[HDR]` (Unity passes them unconverted); Standard does not.
    let uts2 = material(json!({
        "shader": "UnityChanToonShader/Toon_DoubleShadeWithFeather", "floats": {"_utsVersion": 2},
        "colors": {"_Emissive_Color": [0.5, 0.5, 0.5, 1]},
    }));
    assert!(close(emissive(toon(&uts2))[0], 0.5), "{:?}", emissive(toon(&uts2)));
    let poiyomi = material(json!({
        "shader": "Hidden/.poiyomi/• Poiyomi Toon •/Body", "floats": {"_EnableEmission": 1},
        "colors": {"_EmissionColor": [0.5, 0.5, 0.5, 1]},
    }));
    assert!(
        close(emissive(toon(&poiyomi))[0], 0.5),
        "{:?}",
        emissive(toon(&poiyomi))
    );
}

#[test]
fn poiyomi_matcaps_take_their_largest_weight_and_tint() {
    let matcap = |floats: Value, keywords: Value| {
        let mut f = json!({"_MatcapEnable": 1, "_MatcapIntensity": 2});
        f.as_object_mut().unwrap().extend(floats.as_object().unwrap().clone());
        let t = tex([1.0, 1.0, 0.0, 0.0]);
        toon(&material(json!({
            "shader": "Hidden/.poiyomi/• Poiyomi Toon •/Body", "floats": f, "keywords": keywords,
            "colors": {"_MatcapColor": [0.5, 0.5, 0.5, 1], "_Matcap2Color": [1, 0, 0, 1]},
            "textures": {"_Matcap": t, "_MatcapMask": t, "_Matcap2": t, "_Matcap2Mask": t},
        })))
        .clone()
    };
    let t = matcap(
        json!({"_MatcapReplace": 0.02, "_MatcapEmissionStrength": 0.01}),
        json!([]),
    );
    assert_eq!(
        (t.matcaps[0].blend, t.matcaps[0].strength, t.matcaps[0].emission),
        (MatcapBlend::Replace, 0.02, 0.01)
    );
    assert!(close(t.matcaps[0].color[0], 0.21404114 * 2.0) && t.matcaps[0].mask_tex.is_some());
    let t = matcap(json!({"_MatcapMultiply": 0.5}), json!([]));
    assert_eq!(
        (t.matcaps[0].blend, t.matcaps[0].strength),
        (MatcapBlend::Multiply, 0.5)
    );
    let t = matcap(json!({"_MatcapAdd": 0.25, "_MatcapEmissionStrength": 0.5}), json!([]));
    assert_eq!(
        (t.matcaps[0].blend, t.matcaps[0].strength, t.matcaps[0].emission),
        (MatcapBlend::Add, 0.75, 0.0)
    );
    // KohzieBoi: a faint first matcap and a second that replaces and emits, under the keyword.
    let kohzie = json!({"_MatcapReplace": 0.02, "_Matcap2Enable": 1, "_Matcap2Replace": 1,
        "_Matcap2EmissionStrength": 1, "_Matcap2MaskUV": 1});
    let t = matcap(kohzie.clone(), json!(["COLOR_GRADING_HDR_3D"]));
    assert_eq!(
        (t.matcaps[0].blend, t.matcaps[0].strength),
        (MatcapBlend::Replace, 0.02)
    );
    let m = t.matcaps[1];
    assert_eq!((m.blend, m.strength, m.emission), (MatcapBlend::Replace, 1.0, 1.0));
    assert_eq!(m.color, [1.0, 0.0, 0.0], "its own tint, intensity 1 by default");
    assert!(m.tex.is_some());
    assert_eq!(m.mask_tex.map(|s| s.uv_set), Some(1));
    let t = matcap(kohzie, json!([]));
    assert!(
        (t.matcaps.len() < 2),
        "without the keyword the second matcap is compiled out"
    );
}

#[test]
fn poiyomi_slots_read_the_uv_set_their_uv_property_names() {
    let t = tex([1.0, 1.0, 0.0, 0.0]);
    let imported = import_material(json!({
        "shader": "Hidden/.poiyomi/• Poiyomi Toon •/Body",
        "floats": {"_MainTextureUV": 1, "_EmissionMapUV": 1, "_MatcapMaskUV": 1, "_BumpMapUV": 2,
            "_EnableEmission": 1, "_MatcapEnable": 1, "_MatcapAdd": 1},
        "textures": {"_MainTex": t, "_EmissionMap": t, "_Matcap": t, "_MatcapMask": t, "_BumpMap": t},
    }));
    let t = toon(&imported.avatar.materials[0]);
    let uv = |s: Option<civbb_format::material::TextureSlot>| s.expect("slot").uv_set;
    assert_eq!(
        [t.base_color_tex, t.emission.and_then(|e| e.tex), t.matcaps[0].mask_tex].map(uv),
        [1, 1, 1]
    );
    assert_eq!(uv(t.shade_tex), 1, "the shade takes the main texture");
    assert_eq!(uv(t.normal.map(|n| n.tex)), 0, "UV2 has no counterpart");
    assert!(
        imported.warnings.iter().any(|w| w.contains("_BumpMapUV")),
        "{:?}",
        imported.warnings
    );
}

#[test]
fn poiyomi_without_a_ramp_texture_is_unshaded() {
    // Poiyomi 7.3 lights through `_ToonRamp`, white by default: without one, the shade is the lit colour.
    let shade = |floats: Value, textures: Value| {
        let m = material(json!({
            "shader": "Hidden/.poiyomi/• Poiyomi Toon •/Body", "floats": floats, "textures": textures,
            "colors": {"_Color": [0.5, 0.5, 0.5, 1]},
        }));
        (toon(&m).shade_color, toon(&m).base_color)
    };
    let (s, b) = shade(json!({"_LightingMode": 4}), json!({}));
    assert_eq!(s, [b[0], b[1], b[2]]);
    let (s, b) = shade(json!({}), json!({"_ToonRamp": tex([1.0, 1.0, 0.0, 0.0])}));
    assert!(s[0] < b[0], "a ramp texture keeps the plain toon shade");
    let (s, b) = shade(json!({"_LightingRampType": 1}), json!({}));
    assert!(s[0] < b[0], "the math gradient keeps the plain toon shade");
}

#[test]
fn toon_standard_shades_by_its_ramp_with_an_albedo_coloured_shadow() {
    // A 4x1 linear ramp, dark then bright: it rises between the second and third texel centres in half-Lambert terms.
    let mut png = Vec::new();
    let img =
        image::RgbaImage::from_raw(4, 1, [51, 51, 255, 255].iter().flat_map(|&v| [v, v, v, 255]).collect()).unwrap();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let standard = |floats: Value, ramp: bool| {
        let textures = if ramp {
            json!({"_MainTex": tex([1.0, 1.0, 0.0, 0.0]), "_Ramp": tex([1.0, 1.0, 0.0, 0.0])})
        } else {
            json!({"_MainTex": tex([1.0, 1.0, 0.0, 0.0])})
        };
        let x = json!({"shader": "VRChat/Mobile/Toon Standard", "floats": floats, "textures": textures});
        let imported = import(&gltf_png(x, &png), &Limits::default(), |_| None).unwrap();
        toon(&imported.avatar.materials[0]).clone()
    };
    let t = standard(json!({"_ShadowAlbedo": 0.25, "_ShadowBoost": 0.1}), true);
    // `lerp(albedo * _ShadowAlbedo, 1, min(1, ramp + boost))` times the albedo: the shade colour times the main
    // texture times the albedo again, mixed in by one minus the darkest brightness (0.2 + 0.1).
    assert_eq!((t.shade_color, t.shade_tex), ([0.25; 3], t.base_color_tex));
    let b = t.shade.expect("ramp");
    assert!(close(b.main_strength, 1.0) && close(b.strength, 0.7), "{b:?}");
    assert_eq!((b.second_strength, b.border_color), (0.0, [0.0; 3]));
    // Dark up to half-Lambert 0.375, bright from 0.625: MToon's shift 0 and toony 0.75.
    assert!(close(t.shade_shift, 0.0) && close(t.shade_toony, 0.75), "{t:?}");
    assert!(t.light_clamp.is_some(), "_LimitBrightness defaults to on");
    // Without a ramp (the shader's default is white) or with a flat one, the surface is unshaded.
    let t = standard(json!({"_LimitBrightness": 0}), false);
    assert!(close(t.shade.expect("ramp").strength, 0.0));
    assert_eq!(t.light_clamp, None, "unlimited: light plus ambient, unclamped");
}

#[test]
fn tsf_is_an_unlit_matcap_times_the_texture() {
    let m = material(json!({
        "shader": "TSF/BaseOutline1", "keywords": ["_TEX_ON"],
        "floats": {"_Brightness": 2, "_Outline": 0.12},
        "colors": {"_Color": [0, 0, 0, 1], "_OutlineColor": [0, 0, 0, 1]},
        "textures": {"_MainTex": tex([1.0, 1.0, 0.0, 0.0]), "_ToonShade": tex([1.0, 1.0, 0.0, 0.0])},
    }));
    let t = toon(&m);
    // `_Color` tints only with `_COLOR_ON`; the light is exactly 1, so the shade is the lit colour.
    assert_eq!((t.base_color, t.shade_color), ([2.0, 2.0, 2.0, 1.0], [2.0; 3]));
    assert_eq!(
        t.light_clamp,
        Some(LightClamp {
            min: 1.0,
            max: 1.0,
            accents: Accents::default()
        })
    );
    assert!(t.base_color_tex.is_some() && t.matcaps.first().and_then(|m| m.tex).is_some());
    assert_eq!(
        (t.matcaps[0].blend, t.matcaps[0].strength),
        (MatcapBlend::Multiply, 1.0)
    );
    assert!(close(outline_width(t), 0.0012) && t.outline.unwrap().color == [0.0; 3]);

    let m = material(json!({
        "shader": "TSF/Base1", "keywords": ["_COLOR_ON"], "colors": {"_Color": [0, 0, 0, 1]},
        "textures": {"_MainTex": tex([1.0, 1.0, 0.0, 0.0])},
    }));
    let t = toon(&m);
    assert_eq!(t.base_color, [0.0, 0.0, 0.0, 1.0], "tinted");
    assert!(t.base_color_tex.is_none(), "no texture without _TEX_ON");
    assert_eq!(outline_width(t), 0.0);
}

/// lilToon multiplies the outline width by its mask's R channel (`lilGetOutlineWidth`), UTS2 by its sampler's
/// (`UCTS_Outline.cginc`), the renderer by G: a mask where they differ gets a grey copy of R, a grey one stays as it is.
#[test]
fn liltoon_and_uts2_outline_widths_are_the_red_channel() {
    let mask = tex([1.0, 1.0, 0.0, 0.0]);
    let liltoon = json!({"shader": "", "shader_guid": LTS_TRANS_O, "textures": {"_OutlineWidthMask": mask}});
    let uts2 = json!({"shader": "UnityChanToonShader/Toon_DoubleShadeWithFeather", "keywords": ["_OUTLINE_NML"],
        "floats": {"_Outline_Width": 2}, "textures": {"_Outline_Sampler": mask}});
    let width = |x: &Value, texel: [u8; 3]| {
        let mut png = std::io::Cursor::new(Vec::new());
        let image = image::RgbImage::from_pixel(1, 1, image::Rgb(texel));
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let i = import(&gltf_png(x.clone(), png.get_ref()), &Limits::default(), |_| None).unwrap();
        let slot = toon(&i.avatar.materials[0]).outline.unwrap().width_tex.unwrap();
        let blob = &i.blobs[&i.avatar.textures[slot.texture as usize].blob];
        (
            image::load_from_memory(blob).unwrap().into_rgb8().into_raw(),
            i.avatar.textures.len(),
        )
    };
    for x in [&liltoon, &uts2] {
        assert_eq!(width(x, [200, 0, 90]), (vec![200; 3], 2));
        assert_eq!(width(x, [200, 200, 90]), (vec![200, 200, 90], 1));
    }
}

/// lilToon tiles the normal map and the matcap's mask on top of the main texture's tiling (`LIL_SAMPLE_2D_ST` of `uvMain`):
/// here V-up `(v * 3 + 0.5) * 5 + 0.25`.
#[test]
fn liltoon_normal_map_and_matcap_mask_are_tiled_over_the_main_tiling() {
    let own = tex([4.0, 5.0, 0.5, 0.25]);
    let m = material(
        json!({"shader": "lilToon", "floats": {"_UseBumpMap": 1, "_UseMatCap": 1},
        "textures": {"_MainTex": tex([2.0, 3.0, 0.25, 0.5]), "_BumpMap": own, "_MatCapBlendMask": own}}),
    );
    let t = toon(&m);
    let slots = [t.normal.unwrap().tex, t.matcaps[0].mask_tex.unwrap()];
    assert_eq!(slots.map(|s| s.scale_offset), [[8.0, 15.0, 1.5, 1.0 - 15.0 - 2.75]; 2]);
}

/// lilToon samples the shadow colour texture at the main texture's coordinates (`lilGetShading`).
#[test]
fn liltoon_shadow_colour_texture_takes_the_main_tiling() {
    let own = tex([5.0, 5.0, 0.0, 0.0]);
    let main = tex([2.0, 3.0, 0.25, 0.5]);
    let m = material(json!({"shader": "lilToon", "floats": {"_UseShadow": 1},
        "textures": {"_MainTex": main, "_ShadowColorTex": own}}));
    assert_eq!(toon(&m).shade_tex.unwrap().scale_offset, [2.0, 3.0, 0.25, -2.5]);
}

/// lilToon samples the outline width mask at the main texture's coordinates (`lil_common_vert.hlsl`), the outline's colour
/// texture at its own.
#[test]
fn liltoon_outline_width_mask_takes_the_main_tiling() {
    let own = tex([5.0, 5.0, 0.0, 0.0]);
    for index in [json!(0), json!(null)] {
        let m = material(json!({"shader": "", "shader_guid": LTS_TRANS_O, "textures": {
            "_MainTex": {"index": index, "scale_offset": [2, 3, 0.25, 0.5]}, "_OutlineWidthMask": own, "_OutlineTex": own}}));
        let o = toon(&m).outline.unwrap();
        assert_eq!(o.width_tex.unwrap().scale_offset, [2.0, 3.0, 0.25, -2.5]);
        assert_eq!(o.tex.unwrap().scale_offset, [5.0, 5.0, 0.0, -4.0]);
    }
}

/// lilToon Lite reads neither the matcap's tint, blend and mask nor the shadow's colours and strength, and has no normal map,
/// rim shade or tone correction (`LIL_LITE` in `lil_common_frag.hlsl`): what the full shader left behind changes nothing.
#[test]
fn liltoon_lite_ignores_what_only_the_full_shader_reads() {
    let map = tex([1.0, 1.0, 0.0, 0.0]);
    let mut png = std::io::Cursor::new(Vec::new());
    let opaque = image::RgbImage::new(1, 1);
    opaque.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let lite = |floats: Value, colors: Value, textures: Value| {
        let mut x = json!({"shader": "Hidden/lilToonLite", "colors": {"_Color": [0.5, 0.5, 0.5, 1], "_RimColor": [1, 0, 0, 0.5]},
            "floats": {"_UseShadow": 1, "_UseMatCap": 1, "_UseRim": 1, "_ShadowBorder": 0.6, "_ShadowBorderRange": 0.2},
            "textures": {"_MainTex": map, "_MatCapTex": map}});
        for (k, more) in [("floats", floats), ("colors", colors), ("textures", textures)] {
            x[k].as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        }
        let i = import(&gltf_png(x, png.get_ref()), &Limits::default(), |_| None).unwrap();
        (toon(&i.avatar.materials[0]).clone(), i.warnings)
    };
    let (t, warnings) = lite(json!({}), json!({}), json!({}));
    assert!(warnings.is_empty(), "{warnings:?}");
    let left = lite(
        json!({"_UseBumpMap": 1, "_UseRimShade": 1, "_ShadowStrength": 0.5, "_ShadowMainStrength": 1, "_MatCapBlend": 0.3,
            "_MatCapBlendMode": 3, "_RimMainStrength": 1}),
        json!({"_ShadowColor": [0, 0, 1, 1], "_Shadow2ndColor": [0, 1, 0, 1], "_MatCapColor": [1, 0, 0, 0.5],
            "_MainTexHSVG": [0.5, 1, 1, 1]}),
        json!({"_BumpMap": map, "_MatCapBlendMask": map}),
    );
    assert_eq!(left, (t.clone(), vec![]));

    // Without its texture the shadow is the lit colour, and there is no second one.
    let half = 0.21404114; // sRGB 0.5 in linear
    assert!(close(t.shade_color[0], half) && t.shade_tex == t.base_color_tex);
    let bands = t.shade.unwrap();
    assert_eq!(
        (bands.strength, bands.second_strength, bands.border_range),
        (1.0, 0.0, 0.2)
    );
    let m = &t.matcaps[0];
    assert_eq!(
        (m.strength, m.color, m.blend, m.mask_tex),
        (1.0, [1.0; 3], MatcapBlend::Add, None)
    );
    let rim = t.rim.unwrap();
    assert_eq!(
        (rim.color, rim.main_strength),
        ([1.0, 0.0, 0.0], 0.0),
        "without the alpha"
    );

    // Its own: the matcap multiplies, the shadow's texture is the whole colour, the second one is reported.
    let (t, warnings) = lite(
        json!({"_MatCapMul": 1}),
        json!({}),
        json!({"_ShadowColorTex": map, "_Shadow2ndColorTex": map}),
    );
    assert_eq!((t.matcaps[0].blend, t.shade_color), (MatcapBlend::Multiply, [1.0; 3]));
    assert!(close(t.base_color[0], half) && t.shade_tex.is_some());
    assert_eq!(
        warnings,
        ["material `m`: lilToon Lite's second shadow (_Shadow2ndColorTex) dropped"]
    );

    // Nor do curves of the full shader's reach it.
    let animated = |shader: &str, name: &str| {
        let x = json!({"shader": shader, "floats": {"_UseShadow": 1, "_UseMatCap": 1}});
        let (a, _) = emission_clips(&[x], &[json!({name: flat_key(0.5)})]);
        a.clips[1].curves.len()
    };
    for name in ["_ShadowColor.r", "_BumpScale", "_MatCapBlend"] {
        let curves = ["lilToon", "Hidden/lilToonLite"].map(|shader| animated(shader, name));
        assert_eq!(curves, [1, 0], "{name}");
    }
}

/// lilToon's second matcap comes after the first, whose place stays empty where only the second is used; Lite has none.
#[test]
fn liltoons_second_matcap_follows_the_first() {
    let matcaps = |shader: &str, first: u32, lit: f32| {
        let m = material(json!({"shader": shader,
            "floats": {"_UseMatCap": first, "_UseMatCap2nd": 1, "_MatCap2ndBlend": 0.5, "_MatCap2ndBlendMode": 3,
                "_MatCap2ndEnableLighting": lit},
            "textures": {"_MatCapTex": tex([1.0, 1.0, 0.0, 0.0]), "_MatCap2ndTex": tex([1.0, 1.0, 0.0, 0.0])}}));
        let t = toon(&m);
        let shown = t.matcaps.iter().map(|m| (m.tex.is_some(), m.strength, m.blend));
        (shown.collect::<Vec<_>>(), t.light_clamp.unwrap().accents.matcap)
    };
    let second = (true, 0.5, MatcapBlend::Multiply);
    let first = (true, 1.0, MatcapBlend::Add);
    assert_eq!(matcaps("lilToon", 1, 0.25), (vec![first, second], 1.0));
    let none = (false, 0.0, MatcapBlend::Add);
    assert_eq!(matcaps("lilToon", 0, 0.25), (vec![none, second], 0.25));
    assert_eq!(matcaps("Hidden/lilToonLite", 0, 0.25), (vec![], 0.0));
}
