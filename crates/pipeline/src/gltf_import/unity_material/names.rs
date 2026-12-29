//! The property names of Unity's shaders that a world's scripts may set a material by, with what each means for the
//! imported material and what it holds at the start (ADR 0311).

use civbb_anim::material::{Given, give};
use civbb_format::material::{Material, MaterialField, MaterialModel, TextureSlot};
use civbb_format::math::Vec3;
use civbb_format::world::{Asset, MaterialName, Meaning, StartValue};

use super::super::Importer;
use super::super::unity_clip::Emitted;
use super::family::{Family, family, script_names};
use super::{BLACK, Props, WHITE, XToonMaterial};

/// A name of one material, before it is known which asset the material is.
#[derive(Clone, Debug)]
pub(in crate::gltf_import) struct Named {
    name: &'static str,
    means: Meaning,
    /// The saved colour or number; `None` for a texture, which the material holds.
    saved: Option<StartValue>,
}

/// The names of `m`, mapped from `x`, with what the import multiplied into its shade and emission.
pub(super) fn named(x: &XToonMaterial, m: &Material, shade: Option<Vec3>, emitted: Option<Emitted>) -> Vec<Named> {
    let family = family(x);
    let p = Props(x);
    let color = |name: &str, default| Some(StartValue::Color(x.colors.get(name).copied().unwrap_or(default)));
    let number = |name, default| Some(StartValue::Number(p.f(name, default)));
    // A shaded side that has the main texture takes what takes its place; MToon's has a texture of its own.
    let follows = matches!(&m.model, MaterialModel::Toon(t) if t.base_color_tex.is_some() && t.shade_tex == t.base_color_tex)
        && family != Family::MToon;
    let named = |name: &'static str| {
        let (means, saved) = match name {
            "_Color" | "_BaseColor" => {
                let means = Meaning::Color {
                    field: MaterialField::BaseColor,
                    srgb: true,
                    tint: [1.0; 3],
                    by_alpha: false,
                    shade,
                };
                (means, color(name, WHITE))
            }
            "_EmissionColor" | "_Emissive_Color" => {
                let lil = matches!(family, Family::LilToon(_));
                let by_alpha = emitted.is_some_and(|e| e.alpha);
                let tint = emitted.map_or([1.0; 3], |e| {
                    let weight = if e.alpha { 1.0 } else { e.weight };
                    e.tint.map(|t| t * weight)
                });
                let means = Meaning::Color {
                    field: MaterialField::Emission,
                    // `[HDR]` colours reach the shader as saved (ADR 0062).
                    srgb: matches!(family, Family::Standard { .. } | Family::MobileToonStandard),
                    tint,
                    by_alpha,
                    shade: None,
                };
                (means, color(name, if lil { WHITE } else { BLACK }))
            }
            "_Metallic" => (Meaning::Number(MaterialField::Metallic), number(name, 0.0)),
            "_Glossiness" => (Meaning::Number(MaterialField::Roughness), number(name, 0.5)),
            "_Cutoff" => (Meaning::Number(MaterialField::Cutoff), number(name, 0.5)),
            "_MainTex" => (Meaning::BaseTexture { shade: follows }, None),
            _ => (Meaning::EmissionTexture, None),
        };
        Named { name, means, saved }
    };
    script_names(family).map(named).collect()
}

/// The texture in the place a texture name means; `None` outside where the material has no such place.
fn slot(m: &Material, means: Meaning) -> Option<Option<TextureSlot>> {
    match (means, &m.model) {
        (Meaning::BaseTexture { .. }, MaterialModel::Pbr(p)) => Some(p.base_color_tex),
        (Meaning::BaseTexture { .. }, MaterialModel::Toon(t)) => Some(t.base_color_tex),
        (Meaning::BaseTexture { .. }, MaterialModel::Unlit(u)) => Some(u.color_tex),
        (Meaning::EmissionTexture, MaterialModel::Pbr(p)) => Some(p.emissive_tex),
        (Meaning::EmissionTexture, MaterialModel::Toon(t)) => t.emission.map(|e| e.tex),
        _ => None,
    }
}

/// Whether two materials hold the same, numbers within `1e-5`.
fn same(a: &Material, b: &Material) -> bool {
    fn close(a: &serde_json::Value, b: &serde_json::Value) -> bool {
        use serde_json::Value as V;
        match (a, b) {
            (V::Number(a), V::Number(b)) => (a.as_f64().zip(b.as_f64())).is_some_and(|(a, b)| (a - b).abs() <= 1e-5),
            (V::Array(a), V::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| close(a, b)),
            (V::Object(a), V::Object(b)) => {
                a.len() == b.len() && a.iter().all(|(k, a)| b.get(k).is_some_and(|b| close(a, b)))
            }
            _ => a == b,
        }
    }
    let value = |m| serde_json::to_value(m).expect("a material is JSON");
    close(&value(a), &value(b))
}

impl Importer<'_> {
    /// The names of the materials among `assets`, ascending. A start texture that is not among them is added at their
    /// end, while there is room.
    pub(in crate::gltf_import) fn material_names(&mut self, assets: &mut Vec<Asset>) -> Vec<MaterialName> {
        let cap = self.caps.script_names;
        let mut out = Vec::new();
        for at in 0..assets.len() {
            let Asset::Material(i) = assets[at] else {
                continue;
            };
            let (Some(names), Some(material)) = (self.names.get(i as usize), self.materials.get(i as usize)) else {
                continue;
            };
            for n in names {
                if out.len() >= cap {
                    return out;
                }
                let held = slot(material, n.means).map(|s| s.map(|s| s.texture));
                let value = match (&n.saved, held) {
                    (Some(StartValue::Color(c)), _) => Given::Color(*c),
                    (Some(StartValue::Number(v)), _) => Given::Number(*v),
                    (None, Some(texture)) => Given::Texture(texture),
                    _ => continue,
                };
                let mut put_back = material.clone();
                if !give(&mut put_back, &n.means, value) {
                    continue;
                }
                // What a script reads and sets back must not change what is drawn. A cutoff beyond 0 to 1 is clamped on
                // both sides.
                if !same(&put_back, material) {
                    self.warnings.push(format!(
                        "X_scripts: material {:?} is not what its {} says; scripts cannot set it",
                        material.name, n.name
                    ));
                    continue;
                }
                let start = match value {
                    Given::Texture(None) => None,
                    Given::Texture(Some(t)) => {
                        let found = assets.iter().position(|a| *a == Asset::Texture(t));
                        let at = found.or_else(|| {
                            (assets.len() < self.caps.script_assets).then(|| {
                                assets.push(Asset::Texture(t));
                                assets.len() - 1
                            })
                        });
                        at.map(|at| StartValue::Asset(at as u32))
                    }
                    _ => n.saved.clone(),
                };
                out.push(MaterialName {
                    material: at as u32,
                    name: n.name.into(),
                    means: n.means,
                    start,
                });
            }
        }
        out
    }
}
