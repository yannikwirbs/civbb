//! glTF materials and textures: metallic-roughness and unlit materials, texture slots and their images.

use std::io::Cursor;

use civbb_format::BlobId;
use civbb_format::material::{
    AlphaMode, ColorSpace, ImageFormat, Material, MaterialModel, Pbr, Texture, TextureSlot, Unlit,
};
use civbb_format::math::Vec3;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, RgbaImage};
use serde::Deserialize;
use serde_json::Value;

use super::Importer;

/// `KHR_texture_transform` of a texture reference.
#[derive(Clone, Copy, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct TextureTransform {
    offset: [f32; 2],
    rotation: f32,
    scale: [f32; 2],
    /// Replaces the reference's UV set.
    tex_coord: Option<u32>,
}

impl Default for TextureTransform {
    fn default() -> Self {
        Self {
            offset: [0.0; 2],
            rotation: 0.0,
            scale: [1.0; 2],
            tex_coord: None,
        }
    }
}

/// `_ShadeShift` and `_ShadeToony` of MToon 0.x as the model's shift and toony, MToon 1.0's. 0.x is lit from `shift` to
/// `lerp(1, shift, toony)`; 1.0 from `toony - 1 - shift` to `1 - toony - shift`.
pub(super) fn mtoon0_shade(shift: f32, toony: f32) -> [f32; 2] {
    let lit = 1.0 + (shift - 1.0) * toony;
    [-0.5 * (lit + shift), 1.0 - 0.5 * (lit - shift)]
}

/// Inverse of [`mtoon0_shade`].
pub(super) fn mtoon0_saved([shift, toony]: [f32; 2]) -> [f32; 2] {
    let (shade, lit) = (toony - 1.0 - shift, 1.0 - toony - shift);
    [shade, if shade == 1.0 { 0.0 } else { (1.0 - lit) / (1.0 - shade) }]
}

/// The most an image whose texels the importer reads may take decoded, as stored and as RGBA8: 4096 by 4096 texels
/// (ADR 0202). A PNG of a few kB can state a hundred times that.
const MAX_READ: u64 = 64 << 20;

/// Decodes a PNG or JPEG whose texels decide how a material is imported; one over [`MAX_READ`] is refused from its header.
pub(super) fn texels(bytes: &[u8], format: ImageFormat) -> Result<RgbaImage, String> {
    let format = match format {
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Ktx2 => return Err("KTX2 is not read at import".into()),
    };
    let decoder = image::ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let (width, height) = decoder.dimensions();
    if decoder.total_bytes().max(u64::from(width) * u64::from(height) * 4) > MAX_READ {
        return Err(format!("{width} x {height} texels are too many to read at import"));
    }
    let image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    Ok(image.into_rgba8())
}

/// An image's R channel as a grey PNG; `None` where G is the same.
fn red_as_grey(bytes: &[u8], format: ImageFormat) -> Result<Option<Vec<u8>>, String> {
    let image = texels(bytes, format)?;
    if image.pixels().all(|p| p[0] == p[1]) {
        return Ok(None);
    }
    let red: Vec<u8> = image.pixels().map(|p| p[0]).collect();
    png(&red, image.width(), image.height(), ExtendedColorType::L8).map(Some)
}

/// `texels` as a PNG.
pub(super) fn png(texels: &[u8], width: u32, height: u32, color: ExtendedColorType) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Best, FilterType::Adaptive)
        .write_image(texels, width, height, color)
        .map_err(|e| e.to_string())?;
    Ok(png)
}

impl Importer<'_> {
    /// Reports what a MToon 0.x material shows that the Toon model has no place for (`MToonCore.cginc`). `float` reads a
    /// property with its default, `color` one that is black by default, `has` tells whether a texture is set.
    pub(super) fn mtoon0_losses(
        &mut self,
        name: &str,
        float: impl Fn(&str, f32) -> f32,
        has: impl Fn(&str) -> bool,
        color: impl Fn(&str) -> Vec3,
    ) {
        let speeds = ["_UvAnimScrollX", "_UvAnimScrollY", "_UvAnimRotation"];
        let moving: Vec<&str> = speeds.into_iter().filter(|k| float(k, 0.0) != 0.0).collect();
        let mut lost = |what: &str| self.warnings.push(format!("material `{name}`: MToon {what} dropped"));
        if !moving.is_empty() {
            lost(&format!("UV animation ({})", moving.join(", ")));
        }
        if color("_RimColor") != [0.0; 3] {
            if has("_RimTexture") {
                lost("rim texture (_RimTexture)");
            }
            if float("_RimLift", 0.0) != 0.0 {
                lost("rim lift (_RimLift)");
            }
            if float("_RimLightingMix", 0.0) != 0.0 {
                lost("light on the rim (_RimLightingMix)");
            }
        }
        // The outline is drawn unlit: `_OutlineColorMode` 0, or a black one.
        let lit = float("_OutlineColorMode", 0.0) as i32 == 1 && float("_OutlineLightingMix", 1.0) != 0.0;
        let drawn = float("_OutlineWidthMode", 0.0) as i32 == 1 && float("_OutlineWidth", 0.0) != 0.0;
        if lit && drawn && color("_OutlineColor") != [0.0; 3] {
            lost("light on the outline (_OutlineLightingMix)");
        }
        if float("_LightColorAttenuation", 0.0) != 0.0 {
            lost("light colour attenuation (_LightColorAttenuation)");
        }
        // Every material has the shader's default, a tenth of the ambient light by direction: not worth a report.
        if float("_IndirectLightIntensity", 0.1) > 0.1 {
            lost("ambient light by direction (_IndirectLightIntensity)");
        }
        if has("_ShadingGradeTexture") && float("_ShadingGradeRate", 1.0) != 0.0 {
            lost("shading grade texture (_ShadingGradeTexture)");
        }
    }

    /// The slot of a texture whose R channel is the outline width (MToon 0.x, lilToon, UTS2), for the renderer, which reads G:
    /// the same texture where both are equal, else a grey copy of R.
    pub(super) fn width_from_red(&mut self, slot: TextureSlot) -> TextureSlot {
        let t = self.textures[slot.texture as usize].clone();
        let texture = match self.red_widths.get(&t.blob) {
            Some(i) => *i,
            None => {
                let i = match red_as_grey(&self.blobs[&t.blob], t.format) {
                    Ok(None) => slot.texture,
                    Ok(Some(png)) => self.add_png(t.name.clone(), t.color_space, png),
                    Err(e) => {
                        self.warnings.push(format!(
                            "outline width texture `{}`: {e}; its G channel is read",
                            t.name
                        ));
                        slot.texture
                    }
                };
                self.red_widths.insert(t.blob, i);
                i
            }
        };
        TextureSlot { texture, ..slot }
    }

    /// Adds a texture the importer made.
    pub(super) fn add_png(&mut self, name: String, color_space: ColorSpace, png: Vec<u8>) -> u32 {
        let blob = BlobId::of(&png);
        self.blobs.insert(blob, png);
        self.textures.push(Texture {
            name,
            format: ImageFormat::Png,
            color_space,
            blob,
        });
        self.textures.len() as u32 - 1
    }

    pub(super) fn material(&mut self, m: &gltf::Material) -> Material {
        let pbr = m.pbr_metallic_roughness();
        let alpha = match m.alpha_mode() {
            gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
            gltf::material::AlphaMode::Mask => AlphaMode::Mask {
                cutoff: m.alpha_cutoff().unwrap_or(0.5),
            },
            gltf::material::AlphaMode::Blend => AlphaMode::Blend { writes_depth: false },
        };
        let base_tex = pbr
            .base_color_texture()
            .and_then(|t| self.info_slot(&t, ColorSpace::Srgb));
        let model = if m.unlit() {
            MaterialModel::Unlit(Unlit {
                color: pbr.base_color_factor(),
                color_tex: base_tex,
            })
        } else {
            let (normal_tex, normal_scale) = self.normal_map(m);
            let (emissive, emissive_tex) = self.emission(m);
            MaterialModel::Pbr(Pbr {
                base_color: pbr.base_color_factor(),
                base_color_tex: base_tex,
                metallic: pbr.metallic_factor(),
                roughness: pbr.roughness_factor(),
                metallic_roughness_tex: pbr
                    .metallic_roughness_texture()
                    .and_then(|t| self.info_slot(&t, ColorSpace::Linear)),
                normal_tex,
                normal_scale,
                occlusion_tex: m.occlusion_texture().and_then(|t| {
                    let transform = t.extension_value("KHR_texture_transform");
                    self.json_slot(&t.texture(), t.tex_coord(), transform, ColorSpace::Linear)
                }),
                emissive,
                emissive_tex,
            })
        };
        Material {
            name: m.name().unwrap_or("material").into(),
            model,
            alpha,
            double_sided: m.double_sided(),
            order: 0,
        }
    }

    /// The normal map and its scale.
    pub(super) fn normal_map(&mut self, m: &gltf::Material) -> (Option<TextureSlot>, f32) {
        let Some(t) = m.normal_texture() else {
            return (None, 1.0);
        };
        let transform = t.extension_value("KHR_texture_transform");
        let slot = self.json_slot(&t.texture(), t.tex_coord(), transform, ColorSpace::Linear);
        (slot, t.scale())
    }

    /// The emission colour, with `KHR_materials_emissive_strength`, and its texture.
    pub(super) fn emission(&mut self, m: &gltf::Material) -> (Vec3, Option<TextureSlot>) {
        // Below infinity, which times 0 is NaN.
        let strength = m.emissive_strength().unwrap_or(1.0).clamp(0.0, f32::MAX);
        let tex = m.emissive_texture().and_then(|t| self.info_slot(&t, ColorSpace::Srgb));
        (m.emissive_factor().map(|x| x * strength), tex)
    }

    fn info_slot(&mut self, info: &gltf::texture::Info, space: ColorSpace) -> Option<TextureSlot> {
        let transform = info.texture_transform().map(|t| TextureTransform {
            offset: t.offset(),
            rotation: t.rotation(),
            scale: t.scale(),
            tex_coord: t.tex_coord(),
        });
        self.transformed_slot(&info.texture(), info.tex_coord(), transform, space)
    }

    /// A slot whose `KHR_texture_transform` the `gltf` crate leaves as JSON.
    pub(super) fn json_slot(
        &mut self,
        texture: &gltf::Texture,
        tex_coord: u32,
        transform: Option<&Value>,
        space: ColorSpace,
    ) -> Option<TextureSlot> {
        let transform = transform.and_then(|v| match TextureTransform::deserialize(v) {
            Ok(t) => Some(t),
            Err(e) => {
                self.warnings.push(format!("KHR_texture_transform: {e}; ignored"));
                None
            }
        });
        self.transformed_slot(texture, tex_coord, transform, space)
    }

    fn transformed_slot(
        &mut self,
        texture: &gltf::Texture,
        tex_coord: u32,
        transform: Option<TextureTransform>,
        space: ColorSpace,
    ) -> Option<TextureSlot> {
        let t = transform.unwrap_or_default();
        if t.rotation != 0.0 {
            self.warnings
                .push("KHR_texture_transform rotation is not supported; ignored".into());
        }
        let scale_offset = [t.scale[0], t.scale[1], t.offset[0], t.offset[1]];
        self.slot(texture, t.tex_coord.unwrap_or(tex_coord), Some(scale_offset), space)
    }

    pub(super) fn slot(
        &mut self,
        texture: &gltf::Texture,
        tex_coord: u32,
        scale_offset: Option<[f32; 4]>,
        space: ColorSpace,
    ) -> Option<TextureSlot> {
        if tex_coord > 1 {
            self.warnings.push(format!(
                "texture {}: TEXCOORD_{tex_coord} unsupported; slot dropped",
                texture.index()
            ));
            return None;
        }
        let image = texture.source().index();
        let key = (image, space == ColorSpace::Srgb);
        let index = match self.texture_map.get(&key) {
            Some(i) => *i,
            None => {
                let name = texture.name().unwrap_or("texture");
                let i = match self.image(image, name, space) {
                    Ok(i) => Some(i),
                    Err(e) => {
                        self.warnings.push(format!("image {image}: {e}; slot dropped"));
                        None
                    }
                };
                self.texture_map.insert(key, i);
                i
            }
        }?;
        Some(TextureSlot {
            texture: index,
            uv_set: tex_coord as u8,
            scale_offset: scale_offset.unwrap_or([1.0, 1.0, 0.0, 0.0]),
            scroll: [0.0; 2],
        })
    }

    /// An image's encoded bytes and format. Read from the JSON: the wrapper panics on malformed images.
    pub(super) fn image_bytes(&mut self, image: usize) -> Result<(Vec<u8>, ImageFormat), String> {
        let doc = self.doc;
        let json = &doc.as_json().images[image];
        let bytes = match (&json.buffer_view, &json.uri) {
            (Some(view), _) => {
                let view = doc.views().nth(view.value()).expect("validated index");
                let buffer = &self.buffers[view.buffer().index()];
                let end = view.offset().checked_add(view.length());
                end.and_then(|end| buffer.get(view.offset()..end))
                    .ok_or("bufferView out of bounds")?
                    .to_vec()
            }
            (None, Some(uri)) => self.load_uri(uri)?,
            (None, None) => return Err("no source".into()),
        };
        let format = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            ImageFormat::Png
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            ImageFormat::Jpeg
        } else {
            return Err("not PNG or JPEG".into());
        };
        Ok((bytes, format))
    }

    /// Stores an image's encoded bytes as a blob.
    fn image(&mut self, image: usize, name: &str, space: ColorSpace) -> Result<u32, String> {
        let (bytes, format) = self.image_bytes(image)?;
        let json = &self.doc.as_json().images[image];
        let blob = BlobId::of(&bytes);
        self.blobs.insert(blob, bytes);
        self.textures.push(Texture {
            name: json.name.clone().unwrap_or_else(|| name.into()),
            format,
            color_space: space,
            blob,
        });
        Ok(self.textures.len() as u32 - 1)
    }

    pub(super) fn primitive_material(&mut self, p: &gltf::Primitive) -> u32 {
        if let Some(i) = p.material().index() {
            return i as u32;
        }
        *self.default_material.get_or_insert_with(|| {
            self.materials.push(Material {
                name: "default".into(),
                model: MaterialModel::Pbr(Pbr {
                    base_color: [1.0; 4],
                    base_color_tex: None,
                    metallic: 1.0,
                    roughness: 1.0,
                    metallic_roughness_tex: None,
                    normal_tex: None,
                    normal_scale: 1.0,
                    occlusion_tex: None,
                    emissive: [0.0; 3],
                    emissive_tex: None,
                }),
                alpha: AlphaMode::Opaque,
                double_sided: false,
                order: 0,
            });
            self.materials.len() as u32 - 1
        })
    }
}
