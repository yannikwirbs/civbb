//! VRM MToon materials (0.x `materialProperties`, 1.0 `VRMC_materials_mtoon`) to the Toon model.

use civbb_format::material::{
    AlphaMode, ColorSpace, Emission, Matcap, MatcapBlend, Material, MaterialModel, Normal, Outline, Rim, TextureSlot,
    Toon,
};
use serde_json::Value;

use super::{arr, index, num};
use crate::gltf_import::Importer;
use crate::gltf_import::material::mtoon0_shade;
use crate::gltf_import::unity_material::st_to_gltf;

impl Importer<'_> {
    /// A 1.0 texture reference (glTF's `textureInfo`) or a 0.x texture index as a slot.
    fn mtoon_slot(&mut self, v: &Value, space: ColorSpace) -> Option<TextureSlot> {
        let doc = self.doc;
        let i = index(if v.is_object() { &v["index"] } else { v })?;
        let Some(texture) = doc.textures().nth(i) else {
            self.warnings
                .push(format!("MToon texture {i} does not exist; slot dropped"));
            return None;
        };
        let tex_coord = index(&v["texCoord"]).unwrap_or(0) as u32;
        self.json_slot(
            &texture,
            tex_coord,
            v.pointer("/extensions/KHR_texture_transform"),
            space,
        )
    }

    /// Replaces MToon materials with the Toon model; other materials keep their glTF import.
    pub(super) fn mtoon(&mut self, root: &Value, v1: bool) {
        let doc = self.doc;
        for (i, m) in doc.materials().enumerate() {
            let toon = if v1 {
                match m.extension_value("VRMC_materials_mtoon") {
                    Some(x) => self.mtoon_v1(i, &m, x),
                    None => continue,
                }
            } else {
                let p = &root["materialProperties"][i];
                if p["shader"].as_str() != Some("VRM/MToon") {
                    continue;
                }
                self.mtoon_v0(i, p)
            };
            self.materials[i] = toon;
        }
    }

    fn mtoon_v1(&mut self, i: usize, m: &gltf::Material, x: &Value) -> Material {
        let base = self.materials[i].clone();
        let (base_color, base_color_tex) = match &base.model {
            MaterialModel::Pbr(p) => (p.base_color, p.base_color_tex),
            MaterialModel::Unlit(u) => (u.color, u.color_tex),
            MaterialModel::Toon(t) => (t.base_color, t.base_color_tex),
        };
        // From the file: UniVRM marks MToon materials `KHR_materials_unlit` as well, for viewers without MToon.
        let (normal_tex, normal_scale) = self.normal_map(m);
        let (emissive, emissive_tex) = self.emission(m);
        let matcap_tex = self.mtoon_slot(&x["matcapTexture"], ColorSpace::Srgb);
        let outline_width = match x["outlineWidthMode"].as_str() {
            Some("worldCoordinates") => num(&x["outlineWidthFactor"], 0.0),
            Some("screenCoordinates") => {
                self.warnings
                    .push(format!("material {i}: screen-space MToon outline dropped"));
                0.0
            }
            _ => 0.0,
        };
        let uv_anim = [
            "uvAnimationScrollXSpeedFactor",
            "uvAnimationScrollYSpeedFactor",
            "uvAnimationRotationSpeedFactor",
        ];
        if uv_anim.iter().any(|k| num(&x[*k], 0.0) != 0.0) {
            self.warnings.push(format!("material {i}: MToon UV animation dropped"));
        }
        let offset = x["renderQueueOffsetNumber"].as_i64().unwrap_or(0).clamp(-9, 9) as i32;
        let shade_tex = self.mtoon_slot(&x["shadeMultiplyTexture"], ColorSpace::Srgb);
        let outline_width_tex = self.mtoon_slot(&x["outlineWidthMultiplyTexture"], ColorSpace::Linear);
        let matcap_color = arr(&x["matcapFactor"], [1.0; 3]);
        let matcap_shown = matcap_tex.is_some() && matcap_color != [0.0; 3];
        self.mtoon1_losses(&base.name, x, matcap_shown, outline_width != 0.0);
        Material {
            model: MaterialModel::Toon(Toon {
                base_color,
                base_color_tex,
                shade_color: arr(&x["shadeColorFactor"], [0.0; 3]),
                shade_tex,
                shade_shift: num(&x["shadingShiftFactor"], 0.0),
                shade_toony: num(&x["shadingToonyFactor"], 0.9),
                light_clamp: None,
                normal: normal_tex.map(|tex| Normal {
                    tex,
                    scale: normal_scale,
                }),
                emission: Some(Emission {
                    color: emissive,
                    tex: emissive_tex,
                    strength: 1.0,
                    main_strength: 0.0,
                    gradient: None,
                    blink: None,
                }),
                matcaps: matcap_tex.map(|tex| matcap(tex, matcap_color)).into_iter().collect(),
                rim: Some(rim(
                    arr(&x["parametricRimColorFactor"], [0.0; 3]),
                    num(&x["parametricRimFresnelPowerFactor"], 5.0),
                )),
                rim_shade: None,
                shade: None,
                color_adjust: None,
                outline: Some(Outline {
                    width: outline_width,
                    color: arr(&x["outlineColorFactor"], [0.0; 3]),
                    width_tex: outline_width_tex,
                    tex: None,
                }),
            }),
            alpha: match base.alpha {
                AlphaMode::Blend { .. } => AlphaMode::Blend {
                    writes_depth: x["transparentWithZWrite"] == true,
                },
                other => other,
            },
            order: base.order + offset,
            ..base
        }
    }

    /// Reports what a MToon 1.0 material shows that the Toon model has no place for
    /// (`vrmc_materials_mtoon_lighting_mtoon.hlsl`; defaults from the extension's specification).
    fn mtoon1_losses(&mut self, name: &str, x: &Value, matcap: bool, outline: bool) {
        let mut lost = |what: &str| self.warnings.push(format!("material `{name}`: MToon {what} dropped"));
        let coloured = |key: &str| arr(&x[key], [0.0; 3]) != [0.0; 3];
        let shift = &x["shadingShiftTexture"];
        if index(&shift["index"]).is_some() && num(&shift["scale"], 1.0) != 0.0 {
            lost("shading shift texture (shadingShiftTexture)");
        }
        let rim = coloured("parametricRimColorFactor");
        // The matcap is part of the rim in 1.0.
        if (rim || matcap) && index(&x["rimMultiplyTexture"]["index"]).is_some() {
            lost("rim texture (rimMultiplyTexture)");
        }
        if rim && num(&x["parametricRimLiftFactor"], 0.0) != 0.0 {
            lost("rim lift (parametricRimLiftFactor)");
        }
        if (rim || matcap) && num(&x["rimLightingMixFactor"], 1.0) != 0.0 {
            lost("light on the rim and matcap (rimLightingMixFactor)");
        }
        if outline && coloured("outlineColorFactor") && num(&x["outlineLightingMixFactor"], 1.0) != 0.0 {
            lost("light on the outline (outlineLightingMixFactor)");
        }
        // The default leaves a tenth of the ambient light by direction, as 0.x does: not worth a report.
        if num(&x["giEqualizationFactor"], 0.9) < 0.9 {
            lost("ambient light by direction (giEqualizationFactor)");
        }
    }

    fn mtoon_v0(&mut self, i: usize, p: &Value) -> Material {
        let (f, v, t) = (&p["floatProperties"], &p["vectorProperties"], &p["textureProperties"]);
        // UniVRM 0.x stores texture tiling as [offset x, offset y, scale x, scale y], V up. The shader reads only the main
        // texture's, for every texture but the matcap (`MToonCore.cginc`).
        let main = arr(&v["_MainTex"], [0.0, 0.0, 1.0, 1.0]);
        let scale_offset = st_to_gltf([main[2], main[3], main[0], main[1]]);
        let mut slot = |key: &str, space| {
            let slot = self.mtoon_slot(&t[key], space)?;
            Some(TextureSlot { scale_offset, ..slot })
        };
        let base_color_tex = slot("_MainTex", ColorSpace::Srgb);
        let normal_tex = slot("_BumpMap", ColorSpace::Linear);
        let shade_tex = slot("_ShadeTexture", ColorSpace::Srgb);
        let emissive_tex = slot("_EmissionMap", ColorSpace::Srgb);
        // UniVRM reads and writes every texture of 0.x but the normal map as sRGB (`VRMMToonTextureImporter`, v0.131.5).
        let mut outline_width_tex = slot("_OutlineWidthTexture", ColorSpace::Srgb);
        let matcap_tex = self.mtoon_slot(&t["_SphereAdd"], ColorSpace::Srgb);
        let outline_width = match num(&f["_OutlineWidthMode"], 0.0) as i32 {
            // MToon 0.x world outline width is in centimetres.
            1 => num(&f["_OutlineWidth"], 0.0) * 0.01,
            2 => {
                self.warnings
                    .push(format!("material {i}: screen-space MToon outline dropped"));
                0.0
            }
            _ => 0.0,
        };
        if outline_width != 0.0 {
            outline_width_tex = outline_width_tex.map(|s| self.width_from_red(s));
        }
        let alpha = match num(&f["_BlendMode"], 0.0) as i32 {
            1 => AlphaMode::Mask {
                cutoff: num(&f["_Cutoff"], 0.5),
            },
            mode @ (2 | 3) => AlphaMode::Blend {
                writes_depth: mode == 3,
            },
            _ => AlphaMode::Opaque,
        };
        let color = |key: &str, default: [f32; 4]| srgb(arr(&v[key], default));
        let rgb = |c: [f32; 4]| [c[0], c[1], c[2]];
        // `[HDR]` in the shader since the first version with a rim (MToon 2.0): saved linear, like the emission. UniVRM's
        // migration to 1.0 converts the rim from sRGB all the same.
        let hdr = |key: &str| rgb(arr(&v[key], [0.0, 0.0, 0.0, 1.0]));
        let name = self.materials[i].name.clone();
        let has = |k: &str| index(&t[k]).is_some();
        self.mtoon0_losses(&name, |k, d| num(&f[k], d), has, hdr);
        let [shade_shift, shade_toony] = mtoon0_shade(num(&f["_ShadeShift"], 0.0), num(&f["_ShadeToony"], 0.9));
        Material {
            name,
            model: MaterialModel::Toon(Toon {
                base_color: color("_Color", [1.0; 4]),
                base_color_tex,
                shade_color: rgb(color("_ShadeColor", [0.97, 0.81, 0.86, 1.0])),
                shade_tex,
                shade_shift,
                shade_toony,
                light_clamp: None,
                normal: normal_tex.map(|tex| Normal {
                    tex,
                    scale: num(&f["_BumpScale"], 1.0),
                }),
                emission: Some(Emission {
                    color: hdr("_EmissionColor"),
                    tex: emissive_tex,
                    strength: 1.0,
                    main_strength: 0.0,
                    gradient: None,
                    blink: None,
                }),
                matcaps: matcap_tex.map(|tex| matcap(tex, [1.0; 3])).into_iter().collect(),
                rim: Some(rim(hdr("_RimColor"), num(&f["_RimFresnelPower"], 1.0))),
                rim_shade: None,
                shade: None,
                color_adjust: None,
                outline: Some(Outline {
                    width: outline_width,
                    color: rgb(color("_OutlineColor", [0.0, 0.0, 0.0, 1.0])),
                    width_tex: outline_width_tex,
                    tex: None,
                }),
            }),
            alpha,
            double_sided: num(&f["_CullMode"], 2.0) as i32 == 0,
            // The render queue, as an offset within the pass (ADR 0090).
            order: p["renderQueue"]
                .as_i64()
                .map_or(0, |q| q.clamp(0, 5000) as i32 - alpha.queue_base()),
        }
    }
}

/// MToon's added matcap.
fn matcap(tex: TextureSlot, color: [f32; 3]) -> Matcap {
    Matcap {
        tex: Some(tex),
        strength: 1.0,
        blend: MatcapBlend::Add,
        color,
        mask_tex: None,
        emission: 0.0,
    }
}

/// MToon's parametric rim: a plain fresnel rim.
fn rim(color: [f32; 3], power: f32) -> Rim {
    Rim {
        color,
        power,
        border: 0.5,
        blur: 1.0,
        shadow_mask: 0.0,
        main_strength: 0.0,
    }
}

/// sRGB colour to linear; alpha stays as is.
fn srgb(c: [f32; 4]) -> [f32; 4] {
    let f = |x: f32| {
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    [f(c[0]), f(c[1]), f(c[2]), c[3]]
}
