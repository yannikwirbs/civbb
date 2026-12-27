//! The shade under clips on `_Color` and `_ShadowColor` (#321): the imported curves and stored values, read as the runtime does.

use super::*;
use crate::unity_dialect::{emission_file, flat_key};
use civbb_anim::curve::eval;
use civbb_anim::material::{get, to_linear};
use civbb_format::animator::{Curve, MeshProperty, Target};
use civbb_format::material::MaterialField::{self, BaseColor, ShadeColor};

/// sRGB 0.5 in linear light.
const HALF: f32 = 0.214_041;

fn no_files(_: &str) -> Option<Vec<u8>> {
    None
}

/// Imports `file` without the curves of the fixture's own clip, which animates `_Color.r`.
fn load(file: &Value) -> Imported {
    let mut file = file.clone();
    file["extensions"]["X_animator"]["clips"][0]["curves"] = json!([]);
    import(&serde_json::to_vec(&file).unwrap(), &Limits::default(), no_files).unwrap()
}

fn lil(shadows: u8, color: [f32; 3], shadow: f32) -> Value {
    let [r, g, b] = color;
    json!({"shader": "lilToon", "floats": {"_UseShadow": shadows},
        "colors": {"_Color": [r, g, b, 1], "_ShadowColor": [shadow, shadow, shadow, 1]}})
}

/// A lilToon material whose shadow is a texture of its own.
fn textured() -> Value {
    let mut x = lil(1, [0.5; 3], 0.5);
    x["textures"] = json!({"_MainTex": slot(0), "_ShadowColorTex": slot(0)});
    x
}

/// A curve from `from` to `to` in a second, at an even speed.
fn ramp(from: f32, to: f32) -> Value {
    let key = |time: f32, value: f32| json!({"time": time, "value": value, "in_tangent": to - from, "out_tangent": to - from});
    json!([key(0.0, from), key(1.0, to)])
}

/// `_Color` or another colour going from `from` to `to` in a second.
fn moving(name: &str, from: [f32; 3], to: [f32; 3]) -> serde_json::Map<String, Value> {
    let curve = |(i, c): (usize, &str)| (format!("{name}.{c}"), ramp(from[i], to[i]));
    ["r", "g", "b"].into_iter().enumerate().map(curve).collect()
}

/// The value the ramp from `from` to `to` has at `t`, linear.
fn at(from: [f32; 3], to: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|c| to_linear(from[c] + (to[c] - from[c]) * t))
}

fn times(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|c| a[c] * b[c])
}

fn curve(i: &Imported, clip: usize, field: MaterialField, component: usize) -> Option<&Curve> {
    let is = |x: &&Curve| {
        matches!(x.target, Target::Mesh { mesh: 0, property: MeshProperty::Material { field: f, component: c, .. } }
            if f == field && usize::from(c) == component)
    };
    i.avatar.clips[1 + clip].curves.iter().find(is)
}

/// `field` of `Body`'s first material `t` seconds into the clip after the fixture's own, linear, as the runtime shows it.
fn shown(i: &Imported, clip: usize, field: MaterialField, t: f32) -> [f32; 3] {
    let material = i.avatar.meshes[0].submeshes[0].material as usize;
    let stored = get(&i.avatar.materials[material], field).unwrap();
    std::array::from_fn(|c| match curve(i, clip, field, c) {
        Some(x) => {
            let v = eval(&x.keys, t);
            let srgb = matches!(
                x.target,
                Target::Mesh {
                    property: MeshProperty::Material { srgb: true, .. },
                    ..
                }
            );
            if srgb { to_linear(v) } else { v }
        }
        None => stored[c],
    })
}

/// Exact at the keys, close between them.
fn follows(i: &Imported, clip: usize, field: MaterialField, want: impl Fn(f32) -> [f32; 3]) {
    for step in 0..=100u8 {
        let t = f32::from(step) / 100.0;
        let (got, want) = (shown(i, clip, field, t), want(t));
        let within = if step == 0 || step == 100 { 1e-5 } else { 0.01 };
        assert!(
            (0..3).all(|c| (got[c] - want[c]).abs() < within),
            "clip {clip} at {t}: {field:?} is {got:?}, not {want:?}"
        );
    }
}

fn warned(i: &Imported) -> Vec<&str> {
    let about = |w: &&String| w.contains("animated _Color") || w.contains("is animated");
    i.warnings.iter().filter(about).map(String::as_str).collect()
}

fn shade_curves(i: &Imported) -> usize {
    (0..3).filter(|&c| curve(i, 0, ShadeColor, c).is_some()).count()
}

#[test]
fn an_animated_colour_takes_the_shade_along() {
    let (from, to) = ([0.1, 0.8, 0.5], [0.9, 0.2, 1.0]);
    let mut clip = moving("_Color", from, to);
    clip.insert("_Color.a".into(), ramp(1.0, 0.5));
    let poiyomi = |ramp: u8| {
        json!({"shader": "Hidden/.poiyomi/Poiyomi Toon/Body", "floats": {"_LightingRampType": ramp},
            "colors": {"_Color": [0.5, 0.5, 0.5, 1]}})
    };
    let standard = json!({"shader": "VRChat/Mobile/Toon Standard", "floats": {"_ShadowAlbedo": 0.4},
        "colors": {"_Color": [0.5, 0.5, 0.5, 1]}});
    for (material, factor) in [
        (lil(0, [0.5; 3], 0.5), 1.0),
        (lil(1, [0.5; 3], 0.5), HALF),
        (poiyomi(0), 1.0),
        (poiyomi(1), 0.75),
        (standard, 0.4),
        // Saved black: the factor cannot be had from the stored colours.
        (lil(1, [0.0; 3], 0.5), HALF),
    ] {
        let i = load(&emission_file(
            std::slice::from_ref(&material),
            &[Value::Object(clip.clone())],
        ));
        assert!(warned(&i).is_empty(), "{:?}", i.warnings);
        follows(&i, 0, BaseColor, |t| at(from, to, t));
        follows(&i, 0, ShadeColor, |t| times(at(from, to, t), [factor; 3]));
    }
}

#[test]
fn an_animated_shadow_colour_keeps_the_main_colour() {
    let (from, to) = ([0.1, 0.8, 0.5], [0.9, 0.2, 1.0]);
    let (low, high) = ([1.0, 0.3, 0.6], [0.4, 0.9, 0.0]);
    let material = lil(1, [0.5; 3], 0.5);
    let shadow = Value::Object(moving("_ShadowColor", low, high));
    let color = Value::Object(moving("_Color", from, to));
    let mut both = moving("_ShadowColor", low, high);
    both.extend(moving("_Color", from, to));

    let i = load(&emission_file(
        std::slice::from_ref(&material),
        std::slice::from_ref(&shadow),
    ));
    follows(&i, 0, ShadeColor, |t| times(at(low, high, t), [HALF; 3]));
    let i = load(&emission_file(std::slice::from_ref(&material), &[Value::Object(both)]));
    follows(&i, 0, ShadeColor, |t| times(at(from, to, t), at(low, high, t)));
    let i = load(&emission_file(&[material], &[color, shadow]));
    follows(&i, 0, ShadeColor, |t| times(at(from, to, t), [HALF; 3]));
    follows(&i, 1, ShadeColor, |t| times([HALF; 3], at(low, high, t)));
    assert!(warned(&i).is_empty(), "{:?}", i.warnings);

    // A step (tangents beyond f32 are infinite) stays one.
    let step = |time: f32, value: f32| json!({"time": time, "value": value, "in_tangent": 1e39, "out_tangent": 1e39});
    let stepped = json!({"_Color.r": ramp(0.5, 0.5), "_ShadowColor.r": [step(0.0, 0.5), step(1.0, 1.0)]});
    let i = load(&emission_file(&[lil(1, [0.5; 3], 0.5)], &[stepped]));
    assert!((shown(&i, 0, ShadeColor, 0.99)[0] - HALF * HALF).abs() < 1e-5);
    assert!((shown(&i, 0, ShadeColor, 1.0)[0] - HALF).abs() < 1e-5);
}

#[test]
fn components_that_no_clip_animates_are_0_in_the_shade_too() {
    let red = load(&emission_file(
        &[lil(1, [0.5; 3], 0.5)],
        &[json!({"_Color.r": ramp(0.5, 1.0)})],
    ));
    follows(&red, 0, BaseColor, |t| [to_linear(0.5 + 0.5 * t), 0.0, 0.0]);
    follows(&red, 0, ShadeColor, |t| [to_linear(0.5 + 0.5 * t) * HALF, 0.0, 0.0]);
    let alpha = load(&emission_file(
        &[lil(1, [0.5; 3], 0.5)],
        &[json!({"_Color.a": ramp(0.5, 1.0)})],
    ));
    follows(&alpha, 0, BaseColor, |_| [0.0; 3]);
    follows(&alpha, 0, ShadeColor, |_| [0.0; 3]);
}

#[test]
fn shades_of_their_own_stay() {
    let color = Value::Object(moving("_Color", [0.1; 3], [0.9; 3]));
    let uts2 = json!({"shader": "UnityChanToonShader/Toon_DoubleShadeWithFeather",
        "colors": {"_BaseColor": [0.5, 0.5, 0.5, 1]}});
    for (material, curves) in [
        (json!({"shader": "VRM/MToon"}), color.clone()),
        (uts2, Value::Object(moving("_BaseColor", [0.1; 3], [0.9; 3]))),
        (textured(), color.clone()),
    ] {
        let i = load(&emission_file(&[material], &[curves]));
        assert_eq!(shade_curves(&i), 0);
        assert!(warned(&i).is_empty(), "{:?}", i.warnings);
    }
    // The shadow colour of a shadow texture is all of the shade, as before.
    let shadow = Value::Object(moving("_ShadowColor", [0.1; 3], [0.9; 3]));
    let i = load(&emission_file(&[textured()], &[shadow]));
    follows(&i, 0, ShadeColor, |t| at([0.1; 3], [0.9; 3], t));

    let behind = ["material `M0`: the animated _Color colours the lit side, not the shadow"];
    let pair = emission_file(&[lil(1, [0.5; 3], 0.5), textured()], std::slice::from_ref(&color));
    let i = load(&pair);
    assert_eq!((shade_curves(&i), warned(&i)), (0, behind.to_vec()));
    // The same when the second is only swapped in.
    let mut swapped = pair;
    let primitives = swapped["meshes"][0]["primitives"].as_array_mut().unwrap();
    let other = primitives.pop().unwrap()["material"].as_f64().unwrap() as f32;
    let clip = swapped["extensions"]["X_animator"]["clips"][1]["curves"]
        .as_array_mut()
        .unwrap();
    clip.push(json!({"binding": {"path": "Body", "property": {"MaterialSlot": 0}}, "keys": flat_key(other)}));
    let i = load(&swapped);
    assert_eq!((shade_curves(&i), warned(&i)), (0, behind.to_vec()));

    // A shadow texture whose alpha lets the lit colour through here and not there is made of both.
    let mut mixed = emission_file(&[textured()], std::slice::from_ref(&color));
    let image = RgbaImage::from_fn(2, 1, |x, _| Rgba([200, 100, 50, if x == 0 { 0 } else { 255 }]));
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = base64::engine::general_purpose::STANDARD.encode(png.get_ref());
    mixed["images"] = json!([{"uri": format!("data:image/png;base64,{png}")}]);
    let i = load(&mixed);
    assert_eq!((shade_curves(&i), warned(&i)), (0, behind.to_vec()));

    let i = load(&emission_file(
        &[lil(1, [0.5; 3], 0.5), lil(1, [0.5; 3], 1.0)],
        &[color],
    ));
    follows(&i, 0, ShadeColor, |t| times(at([0.1; 3], [0.9; 3], t), [HALF; 3]));
    let differ =
        ["renderer `Body`: its materials' shadow colours differ; while _Color is animated, all have the first one's"];
    assert_eq!(warned(&i), differ);
}

/// With shadows off lilToon reads no `_ShadowColor`: the shade stays the lit colour.
#[test]
fn a_shadow_colour_without_shadows_does_nothing() {
    let shadow = Value::Object(moving("_ShadowColor", [0.1; 3], [0.9; 3]));
    let i = load(&emission_file(&[lil(0, [0.5; 3], 0.5)], std::slice::from_ref(&shadow)));
    follows(&i, 0, ShadeColor, |_| [HALF; 3]);
    let mut both = moving("_Color", [0.1; 3], [0.9; 3]);
    both.extend(moving("_ShadowColor", [0.2; 3], [0.4; 3]));
    let i = load(&emission_file(&[lil(0, [0.5; 3], 0.5)], &[Value::Object(both)]));
    follows(&i, 0, ShadeColor, |t| at([0.1; 3], [0.9; 3], t));
}
