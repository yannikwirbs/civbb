//! Material curves (ADRs 0025, 0099): native fields read and written as stored, the sRGB transfer, per-renderer slots
//! defaulting from the renderer's first material, unbound reports.

use civbb_anim::material::{self, Given, give, to_linear, to_srgb};
use civbb_anim::{Target, bind};
use civbb_format::Document;
use civbb_format::animator::{Clip, Curve, Key, MeshProperty, Target as CurveTarget};
use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::material::{
    AlphaMode, Emission, Material, MaterialField as F, MaterialModel, Pbr, TextureSlot, Toon, Unlit,
};
use civbb_format::math::Transform;
use civbb_format::mesh::{Mesh, Submesh};
use civbb_format::world::Meaning;

fn unlit() -> Material {
    Material {
        name: "Unlit".into(),
        model: MaterialModel::Unlit(Unlit {
            color: [0.25, 0.5, 1.0, 0.8],
            color_tex: None,
        }),
        alpha: AlphaMode::Opaque,
        double_sided: false,
        order: 0,
    }
}

fn pbr() -> Material {
    Material {
        name: "Pbr".into(),
        model: MaterialModel::Pbr(Pbr {
            base_color: [1.0, 0.0, 0.0, 1.0],
            base_color_tex: Some(TextureSlot {
                texture: 0,
                uv_set: 0,
                scale_offset: [2.0, 0.5, 0.25, 0.125],
                scroll: [0.0; 2],
            }),
            metallic: 0.75,
            roughness: 0.25,
            metallic_roughness_tex: None,
            normal_tex: None,
            normal_scale: 1.0,
            occlusion_tex: None,
            emissive: [0.0; 3],
            emissive_tex: None,
        }),
        alpha: AlphaMode::Mask { cutoff: 0.5 },
        double_sided: false,
        order: 0,
    }
}

/// A material curve on the `Body` renderer (mesh 0).
fn curve(field: F, component: u8, srgb: bool, value: f32) -> Curve {
    Curve {
        target: CurveTarget::Mesh {
            mesh: 0,
            property: MeshProperty::Material { field, component, srgb },
        },
        keys: vec![Key {
            time: 0.0,
            value,
            in_tangent: 0.0,
            out_tangent: 0.0,
        }],
    }
}

/// Root, `Body` (a renderer with an Unlit then a PBR submesh), `Hat` (no renderer).
fn avatar(curves: Vec<Curve>) -> Document {
    let node = |name: &str, parent| Node {
        name: String::from(name),
        parent,
        rest: Transform::IDENTITY,
        active: true,
    };
    let sub = |material| Submesh {
        first_index: 0,
        index_count: 0,
        material,
    };
    Document {
        hierarchy: Hierarchy {
            nodes: vec![node("Root", None), node("Body", Some(0)), node("Hat", Some(0))],
        },
        meshes: vec![Mesh {
            name: "Body".into(),
            node: 1,
            submeshes: vec![sub(0), sub(1)],
            ..Mesh::default()
        }],
        materials: vec![unlit(), pbr()],
        clips: vec![Clip {
            name: "c".into(),
            length: 1.0,
            looping: false,
            root: None,
            reference_time: 0.0,
            curves,
        }],
        ..Document::default()
    }
}

fn close(a: &[f32], b: &[f32]) {
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5), "{a:?} != {b:?}");
}

#[test]
fn fields_read_and_write_as_stored() {
    let mut m = pbr();
    close(&material::get(&m, F::BaseColor).unwrap(), &[1.0, 0.0, 0.0, 1.0]);
    assert!(material::set(&mut m, F::BaseColor, 1, 0.5));
    close(&material::get(&m, F::BaseColor).unwrap(), &[1.0, 0.5, 0.0, 1.0]);
    close(&material::get(&m, F::Roughness).unwrap()[..1], &[0.25]);
    close(
        &material::get(&m, F::BaseColorTransform).unwrap(),
        &[2.0, 0.5, 0.25, 0.125],
    );
    material::set(&mut m, F::BaseColorTransform, 3, 0.5);
    let MaterialModel::Pbr(p) = &m.model else {
        unreachable!()
    };
    close(&p.base_color_tex.unwrap().scale_offset, &[2.0, 0.5, 0.25, 0.5]);
    // Cutoff lives on masked materials only; fields a model lacks are absent.
    close(&material::get(&m, F::Cutoff).unwrap()[..1], &[0.5]);
    assert_eq!(material::get(&unlit(), F::Cutoff), None);
    assert_eq!(material::get(&unlit(), F::BaseColorTransform), None, "no texture");
    assert!(!material::set(&mut unlit(), F::ShadeColor, 0, 1.0));
    // A component past an RGB colour's three is accepted and ignored.
    let before = m.clone();
    assert!(material::set(&mut m, F::Emission, 3, 0.5));
    assert_eq!(m, before);
}

#[test]
fn srgb_curves_decode_as_unity_does() {
    close(&[to_linear(0.5)], &[0.214_041_14]);
    close(&[to_srgb(to_linear(0.7))], &[0.7]);
    // HDR: Unity's `Mathf.GammaToLinearSpace` raises values above 1 to 2.2 (measured: 32 gives 2048).
    close(&[to_linear(32.0) / 2048.0, to_srgb(to_linear(5.0))], &[1.0, 5.0]);
    // An animated colour reaches the shader converted so, `[HDR]` or not; alpha unconverted (rendered in Unity
    // 2022.3, linear project, #54: 0.2 gave 0.033105, an `[HDR]` 5 gave 34.493, alpha 0.5 stayed 0.5).
    assert!((to_linear(0.2) - 0.033_105).abs() < 1e-6 && (to_linear(5.0) - 34.493).abs() < 1e-3);
}

#[test]
fn curves_bind_per_renderer_with_the_first_materials_default() {
    let b = bind(&avatar(vec![
        curve(F::BaseColor, 1, true, 1.0),
        curve(F::BaseColor, 3, true, 1.0),
        curve(F::Metallic, 0, false, 0.0),
        curve(F::BaseColorTransform, 3, false, 0.0),
    ]));
    assert!(b.unbound.is_empty(), "{:?}", b.unbound);
    assert_eq!(
        b.bindings.targets,
        [
            Target::Material(0, F::BaseColor, 1, true),
            Target::Material(0, F::BaseColor, 3, true),
            Target::Material(0, F::Metallic, 0, false),
            Target::Material(0, F::BaseColorTransform, 3, false),
        ]
    );
    // Defaults come from the renderer's first material (the Unlit one), sRGB-encoded where the curve is, alpha
    // linear; the PBR-only fields default to 0 because that material lacks them, as Unity reads material 0 (ADR 0067).
    close(&b.bindings.defaults, &[to_srgb(0.5), 0.8, 0.0, 0.0]);
}

#[test]
fn curves_without_a_target_are_reported() {
    let b = bind(&avatar(vec![curve(F::ShadeColor, 0, true, 1.0)]));
    let reasons: Vec<_> = b.unbound.iter().map(|u| u.reason).collect();
    assert_eq!(reasons, ["no material on the renderer has the field"]);
    assert!(b.bindings.is_empty());
}

/// The shaded side follows the base texture's tiling by the texture and UV set, not by the tiling it happens to have.
#[test]
fn a_shaded_side_on_the_base_texture_is_tiled_with_it() {
    let slot = |texture, uv_set, scale_offset| {
        Some(TextureSlot {
            texture,
            uv_set,
            scale_offset,
            scroll: [0.0; 2],
        })
    };
    let st = [2.0, 0.5, 0.25, 0.125];
    let mut m = civbb_corpus::generate(&civbb_corpus::lean()).materials.swap_remove(0);
    let sides = |m: &mut Material, shade| {
        let MaterialModel::Toon(t) = &mut m.model else {
            unreachable!()
        };
        (t.base_color_tex, t.shade_tex) = (slot(0, 0, st), shade);
        for c in 0..4 {
            assert!(material::set(m, F::BaseColorTransform, c, f32::from(c)));
        }
        let MaterialModel::Toon(t) = &m.model else {
            unreachable!()
        };
        assert_eq!(t.base_color_tex, slot(0, 0, [0.0, 1.0, 2.0, 3.0]));
        t.shade_tex
    };
    assert_eq!(sides(&mut m, slot(0, 0, st)), slot(0, 0, [0.0, 1.0, 2.0, 3.0]));
    for other in [slot(1, 0, st), slot(0, 1, st), None] {
        assert_eq!(sides(&mut m, other), other);
    }
}

#[test]
fn a_named_value_changes_the_material() {
    let base = |srgb, tint, by_alpha| Meaning::Color {
        field: F::BaseColor,
        srgb,
        tint,
        by_alpha,
        shade: Some([0.5, 0.25, 1.0]),
    };
    let color = Given::Color([0.5, 0.25, 2.0, 0.5]);
    let rgb = [to_linear(0.5), to_linear(0.25), to_linear(2.0)];

    let mut m = toon();
    assert!(give(&mut m, &base(true, [1.0; 3], false), color));
    let t = toon_of(&m);
    assert_eq!(
        t.base_color,
        [rgb[0], rgb[1], rgb[2], 0.5],
        "decoded, the alpha as given"
    );
    assert_eq!(t.shade_color, [0.5 * rgb[0], 0.25 * rgb[1], rgb[2]]);

    let emission = |srgb, by_alpha| Meaning::Color {
        field: F::Emission,
        srgb,
        tint: [2.0, 1.0, 4.0],
        by_alpha,
        shade: None,
    };
    assert!(give(&mut m, &emission(false, true), color));
    assert_eq!(
        toon_of(&m).emission.unwrap().color,
        [0.5, 0.125, 4.0],
        "tint and alpha, not decoded"
    );
    assert!(give(&mut m, &emission(false, false), color));
    assert_eq!(toon_of(&m).emission.unwrap().color, [1.0, 0.25, 8.0]);
    // A script's numbers are untrusted: what is stored is finite.
    let hostile = Given::Color([f32::INFINITY, f32::NAN, 1e30, f32::NAN]);
    assert!(give(&mut m, &base(true, [1.0; 3], false), hostile));
    assert_eq!(toon_of(&m).base_color, [65_504.0, 0.0, 65_504.0, 0.0]);

    let mut p = pbr();
    let number = |field, n, m: &mut Material| give(m, &Meaning::Number(field), Given::Number(n));
    assert!(number(F::Roughness, 0.75, &mut p) && number(F::Metallic, 3.0, &mut p) && number(F::Cutoff, -1.0, &mut p));
    assert_eq!(material::get(&p, F::Roughness).unwrap()[0], 0.25);
    assert_eq!(material::get(&p, F::Metallic).unwrap()[0], 1.0);
    assert_eq!(p.alpha, AlphaMode::Mask { cutoff: 0.0 });
    let mut opaque = unlit();
    assert!(!number(F::Cutoff, 0.25, &mut opaque));
    assert!(!number(F::Metallic, 0.25, &mut opaque));
    assert!(!give(&mut opaque, &Meaning::EmissionTexture, Given::Texture(Some(1))));
    assert!(
        !give(&mut opaque, &Meaning::Number(F::Cutoff), color),
        "a type that does not fit"
    );
    assert_eq!(opaque, unlit());

    // The slot the material has keeps its tiling; one set after none is untiled.
    let texture = Meaning::BaseTexture { shade: false };
    assert!(give(&mut p, &texture, Given::Texture(Some(3))));
    let slot = |m: &Material| match &m.model {
        MaterialModel::Pbr(p) => p.base_color_tex,
        MaterialModel::Toon(t) => t.base_color_tex,
        MaterialModel::Unlit(u) => u.color_tex,
    };
    let tiled = slot(&p).unwrap();
    assert_eq!((tiled.texture, tiled.scale_offset), (3, [2.0, 0.5, 0.25, 0.125]));
    assert!(give(&mut p, &texture, Given::Texture(None)) && slot(&p).is_none());
    assert!(give(&mut p, &texture, Given::Texture(Some(4))));
    let new = slot(&p).unwrap();
    assert_eq!(
        (new.texture, new.uv_set, new.scale_offset),
        (4, 0, [1.0, 1.0, 0.0, 0.0])
    );

    let mut t = toon();
    assert!(give(&mut t, &texture, Given::Texture(Some(2))));
    assert!(toon_of(&t).shade_tex.is_none(), "the shade follows only if told to");
    let both = Meaning::BaseTexture { shade: true };
    assert!(give(&mut t, &both, Given::Texture(Some(5))));
    assert_eq!(toon_of(&t).shade_tex, slot(&t));
    assert_eq!(toon_of(&t).shade_tex.unwrap().texture, 5);
    assert!(give(&mut t, &Meaning::EmissionTexture, Given::Texture(Some(6))));
    assert_eq!(toon_of(&t).emission.unwrap().tex.unwrap().texture, 6);
}

fn toon_of(m: &Material) -> &Toon {
    match &m.model {
        MaterialModel::Toon(t) => t,
        other => panic!("not toon: {other:?}"),
    }
}

/// A toon material with emission and nothing else set.
fn toon() -> Material {
    let toon = Toon {
        base_color: [1.0; 4],
        base_color_tex: None,
        shade_color: [1.0; 3],
        shade_tex: None,
        shade_shift: 0.0,
        shade_toony: 0.9,
        light_clamp: None,
        normal: None,
        emission: Some(Emission {
            color: [0.0; 3],
            tex: None,
            strength: 1.0,
            main_strength: 0.0,
            gradient: None,
            blink: None,
        }),
        matcaps: Vec::new(),
        rim: None,
        rim_shade: None,
        shade: None,
        color_adjust: None,
        outline: None,
    };
    Material {
        model: MaterialModel::Toon(toon),
        ..unlit()
    }
}
