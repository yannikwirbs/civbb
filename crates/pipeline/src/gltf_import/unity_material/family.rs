//! Which family of shaders a Unity material belongs to, by shader GUID, name or marker properties, with lilToon's variants,
//! and the property names each family's shaders read from clips.

use civbb_format::material::MaterialField;

use super::{Props, XToonMaterial};

/// Shader families with a mapping table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::gltf_import) enum Family {
    /// lilToon; the variant decides transparency and outline when the GUID or name gives it.
    LilToon(Option<LilVariant>),
    Poiyomi,
    /// UTS2, whose shaded side may have a texture of its own (`_1st_ShadeMap` without `_Use_BaseAs1st`), tiled by itself.
    Uts2 {
        own_shade: bool,
    },
    MToon,
    /// Unity's Standard shader, which `glows` with its `_EMISSION` keyword only.
    Standard {
        glows: bool,
    },
    /// VRChat Mobile Toon Lit: unshaded, albedo times (light + ambient).
    MobileToon,
    /// VRChat Mobile Toon Standard.
    MobileToonStandard,
    /// VRChat Mobile MatCap Lit.
    MobileMatcap,
    /// Unlit shaders and VRChat Mobile particles.
    Unlit,
    /// TSF (`TSF/Base1`, `TSF/BaseOutline1`): unlit, a matcap times the texture.
    Tsf,
    /// Anything else: a plain toon from the base colour.
    Unknown,
}

/// What a lilToon shader variant fixes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::gltf_import) struct LilVariant {
    /// Opaque, cutout or transparent; `None` for the multi shader, which reads `_TransparentMode`.
    pub alpha: Option<Alpha>,
    /// Draws an outline pass.
    pub outline: bool,
    /// One of lilToon Lite's shaders, which read fewer properties.
    pub lite: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::gltf_import) enum Alpha {
    Opaque,
    Cutout,
    Transparent,
}

/// lilToon shader GUIDs (from its `.shader.meta` files, lilToon is MIT-licensed) with their file names, which encode
/// the variant: `cutout`, `trans`/`onetrans`/`twotrans`/`overlay`/`ref`/`gem` and an `o`/`oo` outline suffix.
const LILTOON: &[(&str, &str)] = &[
    ("df12117ecd77c31469c224178886498e", "lts"),
    ("85d6126cae43b6847aff4b13f4adb8ec", "lts_cutout"),
    ("3b4aa19949601f046a20ca8bdaee929f", "lts_cutout_o"),
    ("3b3957e6c393b114bab6f835b4ed8f5d", "lts_cutout_oo"),
    ("00795bf598b44dc4e9bd363348e77085", "lts_fakeshadow"),
    ("a8d94439709469942bc7dcc9156ba110", "lts_gem"),
    ("efa77a80ca0344749b4f19fdd5891cbe", "lts_o"),
    ("b269573b9937b8340b3e9e191a3ba5a8", "lts_onetrans"),
    ("7171688840c632447b22ec14e2bdef7e", "lts_onetrans_o"),
    ("fba17785d6b2c594ab6c0303c834da65", "lts_oo"),
    ("94274b8ef5d3af842b9427384cba3a8f", "lts_overlay"),
    ("33e950d038b8dfd4f824f3985c2abfb7", "lts_overlay_one"),
    ("dce3f3e248acc7b4daeda00daf616b4d", "lts_ref"),
    ("3fb94a39b2685ee4d9817dcaf6542d99", "lts_ref_blur"),
    ("3eef4aee6ba0de047b0d40409ea2891c", "lts_tess"),
    ("bbfffd5515b843c41a85067191cbf687", "lts_tess_cutout"),
    ("5ba517885727277409feada18effa4a6", "lts_tess_cutout_o"),
    ("c6d605ee23b18fc46903f38c67db701f", "lts_tess_o"),
    ("90f83c35b0769a748abba5d0880f36d5", "lts_tess_onetrans"),
    ("67ed0252d63362a4ab23707a720508b7", "lts_tess_onetrans_o"),
    ("afa1a194f5a2fd243bda3a17bca1b36e", "lts_tess_trans"),
    ("9b0c2630b12933248922527d4507cfa9", "lts_tess_trans_o"),
    ("7e398ea50f9b70045b1774e05b46a39f", "lts_tess_twotrans"),
    ("7e61dbad981ad4f43a03722155db1c6a", "lts_tess_twotrans_o"),
    ("165365ab7100a044ca85fc8c33548a62", "lts_trans"),
    ("3c79b10c7e0b2784aaa4c2f8dd17d55e", "lts_trans_o"),
    ("0c762f24b85918a49812fc5690619178", "lts_trans_oo"),
    ("6a77405f7dfdc1447af58854c7f43f39", "lts_twotrans"),
    ("9cf054060007d784394b8b0bb703e441", "lts_twotrans_o"),
    ("381af8ba8e1740a41b9768ccfb0416c2", "ltsl"),
    ("b957dce3d03ff5445ac989f8de643c7f", "ltsl_cutout"),
    ("8cf5267d397b04846856f6d3d9561da0", "ltsl_cutout_o"),
    ("583a88005abb81a4ebbce757b4851a0d", "ltsl_o"),
    ("34c2907eba944ed45a43970e0c11bcfd", "ltsl_onetrans"),
    ("701268c07d37f5441b25b2cb99fae4b3", "ltsl_onetrans_o"),
    ("d28e4b78ba8368e49a44f86c0291df58", "ltsl_overlay"),
    ("dc9ded9f9d6f16c4e92cbb8f4269ae31", "ltsl_overlay_one"),
    ("0e3ece1bd59542743bccadb21f68318e", "ltsl_trans"),
    ("1c12a37046f07ac4486881deaf0187ea", "ltsl_trans_o"),
    ("82226adb1a0b8c4418f574cfdcf523da", "ltsl_twotrans"),
    ("62df797f407281640a224388953448cc", "ltsl_twotrans_o"),
    ("9294844b15dca184d914a632279b24e1", "ltsmulti"),
    ("69f861c14129e724096c0955f8079012", "ltsmulti_gem"),
    ("51b2dee0ab07bd84d8147601ff89e511", "ltsmulti_o"),
    ("d7af54cdd86902d41b8c240e06b93009", "ltsmulti_ref"),
];

/// A lilToon variant from its shader file name (`lts_trans_o`) or shader name (`Hidden/lilToonTransparentOutline`).
fn lil_variant(name: &str) -> LilVariant {
    let n = name.to_ascii_lowercase();
    let parts: Vec<&str> = n.split('_').collect();
    let outline = parts.last().is_some_and(|p| *p == "o" || *p == "oo") || n.contains("outline");
    let alpha = if n.contains("multi") {
        None
    } else if n.contains("cutout") {
        Some(Alpha::Cutout)
    } else if ["trans", "overlay", "ref", "gem"].iter().any(|k| n.contains(k)) {
        Some(Alpha::Transparent)
    } else {
        Some(Alpha::Opaque)
    };
    let lite = n.starts_with("ltsl") || n.contains("liltoonlite");
    LilVariant { alpha, outline, lite }
}

/// Whether a lilToon material uses the multi shader, by GUID or shader name.
pub(super) fn lil_multi(x: &XToonMaterial) -> bool {
    let file = LILTOON.iter().find(|(g, _)| *g == x.shader_guid).map(|(_, f)| *f);
    file.unwrap_or(&x.shader).to_ascii_lowercase().contains("multi")
}

/// Whether the family is lilToon with the properties that its Lite shaders lack.
fn full_lil(f: Family) -> bool {
    matches!(f, Family::LilToon(v) if !v.is_some_and(|v| v.lite))
}

/// Whether a family's shaders read a property.
type Reads = fn(Family) -> bool;

/// Unity property names material curves animate, the native field each drives and the families whose shaders read
/// it (ADR 0099). Materials of an unknown family, or not from Unity, read every name.
#[rustfmt::skip]
const CURVE_NAMES: &[(&str, MaterialField, Reads)] = {
    use Family as Fa;
    use MaterialField as F;
    &[
        ("_Color", F::BaseColor, |f| !matches!(f, Fa::Uts2 { .. })),
        ("_BaseColor", F::BaseColor, |f| matches!(f, Fa::Uts2 { .. })),
        ("_EmissionColor", F::Emission, |f| matches!(f, Fa::Standard { glows: true } | Fa::LilToon(_) | Fa::Poiyomi | Fa::MToon)),
        ("_Emissive_Color", F::Emission, |f| matches!(f, Fa::Uts2 { .. })),
        ("_UseEmission", F::EmissionStrength, |f| matches!(f, Fa::LilToon(_))),
        ("_ShadeColor", F::ShadeColor, |f| matches!(f, Fa::MToon)),
        ("_ShadowColor", F::ShadeColor, full_lil),
        ("_1st_ShadeColor", F::ShadeColor, |f| matches!(f, Fa::Uts2 { .. })),
        ("_RimColor", F::RimColor, |f| matches!(f, Fa::LilToon(_) | Fa::MToon)),
        ("_RimLightColor", F::RimColor, |f| matches!(f, Fa::Poiyomi | Fa::Uts2 { .. })),
        ("_OutlineColor", F::OutlineColor, |f| matches!(f, Fa::LilToon(_) | Fa::MToon)),
        ("_LineColor", F::OutlineColor, |f| matches!(f, Fa::Poiyomi)),
        ("_Outline_Color", F::OutlineColor, |f| matches!(f, Fa::Uts2 { .. })),
        ("_Metallic", F::Metallic, |f| matches!(f, Fa::Standard { .. })),
        ("_Glossiness", F::Roughness, |f| matches!(f, Fa::Standard { .. })),
        ("_Smoothness", F::Roughness, |_| false), // URP
        ("_BumpScale", F::NormalScale, |f| matches!(f, Fa::Standard { .. } | Fa::MToon) || full_lil(f)),
        ("_Cutoff", F::Cutoff, |_| true),
        ("_ShadeShift", F::ShadeShift, |f| matches!(f, Fa::MToon)),
        ("_ShadeToony", F::ShadeToony, |f| matches!(f, Fa::MToon)),
        ("_RimFresnelPower", F::RimPower, |f| matches!(f, Fa::MToon)),
        ("_MatCapBlend", F::MatcapStrength, full_lil),
        ("_MainTex_ST", F::BaseColorTransform, |_| true),
        ("_LightMinLimit", F::LightMin, |f| matches!(f, Fa::LilToon(_))),
        ("_LightMaxLimit", F::LightMax, |f| matches!(f, Fa::LilToon(_))),
    ]
};

/// The property names scripts may set a material of `family` by (ADR 0311), ascending: only those its shaders read, so a
/// shader we don't know has the few every shader has by these names. Where the material lacks the place, the caller drops it.
pub(super) fn script_names(family: Family) -> impl Iterator<Item = &'static str> {
    use Family as Fa;
    #[rustfmt::skip]
    const NAMES: &[(&str, Reads)] = &[
        ("_BaseColor", |f| matches!(f, Fa::Uts2 { .. })),
        ("_Color", |f| !matches!(f, Fa::Uts2 { .. } | Fa::MobileToon | Fa::MobileMatcap | Fa::Tsf)),
        ("_Cutoff", |_| true),
        ("_EmissionColor", |f| matches!(f, Fa::Standard { glows: true } | Fa::LilToon(_) | Fa::Poiyomi | Fa::MToon | Fa::MobileToonStandard)),
        // Not lilToon's: its map is baked with its mask.
        ("_EmissionMap", |f| matches!(f, Fa::Standard { glows: true } | Fa::Poiyomi | Fa::MToon | Fa::MobileToonStandard)),
        ("_Emissive_Color", |f| matches!(f, Fa::Uts2 { .. })),
        ("_Glossiness", |f| matches!(f, Fa::Standard { .. })),
        ("_MainTex", |f| !matches!(f, Fa::Tsf)),
        ("_Metallic", |f| matches!(f, Fa::Standard { .. })),
    ];
    NAMES
        .iter()
        .filter(move |(_, reads)| reads(family))
        .map(|(name, _)| *name)
}

/// The native field a Unity material property (without its component suffix) animates on a material of `family`;
/// `None` for a material not from Unity. Smoothness names drive roughness (the importer converts the keys).
pub(in crate::gltf_import) fn curve_field(family: Option<Family>, name: &str) -> Option<MaterialField> {
    let (_, field, reads) = CURVE_NAMES.iter().find(|(n, _, _)| *n == name)?;
    match family {
        None | Some(Family::Unknown) => Some(*field),
        Some(f) => reads(f).then_some(*field),
    }
}

/// The family of a saved material: its shader GUID, then its shader name, then marker properties (a material keeps
/// the properties of shaders it used before, so a GUID or name wins over markers).
pub(in crate::gltf_import) fn family(x: &XToonMaterial) -> Family {
    if let Some((_, file)) = LILTOON.iter().find(|(g, _)| *g == x.shader_guid) {
        return Family::LilToon(Some(lil_variant(file)));
    }
    let has = |k: &str| x.floats.contains_key(k);
    // `UCTS_DoubleShadeWithFeather.cginc`.
    let shade_map = x.textures.get("_1st_ShadeMap").is_some_and(|t| t.index.is_some());
    let uts2 = Family::Uts2 {
        own_shade: shade_map && !Props(x).on("_Use_BaseAs1st"),
    };
    let name = x.shader.to_ascii_lowercase();
    let missing = name.is_empty() || name == "hidden/internalerrorshader";
    if !missing {
        if name.starts_with("vrchat/mobile/matcap") {
            return Family::MobileMatcap;
        }
        if name.starts_with("vrchat/mobile/toon standard") {
            return Family::MobileToonStandard;
        }
        if name.starts_with("vrchat/mobile/toon") {
            return Family::MobileToon;
        }
        if name.starts_with("vrchat/mobile/particles") || name.starts_with("unlit/") || name.ends_with("/unlit") {
            return Family::Unlit;
        }
        if name.starts_with("tsf/") {
            return Family::Tsf;
        }
        if name.contains("poiyomi") {
            return Family::Poiyomi;
        }
        if name.contains("liltoon") {
            return Family::LilToon(Some(lil_variant(&name)));
        }
        if name.contains("unitychantoonshader") || name.contains("toon_doubleshadewithfeather") {
            return uts2;
        }
        if name.contains("mtoon") {
            return Family::MToon;
        }
        if name == "standard" {
            let glows = x.keywords.iter().any(|k| k == "_EMISSION");
            return Family::Standard { glows };
        }
        return Family::Unknown;
    }
    if has("_lilToonVersion") {
        Family::LilToon(None)
    } else if has("shader_master_label") || has("_ShaderOptimizerEnabled") {
        Family::Poiyomi
    } else if has("_utsVersion") {
        uts2
    } else if has("_MToonVersion") {
        Family::MToon
    } else {
        Family::Unknown
    }
}
