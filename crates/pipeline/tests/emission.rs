//! Emission as Unity shows it under clips (#281, recorded by `tools/unity-truth/Assets/Editor/Emission.cs`): a colour of which
//! clips animate only some components, and the Standard shader with and without its `_EMISSION` keyword.

use base64::Engine;
use civbb_anim::curve::eval;
use civbb_anim::material::{get, to_linear};
use civbb_format::Document;
use civbb_format::animator::{MeshProperty, Target};
use civbb_format::material::{Material, MaterialField, MaterialModel};
use civbb_format::math::Vec3;
use civbb_pipeline::gltf_import::{Imported, Limits, import};
use image::{Rgba, RgbaImage};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::unity_dialect::{emission_clips, emission_file, flat_key, import_emission};

#[derive(Deserialize)]
struct Recording {
    saved: [f32; 4],
    keys: [f32; 4],
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    shader: String,
    keyword: bool,
    /// The components each layer's clip animates.
    clips: Vec<String>,
    shown: [f32; 4],
}

/// The materials of `Body`'s submeshes.
fn materials(a: &Document) -> Vec<&Material> {
    let mesh = a.meshes.iter().find(|m| m.name == "Body").unwrap();
    let material = |s: &civbb_format::mesh::Submesh| &a.materials[s.material as usize];
    mesh.submeshes.iter().map(material).collect()
}

/// The emission colour of `Body`'s submesh `i` at the start of the clip after the fixture's own.
fn shown(a: &Document, i: usize) -> Vec3 {
    let stored = get(materials(a)[i], MaterialField::Emission).unwrap();
    std::array::from_fn(|c| {
        let value = a.clips[1].curves.iter().find_map(|x| match x.target {
            Target::Mesh {
                mesh: 0,
                property:
                    MeshProperty::Material {
                        field: MaterialField::Emission,
                        component,
                        srgb,
                    },
            } if component as usize == c => Some((eval(&x.keys, 0.0), srgb)),
            _ => None,
        });
        match value {
            Some((v, true)) => to_linear(v),
            Some((v, false)) => v,
            None => stored[c],
        }
    })
}

/// lilToon adds its emission's red, green and blue times the alpha to a surface.
#[test]
fn emission_curves_show_what_unity_shows() {
    let r: Recording = serde_json::from_str(include_str!("unity/emission.json")).unwrap();
    // Clips of two layers combine with each other's defaults here (ADR 0203), not as in Unity.
    for case in r.cases.iter().filter(|c| c.clips.len() < 2) {
        let standard = case.shader == "Standard";
        let x = if standard {
            let keywords = if case.keyword { vec!["_EMISSION"] } else { vec![] };
            json!({"shader": "Standard", "keywords": keywords, "colors": {"_EmissionColor": r.saved}})
        } else {
            json!({"shader": "lilToon", "floats": {"_UseEmission": 1}, "colors": {"_EmissionColor": r.saved}})
        };
        let curves = |components: &String| -> Value {
            let curve = |c: char| (format!("_EmissionColor.{c}"), flat_key(r.keys["rgba".find(c).unwrap()]));
            components.chars().map(curve).collect::<serde_json::Map<_, _>>().into()
        };
        let clips: Vec<Value> = case.clips.iter().map(curves).collect();
        let got = shown(&emission_clips(&[x], &clips).0, 0);
        let alpha = if standard { 1.0 } else { case.shown[3] };
        for (got, want) in got.into_iter().zip(case.shown) {
            let want = want * alpha;
            assert!(
                (got - want).abs() < 1e-4 * want.max(1.0),
                "{} {:?}: {got} for {want}",
                case.shader,
                case.clips
            );
        }
    }
}

/// A curve drives every material of a renderer. One of the Standard shader without its keyword stays dark all the same.
#[test]
fn a_standard_material_without_its_keyword_stays_dark_beside_one_that_glows() {
    let standard = |keywords: &[&str]| json!({"shader": "Standard", "keywords": keywords, "colors": {"_EmissionColor": [1, 1, 1, 1]}});
    let clip = json!({"_EmissionColor.r": flat_key(1.0)});
    let (a, lost) = emission_clips(&[standard(&["_EMISSION"]), standard(&[])], std::slice::from_ref(&clip));
    assert!(lost.is_empty(), "{lost:?}");
    assert_eq!([shown(&a, 0), shown(&a, 1)], [[1.0, 0.0, 0.0]; 2]);
    let dark = |m: &Material| match &m.model {
        MaterialModel::Pbr(p) => p.emissive_tex.map(|t| a.textures[t.texture as usize].name.clone()),
        other => panic!("{other:?}"),
    };
    let m = materials(&a);
    assert_eq!([dark(m[0]), dark(m[1])], [None, Some("black".into())]);

    // Its saved colour is none of the renderer's.
    let poiyomi = json!({"shader": "Hidden/.poiyomi/Poiyomi Toon/Body", "floats": {"_EnableEmission": 1, "_EmissionStrength": 3},
        "colors": {"_EmissionColor": [1, 1, 1, 1]}});
    let strength = json!({"_EmissionStrength": flat_key(2.0)});
    let (a, lost) = emission_clips(&[standard(&[]), poiyomi], &[strength]);
    assert!(lost.is_empty(), "{lost:?}");
    assert_eq!(shown(&a, 1), [2.0; 3]);

    // Alone it takes no curves.
    let (a, _) = emission_clips(&[standard(&[])], &[clip]);
    assert_eq!((a.clips[1].curves.len(), a.textures.len()), (0, 0));
}

/// So does one that a clip swaps in, where the emission of the material it replaces is animated.
#[test]
fn a_standard_material_without_its_keyword_stays_dark_when_swapped_in() {
    let standard = |keywords: &[&str]| json!({"shader": "Standard", "keywords": keywords, "colors": {"_EmissionColor": [1, 1, 1, 1]}});
    let emissive_tex = |curves: &Value| {
        let mut file = emission_file(&[standard(&["_EMISSION"]), standard(&[])], std::slice::from_ref(curves));
        let dark = file["meshes"][0]["primitives"].as_array_mut().unwrap().pop().unwrap()["material"].clone();
        let clip = file["extensions"]["X_animator"]["clips"][1]["curves"]
            .as_array_mut()
            .unwrap();
        clip.push(json!({"binding": {"path": "Body", "property": {"MaterialSlot": 0}}, "keys": flat_key(dark.as_f64().unwrap() as f32)}));
        let (a, lost) = import_emission(&file);
        assert!(lost.is_empty(), "{lost:?}");
        match &a.materials[dark.as_u64().unwrap() as usize].model {
            MaterialModel::Pbr(p) => p.emissive_tex.map(|t| a.textures[t.texture as usize].name.clone()),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        emissive_tex(&json!({"_EmissionColor.r": flat_key(1.0)})),
        Some("black".into())
    );
    assert_eq!(emissive_tex(&json!({"_Metallic": flat_key(1.0)})), None);
}

/// A lilToon material (with `more` of its properties) of an emission map, texture 0, and a mask, texture 1.
fn liltoon(more: Value, map: &RgbaImage, mask: &RgbaImage) -> Imported {
    let uri = |image: &RgbaImage| {
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = base64::engine::general_purpose::STANDARD.encode(png.get_ref());
        json!({"uri": format!("data:image/png;base64,{png}")})
    };
    let mut x =
        json!({"shader": "lilToon", "floats": {"_UseEmission": 1}, "colors": {"_EmissionColor": [1, 1, 1, 0.5]}});
    for (k, v) in more.as_object().unwrap() {
        match v {
            Value::Object(v) if x[k].is_object() => x[k].as_object_mut().unwrap().extend(v.clone()),
            _ => x[k] = v.clone(),
        }
    }
    let doc = json!({"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}], "nodes": [{}],
        "extensionsUsed": ["X_toon_material"], "materials": [{"extensions": {"X_toon_material": x}}, {"extensions": {"X_toon_material": x}}],
        "images": [uri(map), uri(mask)], "textures": [{"source": 0}, {"source": 1}]});
    import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), |_| None).unwrap()
}

/// lilToon blends its emission in by `_EmissionBlend` (`lilEmission`), other blend modes than adding are reported.
#[test]
fn liltoon_emission_is_scaled_by_its_blend() {
    let one = RgbaImage::new(1, 1);
    let emission = |floats: Value| {
        let i = liltoon(json!({"floats": floats}), &one, &one);
        (
            get(&i.avatar.materials[0], MaterialField::Emission).unwrap()[0],
            i.warnings,
        )
    };
    assert_eq!(emission(json!({"_EmissionBlend": 0.25})), (0.125, vec![]));
    assert_eq!(emission(json!({"_EmissionBlendMode": 1})), (0.5, vec![]));
    let (_, warnings) = emission(json!({"_EmissionBlendMode": 3}));
    assert_eq!(
        warnings,
        ["X_toon_material: lilToon _EmissionBlendMode 3 has no counterpart; the emission adds"]
    );
    assert_eq!(
        emission(json!({"_EmissionBlendMode": 3, "_EmissionBlend": 0})),
        (0.0, vec![])
    );

    // Under curves too.
    let x = json!({"shader": "lilToon", "floats": {"_UseEmission": 1, "_EmissionBlend": 0.25}});
    let clip = |alpha: f32| json!({"_EmissionColor.r": flat_key(2.0), "_EmissionColor.a": flat_key(alpha)});
    let (a, _) = emission_clips(&[x], &[clip(0.5), clip(1.0)]);
    assert!(
        (shown(&a, 0)[0] - to_linear(2.0) * 0.125).abs() < 1e-5,
        "{:?}",
        shown(&a, 0)
    );
}

/// The emission's mask multiplies its map, both with their alpha: one texture of both, as large as the larger. A mask that
/// cannot is reported.
#[test]
fn liltoon_emission_mask_is_multiplied_into_the_map() {
    let map = RgbaImage::from_fn(2, 2, |x, _| {
        Rgba(if x == 0 {
            [255, 128, 0, 255]
        } else {
            [255, 255, 255, 51]
        })
    });
    let tex = |i: u32, scale: f32| json!({"index": i, "scale_offset": [scale, 1, 0, 0]});
    let shown = |more: Value, mask: &RgbaImage| {
        let i = liltoon(more, &map, mask);
        let tex = |m: &Material| match &m.model {
            MaterialModel::Toon(t) => t.emission.unwrap().tex,
            other => panic!("{other:?}"),
        };
        let slot = tex(&i.avatar.materials[0]);
        assert_eq!(slot, tex(&i.avatar.materials[1]), "made once");
        let texels = slot.map(|s| {
            let blob = &i.blobs[&i.avatar.textures[s.texture as usize].blob];
            (image::load_from_memory(blob).unwrap().into_rgba8(), s.scale_offset[0])
        });
        (texels, i.warnings)
    };
    let both = json!({"textures": {"_EmissionMap": tex(0, 2.0), "_EmissionBlendMask": tex(1, 2.0)}});
    let grey = |w| RgbaImage::from_pixel(w, w, Rgba([128, 128, 128, 255]));
    // 128 is 0.2159 linear: 0.0466 of a half twice, 0.0432 of a fifth.
    let want = RgbaImage::from_fn(4, 4, |x, _| {
        Rgba(if x < 2 { [128, 61, 0, 255] } else { [59, 59, 59, 255] })
    });
    let (got, warnings) = shown(both.clone(), &grey(2));
    let small = RgbaImage::from_fn(2, 2, |x, y| *want.get_pixel(2 * x, y));
    assert_eq!((got, warnings), (Some((small, 2.0)), vec![]));
    // A larger mask gives its size, the map between its texels blended.
    let (got, _) = shown(both.clone(), &grey(4));
    let got = got.unwrap().0;
    assert_eq!(got.dimensions(), (4, 4));
    assert_eq!(
        [got.get_pixel(0, 0), got.get_pixel(3, 3)],
        [want.get_pixel(0, 0), want.get_pixel(3, 3)]
    );
    // Without a map the mask alone; a white one leaves the map; the multi shader reads it by keyword.
    let alone = json!({"textures": {"_EmissionBlendMask": tex(1, 1.0)}});
    assert_eq!(shown(alone, &grey(1)).0, Some((grey(1), 1.0)));
    // The map's alpha counts without a mask too: a fifth is 124.
    let faded = RgbaImage::from_fn(2, 2, |x, _| {
        Rgba(if x == 0 {
            [255, 128, 0, 255]
        } else {
            [124, 124, 124, 255]
        })
    });
    let plain = Some((faded, 2.0));
    let white = RgbaImage::from_pixel(1, 1, Rgba([255; 4]));
    assert_eq!(shown(both.clone(), &white), (plain.clone(), vec![]));
    let mut multi = both.clone();
    multi["shader"] = json!("_lil/lilToonMulti");
    assert_eq!(shown(multi.clone(), &grey(2)), (plain.clone(), vec![]));
    multi["keywords"] = json!(["_SUNDISK_SIMPLE"]);
    assert_ne!(shown(multi, &grey(2)).0, plain);
    // Another tiling than the map's, or another UV set.
    let mut apart = both.clone();
    apart["textures"]["_EmissionBlendMask"] = tex(1, 1.0);
    let mut second = both;
    second["floats"] = json!({"_EmissionMap_UVMode": 1});
    let lost = "X_toon_material: _EmissionBlendMask dropped: other texture coordinates than _EmissionMap's";
    for x in [apart, second] {
        assert_eq!(shown(x, &grey(2)), (plain.clone(), vec![lost.to_owned()]));
    }
}

/// An emission map without alpha, or that cannot be read, stays the texture it is.
#[test]
fn liltoon_emission_map_without_alpha_is_kept() {
    let slot = json!({"index": 0, "scale_offset": [1, 1, 0, 0]});
    let x = json!({"textures": {"_EmissionMap": slot, "_MainTex": slot}});
    let grey = |a| RgbaImage::from_pixel(1, 1, Rgba([128, 128, 128, a]));
    let textures = |map: &RgbaImage| liltoon(x.clone(), map, map).avatar.textures.len();
    assert_eq!((textures(&grey(255)), textures(&grey(254))), (1, 2));

    let png = "data:image/png;base64,iVBORw0KGgo=";
    let mut x = x;
    x["shader"] = json!("lilToon");
    x["floats"] = json!({"_UseEmission": 1});
    let doc = json!({"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}], "nodes": [{}],
        "extensionsUsed": ["X_toon_material"], "materials": [{"extensions": {"X_toon_material": x}}],
        "images": [{"uri": png}], "textures": [{"source": 0}]});
    let i = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), |_| None).unwrap();
    assert_eq!(i.avatar.textures.len(), 1);
    assert!(
        i.warnings.len() == 1 && i.warnings[0].contains("the alpha of _EmissionMap dropped"),
        "{:?}",
        i.warnings
    );
}

/// Without a mask the map is on the UV set of `_EmissionMap_UVMode`: the first two are the model's.
#[test]
fn liltoon_emission_map_takes_its_uv_set() {
    let one = RgbaImage::from_pixel(1, 1, Rgba([255; 4]));
    let shown = |mode: u32| {
        let x = json!({"floats": {"_EmissionMap_UVMode": mode},
            "textures": {"_EmissionMap": {"index": 0, "scale_offset": [1, 1, 0, 0]}}});
        let i = liltoon(x, &one, &one);
        let set = match &i.avatar.materials[0].model {
            MaterialModel::Toon(t) => t.emission.unwrap().tex.unwrap().uv_set,
            other => panic!("{other:?}"),
        };
        (set, i.warnings.first().cloned())
    };
    assert_eq!((shown(0), shown(1)), ((0, None), (1, None)));
    let rim = "X_toon_material: _EmissionMap_UVMode 4 has no counterpart; UV0";
    assert_eq!(shown(4), (0, Some(rim.into())));
}

/// lilToon reads the emission's mask on the first UV set while the code that scrolls it is compiled in, else over the main
/// tiling too (`LIL_FEATURE_ANIMATE_EMISSION_MASK_UV`): where the two differ, that is reported.
#[test]
fn liltoon_emission_mask_beside_a_tiled_main_texture_is_reported() {
    let grey = RgbaImage::from_pixel(1, 1, Rgba([128, 128, 128, 255]));
    let mask = json!({"index": 1, "scale_offset": [1, 1, 0, 0]});
    let reported = |main: Value, mut more: Value| {
        more["textures"] = json!({"_MainTex": {"index": 0, "scale_offset": main}, "_EmissionBlendMask": mask});
        let warnings = liltoon(more, &grey, &grey).warnings;
        assert!(warnings.iter().all(|w| w.contains("_MainTex_ST")), "{warnings:?}");
        !warnings.is_empty()
    };
    let tiled = json!([2, 1, 0, 0]);
    assert!(reported(tiled.clone(), json!({})));
    assert!(!reported(json!([1, 1, 0, 0]), json!({})));
    let scrolls = json!({"colors": {"_EmissionBlendMask_ScrollRotate": [0.1, 0, 0, 0]}});
    assert!(!reported(tiled.clone(), scrolls));
    let multi = json!({"shader": "_lil/lilToonMulti", "keywords": ["_SUNDISK_SIMPLE"]});
    assert!(!reported(tiled, multi));
}

/// The model has one emission; lilToon's second is reported where it shows.
#[test]
fn liltoon_second_emission_is_reported() {
    let one = RgbaImage::new(1, 1);
    let lost = |more: Value| liltoon(more, &one, &one).warnings;
    let on = json!({"_UseEmission2nd": 1});
    let warning = "material `material`: lilToon second emission (_UseEmission2nd) dropped";
    assert_eq!(lost(json!({"floats": on})), [warning]);
    let multi = |keywords: &[&str]| json!({"shader": "_lil/lilToonMulti", "keywords": keywords, "floats": on});
    assert_eq!(lost(multi(&["GEOM_TYPE_BRANCH"])), [warning]);
    for hidden in [
        json!({}),
        json!({"floats": {"_UseEmission2nd": 1, "_Emission2ndBlend": 0}}),
        json!({"floats": on, "colors": {"_Emission2ndColor": [0, 0, 0, 1]}}),
        json!({"floats": on, "colors": {"_Emission2ndColor": [1, 1, 1, 0]}}),
        multi(&[]),
    ] {
        assert!(lost(hidden.clone()).is_empty(), "{hidden}");
    }
}

/// lilToon Lite adds the emission's colour times its map (`lilEmission` under `LIL_LITE`): what the full shader left behind,
/// alpha included, is not read. Its own mask is reported.
#[test]
fn liltoon_lite_emission_is_its_colour_times_its_map() {
    let faded = RgbaImage::from_pixel(1, 1, Rgba([128, 128, 128, 51]));
    let slot = json!({"index": 0, "scale_offset": [1, 1, 0, 0]});
    let x = json!({"shader": "Hidden/lilToonLiteOutline",
        "floats": {"_EmissionBlend": 0.25, "_EmissionBlendMode": 3, "_EmissionMainStrength": 1, "_EmissionUseGrad": 1,
            "_UseEmission2nd": 1},
        "textures": {"_EmissionMap": slot, "_EmissionBlendMask": slot, "_EmissionGradTex": slot, "_TriMask": slot}});
    let i = liltoon(x, &faded, &faded);
    let MaterialModel::Toon(t) = &i.avatar.materials[0].model else {
        panic!("not toon")
    };
    let e = t.emission.unwrap();
    assert_eq!((e.color, e.main_strength), ([1.0; 3], 0.0));
    let kept = &i.blobs[&i.avatar.textures[e.tex.unwrap().texture as usize].blob];
    assert_eq!(image::load_from_memory(kept).unwrap().into_rgba8(), faded);
    let lost = "material `material`: lilToon Lite's mask of matcap, rim and emission (_TriMask) dropped";
    assert_eq!(i.warnings, [lost]);

    // The guid of `ltsl`; a colour curve without one of the alpha keeps its brightness.
    let x = json!({"shader": "", "shader_guid": "381af8ba8e1740a41b9768ccfb0416c2", "floats": {"_UseEmission": 1}});
    let clip = json!({"_EmissionColor.r": flat_key(1.0)});
    assert_eq!(shown(&emission_clips(&[x], &[clip]).0, 0), [1.0, 0.0, 0.0]);
}

/// lilToon's switch: the emission is there for a clip to turn on, off in the material, and its colour stays its own. Without such a
/// clip nothing is kept of it.
#[test]
fn a_clip_switches_liltoons_emission_on() {
    let off = json!({"shader": "lilToon", "floats": {"_UseEmission": 0}, "colors": {"_EmissionColor": [1, 0.5, 0, 1]}});
    let on = json!({"shader": "lilToon", "floats": {"_UseEmission": 1}, "colors": {"_EmissionColor": [0, 0, 2, 1]}});
    let strength = |m: &Material| get(m, MaterialField::EmissionStrength).map(|s| s[0]);
    let (a, lost) = emission_clips(&[off.clone(), on.clone()], &[json!({"_UseEmission": flat_key(1.0)})]);
    assert!(lost.is_empty(), "{lost:?}");
    let m = materials(&a);
    assert_eq!([strength(m[0]), strength(m[1])], [Some(0.0), Some(1.0)]);
    assert_eq!([shown(&a, 0), shown(&a, 1)], [[1.0, 0.5, 0.0], [0.0, 0.0, 2.0]]);
    let switch = a.clips[1].curves.iter().find_map(|c| match c.target {
        Target::Mesh {
            mesh: 0,
            property:
                MeshProperty::Material {
                    field: MaterialField::EmissionStrength,
                    component: 0,
                    srgb: false,
                },
        } => Some(eval(&c.keys, 0.0)),
        _ => None,
    });
    assert_eq!(switch, Some(1.0));

    let (a, _) = emission_clips(&[off, on], &[json!({"_Cutoff": flat_key(1.0)})]);
    let m = materials(&a);
    assert_eq!([strength(m[0]), strength(m[1])], [None, Some(1.0)]);
}

/// Toon Standard's strength is a factor of the stored colour, as Poiyomi's.
#[test]
fn toon_standards_emission_strength_is_animated() {
    let x = json!({"shader": "VRChat/Mobile/Toon Standard", "floats": {"_EmissionStrength": 1.7},
        "colors": {"_EmissionColor": [1, 0, 0, 1]}});
    let (a, lost) = emission_clips(&[x], &[json!({"_EmissionStrength": flat_key(0.5)})]);
    assert!(lost.is_empty(), "{lost:?}");
    assert_eq!(shown(&a, 0), [0.5, 0.0, 0.0]);
}
