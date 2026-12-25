//! Unity materials from the source package's `X_toon_material` (ADR 0043): the shader family fingerprinted by shader
//! GUID, name or marker properties, then mapped by that family's table to the native Toon, PBR or Unlit model.
//!
//! The extension holds a material as Unity saved it (colours sRGB-encoded, tiling V-up), so shaders missing from the
//! exporter's project still map. Mappings are approximations of each family's look; parity scores measure them.

use std::collections::{BTreeMap, BTreeSet};

use civbb_anim::material::{to_linear, to_srgb};
use civbb_format::animator::{Clip, MeshProperty, Target};
use civbb_format::material::{
    AlphaMode, ColorAdjust, ColorSpace, Emission, LightClamp, Matcap, MatcapBlend, Material, MaterialField,
    MaterialModel, Normal, Outline, Pbr, Rim, RimShade, Shade, TextureSlot, Toon, Unlit,
};
use civbb_format::math::Vec3;
use image::imageops::sample_bilinear;
use image::{ExtendedColorType, RgbaImage};
use serde::Deserialize;

use super::Importer;
use super::material::{mtoon0_shade, png, texels};
use super::unity_clip::{Emitted, bound_hdr};
use family::{Alpha, lil_multi};
pub(super) use family::{Family, curve_field, family};

mod family;

/// One material's `X_toon_material`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct XToonMaterial {
    /// Shader name; `Hidden/InternalErrorShader` when the shader was missing from the exporter's project.
    pub shader: String,
    /// The shader asset's GUID, also for missing shaders; empty for built-in ones.
    #[serde(default)]
    pub shader_guid: String,
    /// Custom render queue, or -1 for the shader's own.
    #[serde(default = "minus_one")]
    pub render_queue: i32,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub floats: BTreeMap<String, f32>,
    #[serde(default)]
    pub ints: BTreeMap<String, i32>,
    #[serde(default)]
    pub colors: BTreeMap<String, [f32; 4]>,
    #[serde(default)]
    pub textures: BTreeMap<String, XTexture>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct XTexture {
    /// glTF texture index.
    pub index: Option<u32>,
    /// Unity's `[scale x, scale y, offset x, offset y]`, V up.
    pub scale_offset: [f32; 4],
}

fn minus_one() -> i32 {
    -1
}

/// Saved properties with their defaults.
struct Props<'a>(&'a XToonMaterial);

impl Props<'_> {
    /// A float property; Unity 2021+ saves some as ints.
    fn f(&self, k: &str, default: f32) -> f32 {
        let int = || self.0.ints.get(k).map(|&i| i as f32);
        self.0.floats.get(k).copied().or_else(int).unwrap_or(default)
    }

    fn on(&self, k: &str) -> bool {
        self.f(k, 0.0) != 0.0
    }

    /// A colour in linear space; alpha stays as saved.
    fn color(&self, k: &str, default: [f32; 4]) -> [f32; 4] {
        let c = self.0.colors.get(k).copied().unwrap_or(default);
        [to_linear(c[0]), to_linear(c[1]), to_linear(c[2]), c[3]]
    }

    fn rgb(&self, k: &str, default: [f32; 4]) -> Vec3 {
        let c = self.color(k, default);
        [c[0], c[1], c[2]]
    }

    /// An `[HDR]` colour: Unity saves it linear and passes it to the shader as saved (probed, ADR 0062).
    fn hdr_rgb(&self, k: &str, default: [f32; 4]) -> Vec3 {
        let c = self.0.colors.get(k).copied().unwrap_or(default);
        [c[0], c[1], c[2]]
    }
}

const WHITE: [f32; 4] = [1.0; 4];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

fn mul(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

fn scale(a: Vec3, s: f32) -> Vec3 {
    a.map(|x| x * s)
}

/// Unity's V-up `_ST` as the format's V-down scale and offset: `v' = 1 - ((1 - v) s + o) = v s + (1 - s - o)`.
pub(super) fn st_to_gltf(st: [f32; 4]) -> [f32; 4] {
    [st[0], st[1], st[2], 1.0 - st[1] - st[3]]
}

/// The main texture's tiling as the format's, whether the texture is set or not.
fn main_st(x: &XToonMaterial) -> [f32; 4] {
    let main = x.textures.get("_MainTex");
    st_to_gltf(main.map_or([1.0, 1.0, 0.0, 0.0], |t| t.scale_offset))
}

/// A plain toon over a base colour: shadows a quarter darker, lit as Unity's toon families light (light plus ambient,
/// clamped), nothing else. The fallback where a family's own shading has no counterpart.
fn plain_toon(base_color: [f32; 4], base_color_tex: Option<TextureSlot>) -> Toon {
    Toon {
        base_color,
        base_color_tex,
        shade_color: scale([base_color[0], base_color[1], base_color[2]], 0.75),
        shade_tex: base_color_tex,
        shade_shift: 0.0,
        shade_toony: 0.9,
        light_clamp: Some(LightClamp { min: 0.0, max: 1.0 }),
        normal: None,
        emission: None,
        matcaps: Vec::new(),
        rim: None,
        rim_shade: None,
        shade: None,
        color_adjust: None,
        outline: None,
    }
}

/// A plain fresnel rim: no ramp, no shadow mask, not tinted by the albedo.
fn rim(color: Vec3, power: f32) -> Rim {
    Rim {
        color,
        power,
        border: 0.5,
        blur: 1.0,
        shadow_mask: 0.0,
        main_strength: 0.0,
    }
}

/// Emission not tinted by the albedo.
fn emission(color: Vec3, tex: Option<TextureSlot>) -> Emission {
    Emission {
        color,
        tex,
        main_strength: 0.0,
    }
}

/// An untinted matcap without mask or emission.
fn matcap(tex: Option<TextureSlot>, strength: f32, blend: MatcapBlend) -> Matcap {
    Matcap {
        tex,
        strength,
        blend,
        color: [1.0; 3],
        mask_tex: None,
        emission: 0.0,
    }
}

/// An outline without a colour texture.
fn outline(width: f32, color: Vec3, width_tex: Option<TextureSlot>) -> Outline {
    Outline {
        width,
        color,
        width_tex,
        tex: None,
    }
}

/// A normal map when its texture is set.
fn normal(tex: Option<TextureSlot>, scale: f32) -> Option<Normal> {
    tex.map(|tex| Normal { tex, scale })
}

impl Importer<'_> {
    /// Replaces every material that carries `X_toon_material` with its family's mapping.
    pub(super) fn unity_materials(&mut self) -> Result<(), String> {
        let doc = self.doc;
        for (i, m) in doc.materials().enumerate() {
            let Some(v) = m.extension_value("X_toon_material") else {
                continue;
            };
            let x = XToonMaterial::deserialize(v).map_err(|e| format!("X_toon_material: material {i}: {e}"))?;
            self.families.resize(self.materials.len(), None);
            self.families[i] = Some(family(&x));
            let name = self.materials[i].name.clone();
            self.materials[i] = Material {
                name,
                ..self.unity_material(&x)
            };
            self.bound_hdr.resize(self.materials.len(), Vec::new());
            self.bound_hdr[i] = bound_hdr(&x, &self.materials[i]);
            self.emitted.resize(self.materials.len(), None);
            self.emitted[i] = self.emits.take();
            if family(&x) == Family::MToon {
                let p = Props(&x);
                let name = self.materials[i].name.clone();
                let has = |k: &str| x.textures.get(k).is_some_and(|t| t.index.is_some());
                self.mtoon0_losses(&name, |k, d| p.f(k, d), has, |k| p.hdr_rgb(k, BLACK));
            }
        }
        Ok(())
    }

    /// Gives the Standard materials without `_EMISSION` a black emission texture where `clips` animate the emission of
    /// another material of their renderer: a curve drives them all, and Unity shows it on that one only.
    pub(super) fn keep_dark(&mut self, clips: &[Clip]) {
        let targets = clips.iter().flat_map(|c| &c.curves).filter_map(|c| match c.target {
            Target::Mesh {
                mesh,
                property:
                    MeshProperty::Material {
                        field: MaterialField::Emission,
                        ..
                    },
            } => Some(mesh),
            _ => None,
        });
        let meshes: BTreeSet<u32> = targets.collect();
        let drawn = meshes.iter().flat_map(|&m| &self.meshes[m as usize].submeshes);
        let dark = |m: &u32| self.families.get(*m as usize) == Some(&Some(Family::Standard { glows: false }));
        let materials: BTreeSet<u32> = drawn.map(|s| s.material).filter(dark).collect();
        if materials.is_empty() {
            return;
        }
        let black = png(&[0; 3], 1, 1, ExtendedColorType::Rgb8).expect("one texel into memory");
        let texture = self.add_png("black".into(), ColorSpace::Srgb, black);
        for m in materials {
            if let MaterialModel::Pbr(p) = &mut self.materials[m as usize].model {
                p.emissive_tex = Some(TextureSlot {
                    texture,
                    uv_set: 0,
                    scale_offset: [1.0, 1.0, 0.0, 0.0],
                });
            }
        }
    }

    /// A texture property as a slot, or `None` when unset or unusable.
    fn unity_slot(&mut self, x: &XToonMaterial, key: &str, space: ColorSpace) -> Option<TextureSlot> {
        let t = x.textures.get(key)?;
        let index = t.index? as usize;
        let Some(texture) = self.doc.textures().nth(index) else {
            self.warnings.push(format!(
                "X_toon_material: {key} names texture {index}, which does not exist; slot dropped"
            ));
            return None;
        };
        self.slot(&texture, 0, Some(st_to_gltf(t.scale_offset)), space)
    }

    /// One of Poiyomi's matcaps (`n` is "" or "2"). Each blends into the colour before lighting by separate replace,
    /// multiply and add weights, and its emission adds after (`CGI_PoiMatcap.cginc`, 7.3): the largest weight picks
    /// the blend, and an added matcap takes its emission into the strength.
    fn poiyomi_matcap(&mut self, x: &XToonMaterial, n: &str) -> Matcap {
        let p = Props(x);
        let w = |k: &str| p.f(&format!("_Matcap{n}{k}"), 0.0);
        let weights = [
            (MatcapBlend::Replace, w("Replace")),
            (MatcapBlend::Multiply, w("Multiply")),
            (MatcapBlend::Add, w("Add")),
        ];
        // Ties go to the later entry: add, then multiply.
        let (blend, weight) = weights.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).expect("three");
        let (strength, emission) = match blend {
            MatcapBlend::Add => (weight + w("EmissionStrength"), 0.0),
            _ => (weight, w("EmissionStrength")),
        };
        let tint = p.color(&format!("_Matcap{n}Color"), WHITE);
        let mask_tex = if p.on(&format!("_Matcap{n}MaskInvert")) {
            None
        } else {
            let (mask, uv) = (format!("_Matcap{n}Mask"), format!("_Matcap{n}MaskUV"));
            self.poiyomi_slot(x, &mask, &uv, ColorSpace::Linear)
        };
        Matcap {
            tex: self.unity_slot(x, &format!("_Matcap{n}"), ColorSpace::Srgb),
            strength: strength * tint[3],
            blend,
            color: scale([tint[0], tint[1], tint[2]], p.f(&format!("_Matcap{n}Intensity"), 1.0)),
            mask_tex,
            emission: emission * tint[3],
        }
    }

    /// A Poiyomi texture property on the UV set its `uv` property names (`poiMesh.uv[...]`: 0 and 1 are the mesh's
    /// first two sets; the others read UV0, with a warning).
    fn poiyomi_slot(&mut self, x: &XToonMaterial, key: &str, uv: &str, space: ColorSpace) -> Option<TextureSlot> {
        let mut slot = self.unity_slot(x, key, space)?;
        match Props(x).f(uv, 0.0) as i32 {
            0 => {}
            1 => slot.uv_set = 1,
            n => self
                .warnings
                .push(format!("X_toon_material: Poiyomi {uv} {n} has no counterpart; UV0")),
        }
        Some(slot)
    }

    /// What a repeating bilinear sampler returns at `u = 0` on the middle row of a colour texture property (the
    /// first and last texels averaged), linear; `None` when unset or undecodable.
    fn unity_texel_at_zero(&mut self, x: &XToonMaterial, key: &str) -> Option<Vec3> {
        let row = self.unity_middle_row(x, key)?;
        let (a, b) = (row[0], row[row.len() - 1]);
        Some(std::array::from_fn(|c| {
            (to_linear(f32::from(a[c]) / 255.0) + to_linear(f32::from(b[c]) / 255.0)) * 0.5
        }))
    }

    /// A linear ramp texture property sampled along its middle row: where it leaves its darkest value and where it
    /// reaches its brightest (texel centres, 0 to 1), and the darkest value (channels averaged); `None` when unset or
    /// undecodable.
    fn unity_ramp(&mut self, x: &XToonMaterial, key: &str) -> Option<(f32, f32, f32)> {
        let row = self.unity_middle_row(x, key)?;
        let v: Vec<f32> = row
            .iter()
            .map(|t| (f32::from(t[0]) + f32::from(t[1]) + f32::from(t[2])) / (3.0 * 255.0))
            .collect();
        let (dark, bright) = v.iter().fold((1.0f32, 0.0f32), |(d, b), &x| (d.min(x), b.max(x)));
        let centre = |i: usize| (i as f32 + 0.5) / v.len() as f32;
        let lo = v.iter().position(|&x| x > dark).map_or(0, |i| i.saturating_sub(1));
        let hi = v.iter().position(|&x| x >= bright).unwrap_or(0).max(lo);
        if dark == bright {
            return Some((0.0, 1.0, dark));
        }
        Some((centre(lo), centre(hi), dark))
    }

    /// The middle row of a texture property's image as RGBA8; `None` when unset or undecodable (with a warning).
    fn unity_middle_row(&mut self, x: &XToonMaterial, key: &str) -> Option<Vec<[u8; 4]>> {
        let index = x.textures.get(key)?.index?;
        let img = match self.unity_texels(index) {
            Ok(img) => img,
            Err(e) => {
                self.warnings.push(format!("X_toon_material: {key}: {e}; ignored"));
                return None;
            }
        };
        let y = img.height() / 2;
        let row: Vec<_> = (0..img.width()).map(|i| img.get_pixel(i, y).0).collect();
        (!row.is_empty()).then_some(row)
    }

    /// The decoded image of a texture.
    fn unity_texels(&mut self, texture: u32) -> Result<RgbaImage, String> {
        let t = self.doc.textures().nth(texture as usize).ok_or("no such texture")?;
        let (bytes, format) = self.image_bytes(t.source().index())?;
        texels(&bytes, format)
    }

    /// lilToon's emission map under its blend mask. The shader multiplies the two, alpha included, which scales the blend
    /// (`lilEmission`), and the model has one texture for both. A mask that cannot be multiplied in is reported.
    fn liltoon_emission_tex(&mut self, x: &XToonMaterial) -> Option<TextureSlot> {
        let set = |k: &str| x.textures.get(k).and_then(|t| Some((t.index?, t.scale_offset)));
        let map = set("_EmissionMap");
        // The multi shader reads the mask by keyword (`lil_replace_keywords.hlsl`).
        let read = !lil_multi(x) || x.keywords.iter().any(|k| k == "_SUNDISK_SIMPLE");
        if let Some((mask, tiling)) = set("_EmissionBlendMask").filter(|_| read) {
            // The mask is on the first UV set whatever the map is on.
            let apart = map.is_some_and(|m| m.1 != tiling || Props(x).on("_EmissionMap_UVMode"));
            let masked = if apart {
                Err("other texture coordinates than _EmissionMap's".into())
            } else {
                self.masked(map.map(|m| m.0), mask)
            };
            match masked {
                Ok(Some(texture)) => {
                    return Some(TextureSlot {
                        texture,
                        uv_set: 0,
                        scale_offset: st_to_gltf(tiling),
                    });
                }
                Ok(None) => {}
                Err(e) => self
                    .warnings
                    .push(format!("X_toon_material: _EmissionBlendMask dropped: {e}")),
            }
        }
        self.unity_slot(x, "_EmissionMap", ColorSpace::Srgb)
    }

    /// A texture of `map` (white without one) times `mask`, both with their alpha, in linear light and in the size of the
    /// larger; `None` where the mask is white. Made once for each pair.
    fn masked(&mut self, map: Option<u32>, mask: u32) -> Result<Option<u32>, String> {
        if let Some(done) = self.masked.get(&(map, mask)) {
            return done.clone();
        }
        let done = self.multiplied(map, mask).map(|png| {
            let name = || self.doc.textures().nth(mask as usize)?.source().name();
            let name = name().unwrap_or("emission").to_owned();
            png.map(|png| self.add_png(name, ColorSpace::Srgb, png))
        });
        self.masked.insert((map, mask), done.clone());
        done
    }

    fn multiplied(&mut self, map: Option<u32>, mask: u32) -> Result<Option<Vec<u8>>, String> {
        let mask = self.unity_texels(mask)?;
        if mask.pixels().all(|p| p.0 == [255; 4]) {
            return Ok(None);
        }
        let area = |i: &RgbaImage| u64::from(i.width()) * u64::from(i.height());
        let (large, small) = match map.map(|m| self.unity_texels(m)).transpose()? {
            None => (mask, None),
            Some(map) if area(&map) < area(&mask) => (mask, Some(map)),
            Some(map) => (map, Some(mask)),
        };
        let (w, h) = large.dimensions();
        let at = |x: u32, y: u32| match &small {
            None => [255; 4],
            Some(s) if s.dimensions() == (w, h) => s.get_pixel(x, y).0,
            Some(s) => {
                let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                sample_bilinear(s, u, v).expect("inside the image").0
            }
        };
        let linear: [f32; 256] = std::array::from_fn(|i| to_linear(i as f32 / 255.0));
        let mut out = Vec::with_capacity(large.len() / 4 * 3);
        for (x, y, a) in large.enumerate_pixels() {
            let b = at(x, y);
            let alpha = f32::from(a[3]) * f32::from(b[3]) / (255.0 * 255.0);
            let lit = |c: usize| to_srgb(linear[usize::from(a[c])] * linear[usize::from(b[c])] * alpha);
            out.extend([0, 1, 2].map(|c| (lit(c) * 255.0).round() as u8));
        }
        png(&out, w, h, ExtendedColorType::Rgb8).map(Some)
    }

    fn unity_material(&mut self, x: &XToonMaterial) -> Material {
        let p = Props(x);
        let family = family(x);
        let srgb = ColorSpace::Srgb;
        let main = self.unity_slot(x, "_MainTex", srgb);
        // Transparency from the render queue when the material sets one, else from the family.
        let queue_alpha = match x.render_queue {
            q if q >= 2501 => Some(Alpha::Transparent),
            q if q >= 2450 => Some(Alpha::Cutout),
            q if q >= 0 => Some(Alpha::Opaque),
            _ => None,
        };
        let mode_alpha = |mode: f32| match mode as i32 {
            0 => Alpha::Opaque,
            1 => Alpha::Cutout,
            _ => Alpha::Transparent,
        };
        let (model, alpha, cull) = match family {
            Family::LilToon(variant) => {
                let alpha = variant.and_then(|v| v.alpha).or(queue_alpha).unwrap_or_else(|| {
                    match p.f("_TransparentMode", 0.0) as i32 {
                        0 => Alpha::Opaque,
                        1 => Alpha::Cutout,
                        _ => Alpha::Transparent,
                    }
                });
                let outline = variant.is_some_and(|v| v.outline);
                if variant.is_none() {
                    self.warnings.push(format!(
                        "X_toon_material: lilToon shader {} unknown, outline left off",
                        x.shader_guid
                    ));
                }
                (
                    MaterialModel::Toon(self.liltoon(x, main, outline)),
                    alpha,
                    p.f("_Cull", 2.0),
                )
            }
            Family::Poiyomi => {
                let base = p.color("_Color", WHITE);
                let main = self.poiyomi_slot(x, "_MainTex", "_MainTextureUV", srgb);
                let mut t = plain_toon(base, main);
                let ramp = x.textures.get("_ToonRamp").is_some_and(|t| t.index.is_some());
                if p.f("_LightingRampType", 0.0) == 0.0 && !ramp {
                    // A ramp texture lights the surface by `lerp(1, ramp, strength)`; Poiyomi's default ramp is white,
                    // so without one every side is fully lit (`CGI_PoiLighting.cginc`, 7.3).
                    t.shade_color = [base[0], base[1], base[2]];
                }
                let normal_tex = self.poiyomi_slot(x, "_BumpMap", "_BumpMapUV", ColorSpace::Linear);
                t.normal = normal(normal_tex, p.f("_BumpScale", 1.0));
                // The second matcap is compiled in by `COLOR_GRADING_HDR_3D`; without the first, the first slot is off.
                let second = x.keywords.iter().any(|k| k == "COLOR_GRADING_HDR_3D") && p.on("_Matcap2Enable");
                if p.on("_MatcapEnable") {
                    let first = self.poiyomi_matcap(x, "");
                    t.matcaps.push(first);
                } else if second {
                    t.matcaps.push(matcap(None, 0.0, MatcapBlend::Add));
                }
                if second {
                    let second = self.poiyomi_matcap(x, "2");
                    t.matcaps.push(second);
                }
                if p.on("_EnableRimLighting") {
                    let color = scale(p.rgb("_RimLightColor", WHITE), p.color("_RimLightColor", WHITE)[3]);
                    t.rim = Some(rim(color, 5.0));
                }
                if p.on("_EnableEmission") {
                    let e = Emitted {
                        color: p.hdr_rgb("_EmissionColor", BLACK),
                        weight: p.f("_EmissionStrength", 1.0),
                        alpha: false,
                        tint: [1.0; 3],
                    };
                    self.emits = Some(e);
                    t.emission = Some(emission(
                        e.shown(),
                        self.poiyomi_slot(x, "_EmissionMap", "_EmissionMapUV", srgb),
                    ));
                }
                let alpha = queue_alpha.unwrap_or_else(|| mode_alpha(p.f("_Mode", 0.0)));
                (MaterialModel::Toon(t), alpha, p.f("_Cull", 2.0))
            }
            Family::Uts2 => (
                MaterialModel::Toon(self.uts2(x, main)),
                queue_alpha.unwrap_or(Alpha::Opaque),
                p.f("_CullMode", 2.0),
            ),
            Family::MToon => {
                let base = p.color("_Color", WHITE);
                let mut t = plain_toon(base, main);
                t.light_clamp = None;
                t.shade_color = p.rgb("_ShadeColor", [0.97, 0.81, 0.86, 1.0]);
                // The shader reads only the main texture's `_ST`, for every texture but the matcap (`MToonCore.cginc`).
                let scale_offset = main_st(x);
                let mut slot = |key: &str, space| {
                    let slot = self.unity_slot(x, key, space)?;
                    Some(TextureSlot { scale_offset, ..slot })
                };
                t.shade_tex = slot("_ShadeTexture", srgb);
                let normal_tex = slot("_BumpMap", ColorSpace::Linear);
                let emission_tex = slot("_EmissionMap", srgb);
                [t.shade_shift, t.shade_toony] = mtoon0_shade(p.f("_ShadeShift", 0.0), p.f("_ShadeToony", 0.9));
                t.normal = normal(normal_tex, p.f("_BumpScale", 1.0));
                t.rim = Some(rim(p.hdr_rgb("_RimColor", BLACK), p.f("_RimFresnelPower", 1.0)));
                t.emission = Some(emission(p.hdr_rgb("_EmissionColor", BLACK), emission_tex));
                if p.f("_OutlineWidthMode", 0.0) as i32 == 1 {
                    // World outline width in centimetres.
                    let width_tex = slot("_OutlineWidthTexture", ColorSpace::Linear);
                    t.outline = Some(outline(
                        p.f("_OutlineWidth", 0.0) * 0.01,
                        p.rgb("_OutlineColor", BLACK),
                        width_tex.map(|s| self.width_from_red(s)),
                    ));
                }
                if let Some(mut tex) = self.unity_slot(x, "_SphereAdd", srgb) {
                    tex.scale_offset = [1.0, 1.0, 0.0, 0.0];
                    t.matcaps.push(matcap(Some(tex), 1.0, MatcapBlend::Add));
                }
                let alpha = queue_alpha.unwrap_or_else(|| mode_alpha(p.f("_BlendMode", 0.0)));
                (MaterialModel::Toon(t), alpha, p.f("_CullMode", 2.0))
            }
            Family::Standard { glows } => {
                if x.textures.get("_MetallicGlossMap").is_some_and(|t| t.index.is_some()) {
                    self.warnings
                        .push("X_toon_material: Standard metallic-gloss map (R metal, A smooth) dropped".into());
                }
                let pbr = Pbr {
                    base_color: p.color("_Color", WHITE),
                    base_color_tex: main,
                    metallic: p.f("_Metallic", 0.0),
                    roughness: 1.0 - p.f("_Glossiness", 0.5),
                    metallic_roughness_tex: None,
                    normal_tex: self.unity_slot(x, "_BumpMap", ColorSpace::Linear),
                    normal_scale: p.f("_BumpScale", 1.0),
                    occlusion_tex: self.unity_slot(x, "_OcclusionMap", ColorSpace::Linear),
                    emissive: if glows {
                        p.rgb("_EmissionColor", BLACK)
                    } else {
                        [0.0; 3]
                    },
                    emissive_tex: if glows {
                        self.unity_slot(x, "_EmissionMap", srgb)
                    } else {
                        None
                    },
                };
                let alpha = queue_alpha.unwrap_or_else(|| mode_alpha(p.f("_Mode", 0.0)));
                (MaterialModel::Pbr(pbr), alpha, 2.0)
            }
            Family::MobileToon | Family::MobileMatcap => {
                // Toon Lit and MatCap Lit have neither a colour, a Lambert term nor emission: the texture (times
                // the matcap) times light plus ambient, unclamped. A shade equal to the lit colour gives that
                // under the additive light model (ADR 0050; the SDK's `VRChat-Mobile-ToonLit.shader`).
                let mut t = plain_toon(WHITE, main);
                t.light_clamp = None;
                t.shade_color = [1.0; 3];
                if family == Family::MobileMatcap {
                    let tex = self.unity_slot(x, "_MatCap", srgb);
                    let strength = if tex.is_some() { 1.0 } else { 0.0 };
                    t.matcaps.push(matcap(tex, strength, MatcapBlend::Multiply));
                }
                (MaterialModel::Toon(t), queue_alpha.unwrap_or(Alpha::Opaque), 2.0)
            }
            Family::MobileToonStandard => {
                let base = p.color("_Color", WHITE);
                let mut t = plain_toon(base, main);
                // `albedo * maybe_saturate(lerp(albedo * _ShadowAlbedo, 1, brightness) * light + ambient)`, brightness
                // `min(1, _Ramp(n.l * 0.5 + 0.5) + _ShadowBoost)` (`Helpers.cginc`, `GetDiffuseBRDFBase`): the shadow is
                // the albedo times itself times the tint, mixed in by one minus the darkest brightness, and the ramp's
                // rise is MToon's step. The light model is exact where brightness is 1 (a flat ramp); in shadow the
                // ambient is darkened with the rest.
                let (lo, hi, dark) = self.unity_ramp(x, "_Ramp").unwrap_or((0.0, 1.0, 1.0));
                t.shade_color = scale([base[0], base[1], base[2]], p.f("_ShadowAlbedo", 0.5));
                t.shade_shift = 1.0 - (lo + hi);
                t.shade_toony = 1.0 - (hi - lo);
                t.shade = Some(Shade {
                    strength: 1.0 - (dark + p.f("_ShadowBoost", 0.0)).min(1.0),
                    main_strength: 1.0,
                    second_color: [0.0; 3],
                    second_strength: 0.0,
                    second_border: 0.0,
                    second_blur: 0.0,
                    border_color: [0.0; 3],
                    border_range: 0.0,
                });
                if p.f("_LimitBrightness", 1.0) == 0.0 {
                    t.light_clamp = None;
                }
                // Emission is always on: map times colour times strength (`VertexFragment.cginc`).
                let emission_tex = self.unity_slot(x, "_EmissionMap", srgb);
                let color = scale(p.rgb("_EmissionColor", BLACK), p.f("_EmissionStrength", 1.0));
                t.emission = Some(emission(color, emission_tex));
                if p.f("_MinBrightness", 0.0) != 0.0 {
                    self.warnings.push(
                        "X_toon_material: Toon Standard _MinBrightness (albedo added as emission) dropped".into(),
                    );
                }
                (MaterialModel::Toon(t), queue_alpha.unwrap_or(Alpha::Opaque), 2.0)
            }
            Family::Tsf => {
                // `matcap(view normal) * [_Color] * [_MainTex] * _Brightness`, no lighting; the tint and the texture
                // by keyword (`TSF.shader`). A light clamped to exactly 1 and a multiplying matcap give that.
                let keyword = |k: &str| x.keywords.iter().any(|w| w == k);
                let tint = if keyword("_COLOR_ON") {
                    p.color("_Color", WHITE)
                } else {
                    WHITE
                };
                let base = scale([tint[0], tint[1], tint[2]], p.f("_Brightness", 1.0));
                let mut t = plain_toon(
                    [base[0], base[1], base[2], tint[3]],
                    main.filter(|_| keyword("_TEX_ON")),
                );
                t.shade_color = base;
                t.light_clamp = Some(LightClamp { min: 1.0, max: 1.0 });
                let tex = self.unity_slot(x, "_ToonShade", srgb);
                t.matcaps.push(matcap(tex, 1.0, MatcapBlend::Multiply));
                if x.shader.to_ascii_lowercase().contains("outline") {
                    // Object-space normal offset by `_Outline * 0.01`.
                    let color = p.rgb("_OutlineColor", [0.5, 0.5, 0.5, 1.0]);
                    t.outline = Some(outline(p.f("_Outline", 0.01) * 0.01, color, None));
                }
                (MaterialModel::Toon(t), queue_alpha.unwrap_or(Alpha::Opaque), 2.0)
            }
            Family::Unlit => {
                let u = Unlit {
                    color: p.color("_Color", WHITE),
                    color_tex: main,
                };
                let blend = x.shader.to_ascii_lowercase().contains("particles");
                let alpha = if blend {
                    Alpha::Transparent
                } else {
                    queue_alpha.unwrap_or(Alpha::Opaque)
                };
                (MaterialModel::Unlit(u), alpha, 2.0)
            }
            Family::Unknown => {
                self.warnings.push(format!(
                    "X_toon_material: shader {:?} has no mapping; plain toon",
                    x.shader
                ));
                let cull = x
                    .floats
                    .get("_Cull")
                    .or(x.floats.get("_CullMode"))
                    .copied()
                    .unwrap_or(2.0);
                (
                    MaterialModel::Toon(plain_toon(p.color("_Color", WHITE), main)),
                    queue_alpha.unwrap_or(Alpha::Opaque),
                    cull,
                )
            }
        };
        let alpha = match alpha {
            Alpha::Opaque => AlphaMode::Opaque,
            Alpha::Cutout => AlphaMode::Mask {
                cutoff: p.f("_Cutoff", 0.5).clamp(0.0, 1.0),
            },
            Alpha::Transparent => AlphaMode::Blend,
        };
        Material {
            name: String::new(),
            model,
            alpha,
            double_sided: cull as i32 == 0,
            // Unity's render queue, as an offset within the pass (ADR 0090).
            order: if x.render_queue >= 0 {
                x.render_queue.min(5000) - alpha.queue_base()
            } else {
                0
            },
        }
    }

    /// lilToon: main colour, normal map, first shadow, rim, first matcap, emission and outline when enabled.
    fn liltoon(&mut self, x: &XToonMaterial, main: Option<TextureSlot>, outline: bool) -> Toon {
        let p = Props(x);
        let srgb = ColorSpace::Srgb;
        let base = p.color("_Color", WHITE);
        let mut t = plain_toon(base, main);
        let base_rgb = [base[0], base[1], base[2]];
        t.light_clamp = Some(LightClamp {
            min: p.f("_LightMinLimit", 0.05),
            max: p.f("_LightMaxLimit", 1.0),
        });
        // Tone correction: every variant applies it, the multi shader only with its keyword (`EFFECT_HUE_VARIATION`,
        // lilToon's `lil_replace_keywords.hlsl`). A vector, not a colour: as saved. The mask is not modelled.
        let identity = [0.0, 1.0, 1.0, 1.0];
        let hsvg = x.colors.get("_MainTexHSVG").copied().unwrap_or(identity);
        if hsvg != identity && (!lil_multi(x) || x.keywords.iter().any(|k| k == "EFFECT_HUE_VARIATION")) {
            let [hue, saturation, value, gamma] = hsvg;
            t.color_adjust = Some(ColorAdjust {
                hue,
                saturation,
                value,
                gamma,
            });
        }
        if p.on("_UseBumpMap") {
            let tex = self.unity_slot(x, "_BumpMap", ColorSpace::Linear);
            t.normal = normal(tex, p.f("_BumpScale", 1.0));
        }
        if p.on("_UseShadow") {
            // Shadowed albedo is the albedo times the shadow colour, mixed in by strength; the shadow texture replaces
            // the main texture there when set. The ramp runs over half-Lambert `(n . l + 1) / 2` from
            // `_ShadowBorder - _ShadowBlur / 2` to `_ShadowBorder + _ShadowBlur / 2`, both clamped to 0 to 1; in MToon's
            // terms (a ramp over `n . l + shift` from `toony - 1` to `1 - toony`) that is the shift and toony below.
            // The third shadow, the masks and the environment strength are not modelled.
            t.shade_color = mul(base_rgb, p.rgb("_ShadowColor", [0.82, 0.76, 0.85, 1.0]));
            t.shade_tex = self.unity_slot(x, "_ShadowColorTex", srgb).or(main);
            let second = [0.68, 0.66, 0.79, 1.0];
            t.shade = Some(Shade {
                strength: p.f("_ShadowStrength", 1.0),
                main_strength: p.f("_ShadowMainStrength", 0.0),
                second_color: p.rgb("_Shadow2ndColor", second),
                second_strength: p.color("_Shadow2ndColor", second)[3],
                second_border: p.f("_Shadow2ndBorder", 0.15),
                second_blur: p.f("_Shadow2ndBlur", 0.1),
                border_color: p.rgb("_ShadowBorderColor", [1.0, 0.1, 0.0, 1.0]),
                border_range: p.f("_ShadowBorderRange", 0.08),
            });
            let (border, blur) = (p.f("_ShadowBorder", 0.5), p.f("_ShadowBlur", 0.1));
            let lo = (border - blur * 0.5).clamp(0.0, 1.0);
            let hi = (border + blur * 0.5).clamp(0.0, 1.0);
            t.shade_shift = 1.0 - lo - hi;
            t.shade_toony = 1.0 - (hi - lo);
        } else {
            t.shade_color = base_rgb;
        }
        if p.on("_UseRim") {
            // The light direction terms, the colour texture and the normal strength are not modelled.
            t.rim = Some(Rim {
                color: scale(
                    p.rgb("_RimColor", [0.66, 0.5, 0.48, 1.0]),
                    p.color("_RimColor", WHITE)[3],
                ),
                power: p.f("_RimFresnelPower", 3.0),
                border: p.f("_RimBorder", 0.5),
                blur: p.f("_RimBlur", 0.65),
                shadow_mask: p.f("_RimShadowMask", 0.5),
                main_strength: p.f("_RimMainStrength", 0.0),
            });
        }
        if p.on("_UseRimShade") {
            // The mask and the normal strength are not modelled.
            let grey = [0.5, 0.5, 0.5, 1.0];
            t.rim_shade = Some(RimShade {
                color: p.rgb("_RimShadeColor", grey),
                strength: p.color("_RimShadeColor", grey)[3],
                power: p.f("_RimShadeFresnelPower", 1.0),
                border: p.f("_RimShadeBorder", 0.5),
                blur: p.f("_RimShadeBlur", 1.0),
            });
        }
        if p.on("_UseMatCap") {
            let tex = self.unity_slot(x, "_MatCapTex", srgb);
            let strength = if tex.is_some() { p.f("_MatCapBlend", 1.0) } else { 0.0 };
            // Normal 0, add 1, screen 2, multiply 3; normal and screen have no counterpart and add.
            let blend = if p.f("_MatCapBlendMode", 1.0) as i32 == 3 {
                MatcapBlend::Multiply
            } else {
                MatcapBlend::Add
            };
            let tint = p.color("_MatCapColor", WHITE);
            let mask_tex = self.unity_slot(x, "_MatCapBlendMask", ColorSpace::Linear);
            t.matcaps.push(Matcap {
                tex,
                strength: strength * tint[3],
                blend,
                color: [tint[0], tint[1], tint[2]],
                mask_tex,
                emission: 0.0,
            });
        }
        if p.on("_UseEmission") {
            let tex = self.liltoon_emission_tex(x);
            let blend = p.f("_EmissionBlend", 1.0);
            let mut e = Emitted {
                color: p.hdr_rgb("_EmissionColor", WHITE),
                weight: p.color("_EmissionColor", WHITE)[3],
                alpha: true,
                tint: [blend; 3],
            };
            if p.on("_EmissionUseGrad") {
                // The gradient is sampled at speed times time; without time in our runtime, at its start (where
                // Unity's reference renders sample it too).
                if let Some(g) = self.unity_texel_at_zero(x, "_EmissionGradTex") {
                    e.tint = scale(g, blend);
                }
            }
            // Normal 0, add 1, screen 2, multiply 3 (`lilBlendColor`); ours adds.
            let mode = p.f("_EmissionBlendMode", 1.0) as i32;
            if mode != 1 && blend != 0.0 {
                self.warnings.push(format!(
                    "X_toon_material: lilToon _EmissionBlendMode {mode} has no counterpart; the emission adds"
                ));
            }
            self.emits = Some(e);
            t.emission = Some(Emission {
                color: e.shown(),
                tex,
                main_strength: p.f("_EmissionMainStrength", 0.0),
            });
        }
        if outline {
            // `lilGetOutlineWidth`: centimetres times the mask's R channel, on the main texture's tiling
            // (`lil_common_vert.hlsl`; the mask's own is `[NoScaleOffset]`).
            let width_tex = self
                .unity_slot(x, "_OutlineWidthMask", ColorSpace::Linear)
                .map(|s| TextureSlot {
                    scale_offset: main_st(x),
                    ..s
                });
            t.outline = Some(Outline {
                width: p.f("_OutlineWidth", 0.08) * 0.01,
                color: p.rgb("_OutlineColor", [0.6, 0.56, 0.73, 1.0]),
                width_tex: width_tex.map(|s| self.width_from_red(s)),
                // The outline colour times `_OutlineTex` (lilToon's `LIL_GET_OUTLINE_TEX`).
                tex: self.unity_slot(x, "_OutlineTex", srgb),
            });
        }
        t
    }

    /// UTS2: base and first shade colour and maps, the base step and feather, normal map, rim, matcap, emission and
    /// outline (width in millimetres).
    fn uts2(&mut self, x: &XToonMaterial, main: Option<TextureSlot>) -> Toon {
        let p = Props(x);
        let srgb = ColorSpace::Srgb;
        let base = p.color("_BaseColor", WHITE);
        let mut t = plain_toon(base, main);
        t.shade_color = p.rgb("_1st_ShadeColor", WHITE);
        t.shade_tex = self.unity_slot(x, "_1st_ShadeMap", srgb).or(main);
        // Fully shaded below `step - feather` in half-Lambert terms, fully lit above `step`
        // (`UCTS_DoubleShadeWithFeather.cginc`); MToon's shift and toony for that ramp, as lilToon's.
        let (step, feather) = (p.f("_BaseColor_Step", 0.5), p.f("_BaseShade_Feather", 0.0001));
        t.shade_shift = (1.0 + feather - 2.0 * step).clamp(-1.0, 1.0);
        t.shade_toony = (1.0 - feather).clamp(0.0, 1.0);
        // The second shade, below `_ShadeColor_Step` by its feather: lilToon's second shadow band with nothing else.
        let (step2, feather2) = (p.f("_ShadeColor_Step", 0.0), p.f("_1st2nd_Shades_Feather", 0.0001));
        t.shade = Some(Shade {
            strength: 1.0,
            main_strength: 0.0,
            second_color: p.rgb("_2nd_ShadeColor", WHITE),
            second_strength: 1.0,
            second_border: step2 - feather2 * 0.5,
            second_blur: feather2,
            border_color: [0.0; 3],
            border_range: 0.0,
        });
        let normal_tex = self.unity_slot(x, "_NormalMap", ColorSpace::Linear);
        t.normal = normal(normal_tex, p.f("_BumpScale", 1.0));
        if p.on("_RimLight") {
            t.rim = Some(rim(p.rgb("_RimLightColor", WHITE), 5.0));
        }
        if p.on("_MatCap") {
            let tex = self.unity_slot(x, "_MatCap_Sampler", srgb);
            let strength = if tex.is_some() { 1.0 } else { 0.0 };
            t.matcaps.push(matcap(tex, strength, MatcapBlend::Add));
        }
        let emission_tex = self.unity_slot(x, "_Emissive_Tex", srgb);
        t.emission = Some(emission(p.hdr_rgb("_Emissive_Color", BLACK), emission_tex));
        if x.keywords.iter().any(|k| k.starts_with("_OUTLINE_")) {
            let width_tex = self.unity_slot(x, "_Outline_Sampler", ColorSpace::Linear);
            // `UCTS_Outline.cginc`: millimetres times the sampler's R channel.
            let width_tex = width_tex.map(|s| self.width_from_red(s));
            let color = p.rgb("_Outline_Color", [0.5, 0.5, 0.5, 1.0]);
            t.outline = Some(outline(p.f("_Outline_Width", 0.0) * 0.001, color, width_tex));
        }
        t
    }
}
