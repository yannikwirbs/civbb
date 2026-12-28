//! lilToon materials as the Toon model: the features its shaders have on, and one emission texture made of its map and mask.

use civbb_anim::material::{to_linear, to_srgb};
use civbb_format::material::{
    Accents, Blink, ColorAdjust, ColorSpace, Emission, LightClamp, Matcap, MatcapBlend, Outline, Rim, RimShade, Shade,
    TextureSlot, Toon,
};
use civbb_format::math::Vec3;
use image::imageops::sample_bilinear;
use image::{ExtendedColorType, RgbaImage};

use super::super::Importer;
use super::super::material::png;
use super::super::unity_clip::Emitted;
use super::family::{LilVariant, lil_multi};
use super::{
    MAX_SCROLL, Props, WHITE, XToonMaterial, emission, main_st, matcap, mul, normal, plain_toon, scale, scroll_to_gltf,
    st_to_gltf,
};

/// A slot whose own tiling the shader applies to the tiled coordinates of the main texture (`LIL_SAMPLE_2D_ST` of `uvMain`).
fn over_main(x: &XToonMaterial, slot: TextureSlot) -> TextureSlot {
    let ([sx, sy, ox, oy], main) = (slot.scale_offset, main_st(x));
    let ([u, v], [own_u, own_v]) = (lil_scroll(x, "_MainTex_ScrollRotate"), slot.scroll);
    TextureSlot {
        scale_offset: [main[0] * sx, main[1] * sy, main[2] * sx + ox, main[3] * sy + oy],
        scroll: [u * sx + own_u, v * sy + own_v].map(|s| s.clamp(-MAX_SCROLL, MAX_SCROLL)),
        ..slot
    }
}

/// The scroll of a `*_ScrollRotate` vector `[x, y, angle, angular speed]`: lilToon adds `frac(xy * _Time.y)` to the tiled UV
/// (`lilCalcUV`). Turning is not modelled ([`Importer::liltoon_losses`]).
fn lil_scroll(x: &XToonMaterial, key: &str) -> [f32; 2] {
    let [u, v, ..] = x.colors.get(key).copied().unwrap_or_default();
    scroll_to_gltf(u, v)
}

/// `_EmissionBlink`, `[strength, type, speed, phase]` (`lilCalcBlink`).
fn lil_blink(x: &XToonMaterial) -> Option<Blink> {
    let [strength, kind, speed, phase] = x.colors.get("_EmissionBlink").copied().unwrap_or_default();
    (strength != 0.0).then_some(Blink {
        strength,
        hard: kind > 0.5,
        speed,
        phase,
    })
}

/// What lilToon's shadow takes in place of the lit colour, by the alpha of `_ShadowColorTex`.
#[derive(Clone)]
pub(in crate::gltf_import) enum Shadow {
    /// The texture as it is.
    Own,
    /// Nothing.
    Lit,
    /// This texture, made of both.
    Mixed(u32),
}

/// Whether the shadow textures are tables of the shadow by the lit colour (`lilSampleLUT`).
fn lut(x: &XToonMaterial) -> bool {
    Props(x).f("_ShadowColorType", 0.0) == 1.0
}

/// The linear values of sRGB bytes.
fn linear_bytes() -> [f32; 256] {
    std::array::from_fn(|i| to_linear(i as f32 / 255.0))
}

/// Texel `x`, `y` of `image` stretched to `w` by `h` texels.
fn stretched(image: &RgbaImage, w: u32, h: u32, x: u32, y: u32) -> [u8; 4] {
    if image.dimensions() == (w, h) {
        return image.get_pixel(x, y).0;
    }
    let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
    sample_bilinear(image, u, v).expect("inside the image").0
}

/// A lilToon Lite material as the full shader's that looks like it (`LIL_LITE` in `lil_common_frag.hlsl`): what Lite does not
/// read, which a material keeps from the full shader it used before, is off or neutral. The emission is not here.
fn lite_as_full(x: &XToonMaterial) -> XToonMaterial {
    let mut full = x.clone();
    let blend_mode = if Props(x).on("_MatCapMul") { 3.0 } else { 1.0 };
    for (name, value) in [
        ("_UseBumpMap", 0.0),
        ("_UseRimShade", 0.0),
        ("_ShadowStrength", 1.0),
        ("_ShadowMainStrength", 0.0),
        ("_MatCapBlend", 1.0),
        ("_MatCapBlendMode", blend_mode),
        ("_RimMainStrength", 0.0),
        ("_ShadowColorType", 0.0),
    ] {
        full.floats.insert(name.into(), value);
    }
    for (name, value) in [
        ("_ShadowColor", WHITE),
        ("_Shadow2ndColor", [0.0; 4]),
        ("_MatCapColor", WHITE),
    ] {
        full.colors.insert(name.into(), value);
    }
    if let Some(rim) = full.colors.get_mut("_RimColor") {
        rim[3] = 1.0;
    }
    full.colors.remove("_MainTexHSVG");
    full.textures.remove("_MatCapBlendMask");
    full
}

impl Importer<'_> {
    /// lilToon: main colour, normal map, first shadow, rim, both matcaps, emission and outline when enabled.
    pub(super) fn liltoon(
        &mut self,
        x: &XToonMaterial,
        main: Option<TextureSlot>,
        variant: Option<LilVariant>,
    ) -> Toon {
        let (outline, lite) = variant.map_or((false, false), |v| (v.outline, v.lite));
        let full = lite.then(|| lite_as_full(x));
        let x = full.as_ref().unwrap_or(x);
        let p = Props(x);
        let srgb = ColorSpace::Srgb;
        let scroll = lil_scroll(x, "_MainTex_ScrollRotate");
        let main = main.map(|s| TextureSlot { scroll, ..s });
        let base = p.color("_Color", WHITE);
        let mut t = plain_toon(base, main);
        let base_rgb = [base[0], base[1], base[2]];
        // One for both matcaps: the first one's, where it is used.
        let first_matcap = if p.on("_UseMatCap") {
            "_MatCapEnableLighting"
        } else {
            "_MatCap2ndEnableLighting"
        };
        t.light_clamp = Some(LightClamp {
            min: p.f("_LightMinLimit", 0.05),
            max: p.f("_LightMaxLimit", 1.0),
            // The rim, the matcap and the outline times the light (`lil_common_frag.hlsl`), Lite's rim always and its matcap never.
            accents: Accents {
                rim: if lite { 1.0 } else { p.f("_RimEnableLighting", 1.0) },
                matcap: if lite { 0.0 } else { p.f(first_matcap, 1.0) },
                outline: p.f("_OutlineEnableLighting", 1.0),
            },
        });
        // Tone correction: every variant but Lite applies it, the multi shader only with its keyword (`EFFECT_HUE_VARIATION`,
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
            t.normal = normal(tex.map(|s| over_main(x, s)), p.f("_BumpScale", 1.0));
        }
        if p.on("_UseShadow") {
            // Shadowed albedo is the albedo times the shadow colour, mixed in by strength; the shadow texture replaces
            // the main texture there when set. The ramp runs over half-Lambert `(n . l + 1) / 2` from
            // `_ShadowBorder - _ShadowBlur / 2` to `_ShadowBorder + _ShadowBlur / 2`, both clamped to 0 to 1; in MToon's
            // terms (a ramp over `n . l + shift` from `toony - 1` to `1 - toony`) that is the shift and toony below.
            // The third shadow (reported), the masks and the environment strength are not modelled.
            let toned = t.color_adjust.is_some();
            let shade_tex = self.liltoon_shadow_tex(x, base_rgb, toned);
            let shadow = p.rgb("_ShadowColor", [0.82, 0.76, 0.85, 1.0]);
            self.shades = shade_tex.is_none().then_some(shadow);
            // The shadow texture is the whole colour, without `_Color`.
            t.shade_color = if shade_tex.is_some() {
                shadow
            } else {
                mul(base_rgb, shadow)
            };
            t.shade_tex = shade_tex.or(main);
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
            self.shades = Some([1.0; 3]);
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
        for (use_key, key) in [("_UseMatCap", "_MatCap"), ("_UseMatCap2nd", "_MatCap2nd")] {
            let second = key == "_MatCap2nd";
            if !p.on(use_key) || second && lite {
                continue;
            }
            if second && t.matcaps.is_empty() {
                // Clips on the first one's strength must not find the second.
                t.matcaps.push(matcap(None, 0.0, MatcapBlend::Add));
            }
            let tex = self.unity_slot(x, &format!("{key}Tex"), srgb);
            let strength = if tex.is_some() {
                p.f(&format!("{key}Blend"), 1.0)
            } else {
                0.0
            };
            // Normal 0, add 1, screen 2, multiply 3; normal and screen have no counterpart and add.
            let blend = if p.f(&format!("{key}BlendMode"), 1.0) as i32 == 3 {
                MatcapBlend::Multiply
            } else {
                MatcapBlend::Add
            };
            let tint = p.color(&format!("{key}Color"), WHITE);
            let mask_tex = self.unity_slot(x, &format!("{key}BlendMask"), ColorSpace::Linear);
            t.matcaps.push(Matcap {
                strength: strength * tint[3],
                color: [tint[0], tint[1], tint[2]],
                mask_tex: mask_tex.map(|s| over_main(x, s)),
                ..matcap(tex, strength, blend)
            });
        }
        // Off and never switched on by a clip, it would only keep its textures.
        let emits = p.on("_UseEmission") || self.switches;
        let strength = if p.on("_UseEmission") { 1.0 } else { 0.0 };
        if lite && emits {
            // Lite adds the colour times the map, without their alpha, a blend, a mask texture or a gradient.
            let tex = self.uv_slot(x, "_EmissionMap", "_EmissionMap_UVMode", srgb);
            let scroll = lil_scroll(x, "_EmissionMap_ScrollRotate");
            let tex = tex.map(|s| TextureSlot { scroll, ..s });
            t.emission = Some(Emission {
                strength,
                blink: lil_blink(x),
                ..emission(p.hdr_rgb("_EmissionColor", WHITE), tex)
            });
        } else if emits {
            let tex = self.liltoon_emission_tex(x);
            let blend = p.f("_EmissionBlend", 1.0);
            let e = Emitted {
                color: p.hdr_rgb("_EmissionColor", WHITE),
                weight: p.color("_EmissionColor", WHITE)[3],
                alpha: true,
                tint: [blend; 3],
            };
            // `_EmissionGradTex` along its middle row at speed times time; white without one.
            let gradient = p
                .on("_EmissionUseGrad")
                .then(|| self.unity_slot(x, "_EmissionGradTex", srgb))
                .flatten()
                .map(|s| TextureSlot {
                    scale_offset: [0.0, 0.0, 0.0, 0.5],
                    scroll: [p.f("_EmissionGradSpeed", 1.0).clamp(-MAX_SCROLL, MAX_SCROLL), 0.0],
                    ..s
                });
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
                strength,
                main_strength: p.f("_EmissionMainStrength", 0.0),
                gradient,
                blink: lil_blink(x),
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
                tex: self.unity_slot(x, "_OutlineTex", srgb).map(|s| TextureSlot {
                    scroll: lil_scroll(x, "_OutlineTex_ScrollRotate"),
                    ..s
                }),
            });
        }
        t
    }

    /// Reports what a lilToon material shows that the Toon model has no place for.
    pub(super) fn liltoon_losses(&mut self, name: &str, x: &XToonMaterial, lite: bool) {
        let p = Props(x);
        let mut lost = |what: &str| self.warnings.push(format!("material `{name}`: lilToon {what} dropped"));
        // The multi shader has it by keyword (`lil_replace_keywords.hlsl`).
        let second =
            !lite && p.on("_UseEmission2nd") && (!lil_multi(x) || x.keywords.iter().any(|k| k == "GEOM_TYPE_BRANCH"));
        let [r, g, b, a] = p.color("_Emission2ndColor", WHITE);
        if second && p.f("_Emission2ndBlend", 1.0) * a != 0.0 && [r, g, b] != [0.0; 3] {
            lost("second emission (_UseEmission2nd)");
        }
        let has = |k: &str| x.textures.get(k).is_some_and(|t| t.index.is_some());
        // The model's second shade is the lit colour times a tint, Lite's a texture alone.
        if lite && p.on("_UseShadow") && has("_Shadow2ndColorTex") {
            lost("Lite's second shadow (_Shadow2ndColorTex)");
        }
        if !lite && p.on("_UseShadow") {
            let shown = |k: &str, default| p.color(k, default)[3] != 0.0;
            let (second, third) = (shown("_Shadow2ndColor", WHITE), shown("_Shadow3rdColor", [0.0; 4]));
            if lut(x) && (has("_ShadowColorTex") || second && has("_Shadow2ndColorTex")) {
                lost("shadow colours by a lookup table (_ShadowColorType)");
            } else if second && has("_Shadow2ndColorTex") {
                lost("second shadow's texture (_Shadow2ndColorTex)");
            }
            if third {
                lost("third shadow (_Shadow3rdColor)");
            }
        }
        let turns = [
            ("_MainTex_ScrollRotate", true),
            ("_OutlineTex_ScrollRotate", true),
            ("_EmissionMap_ScrollRotate", p.on("_UseEmission")),
            ("_EmissionBlendMask_ScrollRotate", !lite && p.on("_UseEmission")),
        ];
        let turned = |k| x.colors.get(k).is_some_and(|v| v[2] != 0.0 || v[3] != 0.0);
        if turns.iter().any(|&(k, read)| read && turned(k)) {
            lost("turning of textures (angle and speed in _ScrollRotate)");
        }
        // Lite masks the three by its channels.
        let masks = ["_UseMatCap", "_UseRim", "_UseEmission"].iter().any(|k| p.on(k));
        if lite && masks && has("_TriMask") {
            lost("Lite's mask of matcap, rim and emission (_TriMask)");
        }
    }

    /// lilToon's `_ShadowColorTex` as a shade texture; `None` where the shadow takes the lit colour. The shader mixes that in
    /// by one minus the texture's alpha (`lilGetShading`), the model does not: a texture of both is made then.
    fn liltoon_shadow_tex(&mut self, x: &XToonMaterial, color: Vec3, toned: bool) -> Option<TextureSlot> {
        // A table's texels are nowhere on the surface, so the shadow of the lit colour is nearer.
        if lut(x) {
            return None;
        }
        let set = |k: &str| x.textures.get(k).and_then(|t| t.index);
        let (tex, main) = (set("_ShadowColorTex")?, set("_MainTex"));
        let key = (tex, main, color.map(f32::to_bits));
        let made = match self.shadows.get(&key) {
            Some(made) => made.clone(),
            None => {
                let made = self.shadow(tex, main, color);
                self.shadows.insert(key, made.clone());
                made
            }
        };
        // On the main texture's tiling and scroll; its own is `[NoScaleOffset]`.
        let (scale_offset, scroll) = (main_st(x), lil_scroll(x, "_MainTex_ScrollRotate"));
        match made {
            Ok(Shadow::Lit) => return None,
            Ok(Shadow::Mixed(texture)) => {
                if toned {
                    self.warnings.push(
                        "X_toon_material: the lit colour that _ShadowColorTex's alpha lets through is without tone \
                         correction (_MainTexHSVG)"
                            .into(),
                    );
                }
                return Some(TextureSlot {
                    texture,
                    uv_set: 0,
                    scale_offset,
                    scroll,
                });
            }
            Ok(Shadow::Own) => {}
            Err(e) => self
                .warnings
                .push(format!("X_toon_material: the alpha of _ShadowColorTex dropped: {e}")),
        }
        let slot = self.unity_slot(x, "_ShadowColorTex", ColorSpace::Srgb)?;
        Some(TextureSlot {
            scale_offset,
            scroll,
            ..slot
        })
    }

    /// `main` (white without one) times `color`, turned towards `tex` by its alpha in linear light, in the size of the larger, or
    /// one texel where they are all alike.
    fn shadow(&mut self, tex: u32, main: Option<u32>, color: Vec3) -> Result<Shadow, String> {
        let over = self.unity_texels(tex)?;
        if over.pixels().all(|p| p[3] == 255) {
            return Ok(Shadow::Own);
        }
        if over.pixels().all(|p| p[3] == 0) {
            return Ok(Shadow::Lit);
        }
        let main = main.map(|m| self.unity_texels(m)).transpose()?;
        let main = main.unwrap_or_else(|| RgbaImage::from_pixel(1, 1, image::Rgba([255; 4])));
        let area = |i: &RgbaImage| u64::from(i.width()) * u64::from(i.height());
        let (mut w, mut h) = if area(&main) > area(&over) { &main } else { &over }.dimensions();
        let linear = linear_bytes();
        let mut out = Vec::with_capacity(w as usize * h as usize * 3);
        for y in 0..h {
            for x in 0..w {
                let (m, s) = (stretched(&main, w, h, x, y), stretched(&over, w, h, x, y));
                let a = f32::from(s[3]) / 255.0;
                out.extend([0, 1, 2].map(|c| {
                    let lit = linear[usize::from(m[c])] * color[c];
                    (to_srgb(lit + (linear[usize::from(s[c])] - lit) * a) * 255.0).round() as u8
                }));
            }
        }
        if out.chunks(3).all(|t| t == &out[..3]) {
            out.truncate(3);
            (w, h) = (1, 1);
        }
        let png = png(&out, w, h, ExtendedColorType::Rgb8)?;
        let name = self.doc.textures().nth(tex as usize).and_then(|t| t.source().name());
        let name = name.unwrap_or("shadow").to_owned();
        Ok(Shadow::Mixed(self.add_png(name, ColorSpace::Srgb, png)))
    }

    /// lilToon's emission map under its blend mask. The shader multiplies the two, alpha included, which scales the blend
    /// (`lilEmission`), and the model has one texture, without alpha, for both. A mask that cannot be multiplied in is
    /// reported, and so are map and mask that scroll apart: the texture of both then stays still.
    fn liltoon_emission_tex(&mut self, x: &XToonMaterial) -> Option<TextureSlot> {
        let set = |k: &str| x.textures.get(k).and_then(|t| Some((t.index?, t.scale_offset)));
        let map = set("_EmissionMap");
        let map_scroll = lil_scroll(x, "_EmissionMap_ScrollRotate");
        // The multi shader reads the mask by keyword (`lil_replace_keywords.hlsl`).
        let read = !lil_multi(x) || x.keywords.iter().any(|k| k == "_SUNDISK_SIMPLE");
        if let Some((mask, tiling)) = set("_EmissionBlendMask").filter(|_| read) {
            // The mask is on the first UV set whatever the map is on.
            let apart = map.is_some_and(|m| m.1 != tiling || Props(x).on("_EmissionMap_UVMode"));
            let masked = if apart {
                Err("other texture coordinates than _EmissionMap's".into())
            } else {
                self.masked(map.map(|m| m.0), Some(mask))
            };
            match masked {
                Ok(Some(texture)) => {
                    // `LIL_FEATURE_ANIMATE_EMISSION_MASK_UV`: always in the multi shader, elsewhere on until the upload
                    // removes what no material uses; without it the mask is sampled over `uvMain`.
                    let scroll = x.colors.get("_EmissionBlendMask_ScrollRotate");
                    let animated = lil_multi(x) || scroll.is_some_and(|s| *s != [0.0; 4]);
                    if !animated && main_st(x) != [1.0, 1.0, 0.0, 0.0] {
                        self.warnings.push(
                            "X_toon_material: _EmissionBlendMask is read without _MainTex_ST, as in the Editor; an \
                             uploaded lilToon may tile it by both"
                                .into(),
                        );
                    }
                    let mask_scroll = lil_scroll(x, "_EmissionBlendMask_ScrollRotate");
                    let scroll = if map.is_none() || map_scroll == mask_scroll {
                        mask_scroll
                    } else {
                        self.warnings.push(
                            "X_toon_material: _EmissionMap and _EmissionBlendMask scroll apart; the emission stays still"
                                .into(),
                        );
                        [0.0; 2]
                    };
                    return Some(TextureSlot {
                        texture,
                        uv_set: 0,
                        scale_offset: st_to_gltf(tiling),
                        scroll,
                    });
                }
                Ok(None) => {}
                Err(e) => self
                    .warnings
                    .push(format!("X_toon_material: _EmissionBlendMask dropped: {e}")),
            }
        }
        let slot = self.uv_slot(x, "_EmissionMap", "_EmissionMap_UVMode", ColorSpace::Srgb)?;
        let slot = TextureSlot {
            scroll: map_scroll,
            ..slot
        };
        match self.masked(map.map(|m| m.0), None) {
            Ok(Some(texture)) => Some(TextureSlot { texture, ..slot }),
            Ok(None) => Some(slot),
            Err(e) => {
                self.warnings
                    .push(format!("X_toon_material: the alpha of _EmissionMap dropped: {e}"));
                Some(slot)
            }
        }
    }

    /// A texture of `map` times `mask` (each white without one), both with their alpha, in linear light and in the size of the
    /// larger; `None` where that is `map` as it is. Made once for each pair.
    fn masked(&mut self, map: Option<u32>, mask: Option<u32>) -> Result<Option<u32>, String> {
        if let Some(done) = self.masked.get(&(map, mask)) {
            return done.clone();
        }
        let done = self.multiplied(map, mask).map(|png| {
            let name = || self.doc.textures().nth(mask.or(map)? as usize)?.source().name();
            let name = name().unwrap_or("emission").to_owned();
            png.map(|png| self.add_png(name, ColorSpace::Srgb, png))
        });
        self.masked.insert((map, mask), done.clone());
        done
    }

    fn multiplied(&mut self, map: Option<u32>, mask: Option<u32>) -> Result<Option<Vec<u8>>, String> {
        let mut texels = |t: Option<u32>| t.map(|t| self.unity_texels(t)).transpose();
        let mask = texels(mask)?.filter(|m| m.pixels().any(|p| p.0 != [255; 4]));
        let map = texels(map)?;
        let area = |i: &RgbaImage| u64::from(i.width()) * u64::from(i.height());
        let (large, small) = match (map, mask) {
            (None, None) => return Ok(None),
            (Some(map), None) if map.pixels().all(|p| p[3] == 255) => return Ok(None),
            (Some(one), None) | (None, Some(one)) => (one, None),
            (Some(map), Some(mask)) if area(&map) < area(&mask) => (mask, Some(map)),
            (Some(map), Some(mask)) => (map, Some(mask)),
        };
        let (w, h) = large.dimensions();
        let at = |x: u32, y: u32| match &small {
            None => [255; 4],
            Some(s) => stretched(s, w, h, x, y),
        };
        let linear = linear_bytes();
        let mut out = Vec::with_capacity(large.len() / 4 * 3);
        for (x, y, a) in large.enumerate_pixels() {
            let b = at(x, y);
            let alpha = f32::from(a[3]) * f32::from(b[3]) / (255.0 * 255.0);
            let lit = |c: usize| to_srgb(linear[usize::from(a[c])] * linear[usize::from(b[c])] * alpha);
            out.extend([0, 1, 2].map(|c| (lit(c) * 255.0).round() as u8));
        }
        png(&out, w, h, ExtendedColorType::Rgb8).map(Some)
    }
}
