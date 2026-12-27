//! What UTS2 and lilToon shade with (#315): their shade maps and colours beside the main texture's, as their shaders read them.

mod clips;

use base64::Engine;
use civbb_format::material::{MaterialModel, Toon};
use civbb_pipeline::gltf_import::{Imported, Limits, import};
use image::{Rgba, RgbaImage};
use serde_json::{Value, json};

/// A material that carries `x` as its `X_toon_material`, with `images` as its textures.
fn imported(x: &Value, images: &[RgbaImage]) -> Imported {
    let uri = |image: &RgbaImage| {
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(png.get_ref());
        json!({"uri": format!("data:image/png;base64,{data}")})
    };
    let textures: Vec<Value> = (0..images.len()).map(|i| json!({"source": i})).collect();
    let doc = json!({"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}], "nodes": [{}],
        "extensionsUsed": ["X_toon_material"], "materials": [{"name": "m", "extensions": {"X_toon_material": x}}],
        "images": images.iter().map(uri).collect::<Vec<_>>(), "textures": textures});
    import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), |_| None).unwrap()
}

fn toon(i: &Imported) -> &Toon {
    match &i.avatar.materials[0].model {
        MaterialModel::Toon(t) => t,
        other => panic!("not toon: {other:?}"),
    }
}

fn plain(texel: [u8; 4]) -> RgbaImage {
    RgbaImage::from_pixel(1, 1, Rgba(texel))
}

/// Texture `index`, untiled.
fn slot(index: u32) -> Value {
    json!({"index": index, "scale_offset": [1, 1, 0, 0]})
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
}

/// The model keeps a shade with a second band below the lit colour, which UTS2 does not: the band is there only where its step
/// (`_ShadeColor_Step`, 0 by default) lets it show.
#[test]
fn uts2_has_a_second_shade_only_above_step_0() {
    let banded = |floats: Value| {
        let x = json!({"shader": "UnityChanToonShader/Toon_DoubleShadeWithFeather", "floats": floats,
            "textures": {"_MainTex": slot(0)}});
        let i = imported(&x, &[plain([9, 9, 9, 255])]);
        assert!(i.warnings.is_empty(), "{:?}", i.warnings);
        toon(&i).shade.is_some()
    };
    assert!(!banded(json!({})));
    assert!(!banded(json!({"_ShadeColor_Step": 0, "_1st2nd_Shades_Feather": 0.5})));
    assert!(banded(
        json!({"_ShadeColor_Step": 0.1, "_Use_1stAs2nd": 1, "_Use_BaseAs1st": 1})
    ));
}

/// `lerp(tex2D(_2nd_ShadeMap, ..), _1st_ShadeMap_var, _Use_1stAs2nd)` times `_2nd_ShadeColor`, without `_BaseColor`: the model has
/// it where that is the main texture's sample, by a switch or as the same image, and is reported elsewhere.
#[test]
fn uts2_second_shade_is_the_main_textures_or_reported() {
    let images = [plain([200, 100, 50, 255]), plain([90, 90, 90, 255])];
    // 0.5 and 0.25 in linear light.
    let [half, quarter] = [0.735_357, 0.537_099];
    let shade = |more: Value, textures: Value| {
        let mut x = json!({"shader": "UnityChanToonShader/Toon_DoubleShadeWithFeather",
            "floats": {"_ShadeColor_Step": 0.3},
            "colors": {"_BaseColor": [half, half, half, 1], "_1st_ShadeColor": [half, half, half, 1],
                "_2nd_ShadeColor": [quarter, quarter, quarter, 1]},
            "textures": textures});
        for (part, more) in more.as_object().unwrap() {
            x[part]
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
        }
        let i = imported(&x, &images);
        (toon(&i).shade.unwrap().second_color, i.warnings)
    };
    let both = json!({"_Use_BaseAs1st": 1, "_Use_1stAs2nd": 1});
    let first = json!({"_Use_1stAs2nd": 1});
    let empty = json!({"index": null, "scale_offset": [1, 1, 0, 0]});
    for (floats, textures) in [
        (both.clone(), json!({"_MainTex": slot(0)})),
        (
            both.clone(),
            json!({"_MainTex": slot(0), "_1st_ShadeMap": slot(1), "_2nd_ShadeMap": slot(1)}),
        ),
        (
            first.clone(),
            json!({"_MainTex": slot(0), "_1st_ShadeMap": slot(0), "_2nd_ShadeMap": slot(1)}),
        ),
        (
            json!({}),
            json!({"_MainTex": slot(0), "_1st_ShadeMap": slot(1), "_2nd_ShadeMap": slot(0)}),
        ),
        // One colour over one colour.
        (json!({}), json!({})),
        (first.clone(), json!({"_MainTex": empty, "_1st_ShadeMap": empty})),
    ] {
        let (tint, lost) = shade(json!({"floats": floats}), textures.clone());
        assert!(close(tint, [0.5; 3]), "{floats} {textures}: {tint:?}");
        assert!(lost.is_empty(), "{floats} {textures}: {lost:?}");
    }
    let tiled = json!({"index": 0, "scale_offset": [2, 1, 0, 0]});
    for (floats, textures) in [
        (json!({}), json!({"_MainTex": slot(0)})),
        (json!({}), json!({"_MainTex": slot(0), "_2nd_ShadeMap": empty})),
        (
            json!({"_Use_BaseAs1st": 1}),
            json!({"_MainTex": slot(0), "_2nd_ShadeMap": slot(1)}),
        ),
        (
            json!({"_Use_BaseAs1st": 1}),
            json!({"_MainTex": slot(0), "_2nd_ShadeMap": tiled}),
        ),
        (first.clone(), json!({"_MainTex": slot(0), "_1st_ShadeMap": slot(1)})),
        (first, json!({"_MainTex": slot(0), "_2nd_ShadeMap": slot(0)})),
    ] {
        let (tint, lost) = shade(json!({"floats": floats}), textures.clone());
        assert!(close(tint, [0.5; 3]), "{floats} {textures}: {tint:?}");
        let own = "X_toon_material: UTS2's second shade is drawn over _MainTex, not over its own map";
        assert_eq!(lost, [own], "{floats} {textures}");
    }

    // The model holds both shades below the lit colour, black included.
    for (colour, value, want) in [
        ("_1st_ShadeColor", [1, 1, 1, 1], [0.5; 3]),
        ("_2nd_ShadeColor", [0, 1, 0, 1], [0.0, 1.0, 0.0]),
        ("_BaseColor", [0, 0, 0, 1], [1.0; 3]),
    ] {
        let (tint, lost) = shade(
            json!({"floats": both, "colors": {colour: value}}),
            json!({"_MainTex": slot(0)}),
        );
        assert!(close(tint, want), "{colour}: {tint:?}");
        assert_eq!(
            lost,
            ["X_toon_material: UTS2's two shades are drawn no brighter than the lit colour"],
            "{colour}"
        );
    }
}

/// `lerp(fd.albedo, shadowColorTex.rgb, shadowColorTex.a) * _ShadowColor.rgb`: an opaque `_ShadowColorTex` is the shadow without
/// `_Color`; without one (`"black"`, whose alpha is 0) it is the lit colour's.
#[test]
fn liltoon_shadow_texture_is_not_tinted_by_the_main_colour() {
    let images = [plain([200, 100, 50, 255]), plain([90, 80, 70, 255])];
    let empty = json!({"index": null, "scale_offset": [1, 1, 0, 0]});
    let half = 0.735_357;
    for (shader, tint) in [("lilToon", 0.5), ("Hidden/lilToonLite", 1.0)] {
        let shade = |textures: Value| {
            let x = json!({"shader": shader, "floats": {"_UseShadow": 1}, "textures": textures,
                "colors": {"_Color": [half, half, half, 1], "_ShadowColor": [half, half, half, 1]}});
            let i = imported(&x, &images);
            assert!(i.warnings.is_empty(), "{:?}", i.warnings);
            let t = toon(&i);
            (t.shade_color, t.shade_tex == t.base_color_tex, i.avatar.textures.len())
        };
        let (color, follows, textures) = shade(json!({"_MainTex": slot(0), "_ShadowColorTex": slot(1)}));
        assert!(
            close(color, [tint; 3]) && !follows && textures == 2,
            "{shader}: {color:?}"
        );
        for textures in [
            json!({"_MainTex": slot(0)}),
            json!({"_MainTex": slot(0), "_ShadowColorTex": empty}),
        ] {
            let (color, follows, _) = shade(textures);
            assert!(close(color, [tint * 0.5; 3]) && follows, "{shader}: {color:?}");
        }
    }
}

/// Where `_ShadowColorTex` is not opaque, its alpha mixes the lit colour (`_MainTex` times `_Color`) in: one texture of both, made
/// once, in the size of the larger, or of one texel where that is enough. Lite does the same.
#[test]
fn liltoon_shadow_textures_alpha_mixes_the_lit_colour_in() {
    let half = 0.735_357;
    let main = RgbaImage::from_fn(2, 2, |x, _| {
        Rgba(if x == 0 { [255, 255, 255, 255] } else { [0, 0, 0, 9] })
    });
    let shade = |shader: &str, more: Value, images: &[RgbaImage]| {
        let mut x = json!({"shader": shader, "floats": {"_UseShadow": 1},
            "textures": {"_MainTex": {"index": 0, "scale_offset": [2, 3, 0.25, 0.5]}, "_ShadowColorTex": slot(1)},
            "colors": {"_Color": [half, half, half, 1], "_ShadowColor": [1, 1, 1, 1]}});
        for (part, more) in more.as_object().unwrap() {
            x[part]
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
        }
        let i = imported(&x, images);
        let t = toon(&i);
        let blob = |s: civbb_format::material::TextureSlot| &i.blobs[&i.avatar.textures[s.texture as usize].blob];
        let texels = image::load_from_memory(blob(t.shade_tex.unwrap()))
            .unwrap()
            .into_rgba8();
        assert_eq!(t.shade_tex.unwrap().scale_offset, [2.0, 3.0, 0.25, -2.5]);
        (texels, t.shade_color, i.avatar.textures.len(), i.warnings.clone())
    };
    // A fifth of black over a half and over black: 0.4 is 170.
    let veil = |w: u32| RgbaImage::from_pixel(w, w, Rgba([0, 0, 0, 51]));
    let want = |w: u32| {
        RgbaImage::from_fn(w, w, |x, _| {
            Rgba(if x < w / 2 {
                [170, 170, 170, 255]
            } else {
                [0, 0, 0, 255]
            })
        })
    };
    for shader in ["lilToon", "Hidden/lilToonLite"] {
        for w in [1, 2] {
            let got = shade(shader, json!({}), &[main.clone(), veil(w)]);
            assert_eq!(got, (want(2), [1.0; 3], 2, vec![]), "{shader} {w}");
        }
        // A larger one gives its size.
        let (got, ..) = shade(shader, json!({}), &[main.clone(), veil(4)]);
        assert_eq!(got.dimensions(), (4, 4));
        assert_eq!(
            [got.get_pixel(0, 0), got.get_pixel(3, 3)],
            [want(4).get_pixel(0, 0), want(4).get_pixel(3, 3)]
        );
        // Transparent everywhere, it is as if not there; opaque, it is the whole shadow.
        let clear = RgbaImage::from_pixel(2, 2, Rgba([255, 0, 0, 0]));
        let (got, color, textures, lost) = shade(shader, json!({}), &[main.clone(), clear]);
        assert!(
            got == main && close(color, [0.5; 3]) && textures == 1 && lost.is_empty(),
            "{shader}: {color:?}"
        );
        let solid = RgbaImage::from_pixel(2, 2, Rgba([9, 8, 7, 255]));
        assert_eq!(
            shade(shader, json!({}), &[main.clone(), solid.clone()]),
            (solid, [1.0; 3], 2, vec![])
        );
    }
    // One colour over one colour is one texel, however large its images.
    let white = RgbaImage::from_pixel(8, 8, Rgba([255; 4]));
    let (got, ..) = shade("lilToon", json!({}), &[white, veil(8)]);
    assert_eq!(got, plain([170, 170, 170, 255]));
    let none = json!({"textures": {"_MainTex": {"index": null, "scale_offset": [2, 3, 0.25, 0.5]}}});
    let (got, ..) = shade("lilToon", none, &[main.clone(), veil(8)]);
    assert_eq!(got, plain([170, 170, 170, 255]));
    // The full shader's tone correction is not in the mixture.
    let toned = json!({"colors": {"_MainTexHSVG": [0.5, 1, 1, 1]}});
    let (.., lost) = shade("lilToon", toned, &[main, veil(1)]);
    assert!(lost.len() == 1 && lost[0].contains("_MainTexHSVG"), "{lost:?}");
}

/// What the full shader's shadow has beyond one texture and two colours is reported where it shows; a lookup table
/// (`_ShadowColorType` 1) is not drawn as if it were on the surface.
#[test]
fn liltoon_shadows_without_a_place_are_reported() {
    let images = [plain([200, 100, 50, 255]), plain([90, 80, 70, 255])];
    let lost = |shader: &str, floats: Value, textures: Value, colors: Value| {
        let mut x = json!({"shader": shader, "floats": floats, "textures": textures, "colors": colors});
        x["textures"]["_MainTex"] = slot(0);
        let i = imported(&x, &images);
        let follows = toon(&i).shade_tex == toon(&i).base_color_tex;
        let what = |w: &String| {
            let w = w
                .strip_prefix("material `m`: lilToon ")
                .and_then(|w| w.strip_suffix(" dropped"));
            w.unwrap().to_owned()
        };
        (i.warnings.iter().map(what).collect::<Vec<_>>(), follows)
    };
    let on = json!({"_UseShadow": 1});
    let table = json!({"_UseShadow": 1, "_ShadowColorType": 1});
    let (first, second) = (
        json!({"_ShadowColorTex": slot(1)}),
        json!({"_Shadow2ndColorTex": slot(1)}),
    );
    let (none, unseen) = (
        json!({}),
        json!({"_Shadow2ndColor": [1, 1, 1, 0], "_Shadow3rdColor": [1, 1, 1, 0]}),
    );
    let by_table = "shadow colours by a lookup table (_ShadowColorType)";
    for (floats, textures, colors, want, follows) in [
        (
            &on,
            &second,
            &none,
            vec!["second shadow's texture (_Shadow2ndColorTex)"],
            true,
        ),
        (&on, &second, &unseen, vec![], true),
        (
            &on,
            &none,
            &json!({"_Shadow3rdColor": [0, 0, 0, 0.5]}),
            vec!["third shadow (_Shadow3rdColor)"],
            true,
        ),
        (&table, &first, &none, vec![by_table], true),
        (&table, &second, &none, vec![by_table], true),
        (&table, &none, &none, vec![], true),
        (&on, &first, &none, vec![], false),
        (
            &json!({"_UseShadow": 0, "_ShadowColorType": 1}),
            &first,
            &none,
            vec![],
            true,
        ),
    ] {
        let got = lost("lilToon", floats.clone(), textures.clone(), colors.clone());
        assert_eq!(
            got,
            (want.iter().map(|w| w.to_string()).collect(), follows),
            "{floats} {textures} {colors}"
        );
    }
    // Lite has neither a table nor a third shadow, whatever the full shader left behind.
    let left = json!({"_Shadow3rdColor": [0, 0, 0, 1]});
    assert_eq!(lost("Hidden/lilToonLite", table, first, left), (vec![], false));
}
