//! Emission as Unity shows it under clips (#281, recorded by `tools/unity-truth/Assets/Editor/Emission.cs`): a colour of which
//! clips animate only some components, and the Standard shader with and without its `_EMISSION` keyword.

use civbb_anim::curve::eval;
use civbb_anim::material::{get, to_linear};
use civbb_format::Document;
use civbb_format::animator::{MeshProperty, Target};
use civbb_format::material::{Material, MaterialField, MaterialModel};
use civbb_format::math::Vec3;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::unity_dialect::{emission_clips, flat_key};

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
