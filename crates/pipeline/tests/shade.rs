//! What UTS2 and lilToon shade with (#315): their shade maps and colours beside the main texture's, as their shaders read them.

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
