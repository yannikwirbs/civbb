//! Materials that move (ADR 0260): scroll, emission gradient and blink from lilToon's and Poiyomi's saved properties.

use civbb_format::material::{Blink, Toon};
use civbb_pipeline::gltf_import::{Imported, Limits, import};
use image::{Rgba, RgbaImage};
use serde_json::{Value, json};

use crate::unity_material::{gltf_png, tex, toon};

/// `x` imported with a texture of two clearly different texels.
fn imported(x: Value) -> Imported {
    let mut png = Vec::new();
    let img = RgbaImage::from_fn(2, 1, |i, _| Rgba([if i == 0 { 200 } else { 40 }; 4]));
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    import(&gltf_png(x, &png), &Limits::default(), |_| None).unwrap()
}

fn shown(i: &Imported) -> &Toon {
    toon(&i.avatar.materials[0])
}

fn warns(i: &Imported, what: &str) -> bool {
    i.warnings.iter().any(|w| w.contains(what))
}

#[test]
fn liltoon_maps_scroll_blink_and_gradient() {
    let st = [2.0, 3.0, 0.0, 0.0];
    let one = [1.0, 1.0, 0.0, 0.0];
    let i = imported(json!({
        "shader": "Hidden/lilToonOutline",
        "floats": {"_UseShadow": 1, "_UseBumpMap": 1, "_UseEmission": 1, "_EmissionUseGrad": 1, "_EmissionGradSpeed": 0.5},
        "colors": {"_MainTex_ScrollRotate": [0.1, 0.2, 0, 0], "_EmissionMap_ScrollRotate": [0.3, 0.4, 0, 0],
            "_OutlineTex_ScrollRotate": [0.5, 0, 0, 0], "_EmissionBlink": [1, 1, 2, 3], "_EmissionColor": [1, 1, 1, 1]},
        "textures": {"_MainTex": tex(st), "_BumpMap": tex(one), "_EmissionMap": tex(one), "_OutlineTex": tex(one),
            "_EmissionGradTex": tex(one)},
    }));
    let t = shown(&i);
    // V points down here; a slot over the main texture's coordinates moves with its tiling.
    assert_eq!(t.base_color_tex.unwrap().scroll, [0.1, -0.2]);
    assert_eq!(t.shade_tex.unwrap().scroll, [0.1, -0.2]);
    assert_eq!(t.normal.unwrap().tex.scroll, [0.1, -0.2]);
    assert_eq!(t.outline.unwrap().tex.unwrap().scroll, [0.5, 0.0]);
    let e = t.emission.unwrap();
    assert_eq!(e.tex.unwrap().scroll, [0.3, -0.4]);
    assert_eq!(e.gradient.unwrap().scroll, [0.5, 0.0]);
    let blink = Blink {
        strength: 1.0,
        hard: true,
        speed: 2.0,
        phase: 3.0,
    };
    assert_eq!(e.blink, Some(blink));
    assert!(!warns(&i, "turning"), "{:?}", i.warnings);
}

#[test]
fn liltoon_mask_that_scrolls_apart_stays_still_and_turning_is_dropped() {
    let one = [1.0, 1.0, 0.0, 0.0];
    let with = |mask: [f32; 4]| {
        imported(json!({
            "shader": "lilToon", "floats": {"_UseEmission": 1},
            "colors": {"_EmissionMap_ScrollRotate": [0.5, 0, 0, 0], "_EmissionBlendMask_ScrollRotate": mask},
            "textures": {"_EmissionMap": tex(one), "_EmissionBlendMask": tex(one)},
        }))
    };
    let scroll = |i: &Imported| shown(i).emission.unwrap().tex.unwrap().scroll;
    let same = with([0.5, 0.0, 0.0, 0.0]);
    assert_eq!(scroll(&same), [0.5, 0.0]);
    assert!(!warns(&same, "scroll apart"), "{:?}", same.warnings);
    let apart = with([0.0, 0.0, 0.0, 1.0]);
    assert_eq!(scroll(&apart), [0.0; 2]);
    assert!(
        warns(&apart, "scroll apart") && warns(&apart, "turning"),
        "{:?}",
        apart.warnings
    );
}

#[test]
fn liltoon_lite_scrolls_and_blinks_without_a_gradient() {
    let i = imported(json!({
        "shader": "_lil/lilToonLite", "floats": {"_UseEmission": 1, "_EmissionUseGrad": 1},
        "colors": {"_EmissionMap_ScrollRotate": [0.5, 0, 0, 0], "_EmissionBlink": [0.5, 0, 4, 0]},
        "textures": {"_EmissionMap": tex([1.0, 1.0, 0.0, 0.0]), "_EmissionGradTex": tex([1.0, 1.0, 0.0, 0.0])},
    }));
    let e = shown(&i).emission.unwrap();
    assert_eq!(e.tex.unwrap().scroll, [0.5, 0.0]);
    assert_eq!(e.blink.map(|b| (b.strength, b.hard, b.speed)), Some((0.5, false, 4.0)));
    assert_eq!(e.gradient, None);
}

#[test]
fn poiyomi_pans_in_units_per_twenty_seconds() {
    let i = imported(json!({
        "shader": "Hidden/.poiyomi/• Poiyomi Toon •/Body", "floats": {"_EnableEmission": 1},
        "colors": {"_MainTexPan": [2, 4, 0, 0], "_EmissionMapPan": [10, 0, 0, 0]},
        "textures": {"_MainTex": tex([1.0, 1.0, 0.0, 0.0]), "_EmissionMap": tex([1.0, 1.0, 0.0, 0.0])},
    }));
    let t = shown(&i);
    assert_eq!(t.base_color_tex.unwrap().scroll, [0.1, -0.2]);
    assert_eq!(t.emission.unwrap().tex.unwrap().scroll, [0.5, 0.0]);
}
