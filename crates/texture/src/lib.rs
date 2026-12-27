//! Texture blobs decoded for the renderer with bounded sizes: PNG and JPEG to RGBA8, Basis Universal KTX2 to BC7. The hub
//! decodes the same way before it signs a package (ADR 0210).

use std::io::Cursor;

use civbb_format::Document;
use civbb_format::material::{ImageFormat, Texture};

/// Largest texture side that is decoded.
pub const MAX_TEXTURE_SIDE: u32 = 8192;

/// Most bytes one avatar's textures may decode to together; the client leaves out those past it, the hub refuses the package. A package of a few megabytes could
/// otherwise claim 128 GiB (512 textures of the largest size). Real avatars take up to 1 GiB, uncompressed.
pub const MAX_TEXTURE_BYTES: usize = 2 << 30;

/// A decoded texture image.
#[derive(Clone)]
pub struct TextureImage {
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// Its texels.
    pub texels: Texels,
}

impl TextureImage {
    /// Size of its texels in memory.
    pub fn bytes(&self) -> usize {
        match &self.texels {
            Texels::Rgba8(texels) => texels.len(),
            Texels::Bc7(levels) => levels.iter().map(Vec::len).sum(),
        }
    }
}

/// Texels as the renderer uploads them.
#[derive(Clone)]
pub enum Texels {
    /// RGBA8; mips are made on upload.
    Rgba8(Vec<u8>),
    /// BC7 blocks of every mip level, full size first (ADR 0029).
    Bc7(Vec<Vec<u8>>),
}

/// Decodes the avatar's texture blobs with bounded sizes: PNG and JPEG to RGBA8, KTX2 transcoded to BC7; `blob`
/// returns a blob's bytes. Textures that are missing, too large, broken or past [`MAX_TEXTURE_BYTES`] are `None` and
/// draw untextured.
pub fn decode_textures<'b>(
    avatar: &Document,
    blob: impl Fn(civbb_format::BlobId) -> Option<&'b [u8]>,
) -> Vec<Option<TextureImage>> {
    decode_within(avatar, blob, MAX_TEXTURE_BYTES)
}

/// [`decode_textures`] into at most `budget` bytes.
fn decode_within<'b>(
    avatar: &Document,
    blob: impl Fn(civbb_format::BlobId) -> Option<&'b [u8]>,
    budget: usize,
) -> Vec<Option<TextureImage>> {
    (avatar.textures.iter())
        .zip(plan_within(avatar, blob, budget))
        .map(|(t, bytes)| decode_planned(t, bytes?))
        .collect()
}

/// Which of the avatar's textures [`decode_textures`] decodes, and from which bytes, told from their headers: for who
/// decodes them in another order or several at once. In the document's order; after the first that does not fit into
/// [`MAX_TEXTURE_BYTES`] there is none.
pub fn plan<'b>(avatar: &Document, blob: impl Fn(civbb_format::BlobId) -> Option<&'b [u8]>) -> Vec<Option<&'b [u8]>> {
    plan_within(avatar, blob, MAX_TEXTURE_BYTES)
}

fn plan_within<'b>(
    avatar: &Document,
    blob: impl Fn(civbb_format::BlobId) -> Option<&'b [u8]>,
    mut budget: usize,
) -> Vec<Option<&'b [u8]>> {
    avatar
        .textures
        .iter()
        .map(|t| {
            let bytes = blob(t.blob)?;
            let size = decoded_size(t, bytes).map_err(|e| left_out(t, &e)).ok()?;
            let Some(left) = budget.checked_sub(size) else {
                left_out(t, "the avatar's textures are too large");
                budget = 0;
                return None;
            };
            budget = left;
            Some(bytes)
        })
        .collect()
}

fn left_out(t: &Texture, why: &str) {
    eprintln!("texture {:?} left out: {why}", t.name);
}

/// [`decode`] for a texture of a [`plan`]: a broken one is `None`, with a line saying why.
pub fn decode_planned(t: &Texture, bytes: &[u8]) -> Option<TextureImage> {
    decode(t, bytes).map_err(|e| left_out(t, &e)).ok()
}

/// The [`TextureImage::bytes`] that [`decode`] would give, from the header alone.
pub fn decoded_size(t: &Texture, bytes: &[u8]) -> Result<usize, String> {
    if t.format == ImageFormat::Ktx2 {
        return Ok(Ktx2::read(bytes)?.level_bytes().sum());
    }
    let (width, height) = reader(t.format, bytes).into_dimensions().map_err(|e| e.to_string())?;
    if width > MAX_TEXTURE_SIDE || height > MAX_TEXTURE_SIDE {
        return Err(format!("size {width}x{height}"));
    }
    Ok(width as usize * height as usize * 4)
}

/// A PNG, or else a JPEG, with the limits that bound it.
fn reader(format: ImageFormat, bytes: &[u8]) -> image::ImageReader<Cursor<&[u8]>> {
    let format = match format {
        ImageFormat::Png => image::ImageFormat::Png,
        _ => image::ImageFormat::Jpeg,
    };
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_TEXTURE_SIDE);
    limits.max_image_height = Some(MAX_TEXTURE_SIDE);
    reader.limits(limits);
    reader
}

/// One texture blob decoded, or why it cannot be.
pub fn decode(t: &Texture, bytes: &[u8]) -> Result<TextureImage, String> {
    if t.format == ImageFormat::Ktx2 {
        return transcode_ktx2(bytes);
    }
    let rgba = reader(t.format, bytes)
        .decode()
        .map_err(|e| e.to_string())?
        .into_rgba8();
    Ok(TextureImage {
        width: rgba.width(),
        height: rgba.height(),
        texels: Texels::Rgba8(rgba.into_raw()),
    })
}

/// What a KTX2 texture's header says of it: a single 2D image of bounded size with a full or partial mip chain.
#[derive(Clone, Copy, Debug)]
pub struct Ktx2 {
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// Its mip levels.
    pub levels: u32,
}

impl Ktx2 {
    /// Bytes of each level as BC7, full size first.
    pub fn level_bytes(self) -> impl Iterator<Item = usize> {
        (0..self.levels).map(move |level| {
            let (w, h) = ((self.width >> level).max(1), (self.height >> level).max(1));
            w.div_ceil(4) as usize * h.div_ceil(4) as usize * 16
        })
    }

    /// Reads and checks the header and the level index; untrusted input.
    pub fn read(bytes: &[u8]) -> Result<Ktx2, String> {
        const MAGIC: &[u8] = b"\xabKTX 20\xbb\r\n\x1a\n";
        if !bytes.starts_with(MAGIC) {
            return Err("not KTX2".into());
        }
        // The level index first: `basisu` allocates a Zstandard level's stated uncompressed length unchecked.
        let u32_at = |at: usize| {
            bytes
                .get(at..at + 4)
                .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
        };
        let u64_at = |at: usize| {
            bytes
                .get(at..at + 8)
                .map(|b| u64::from_le_bytes(b.try_into().expect("8 bytes")))
        };
        let header = |at| u32_at(at).ok_or("truncated header");
        let (width, height, level_count) = (header(20)?, header(24)?, header(40)?);
        let side = 1..=MAX_TEXTURE_SIDE;
        if !side.contains(&width) || !side.contains(&height) {
            return Err(format!("size {width}x{height}"));
        }
        // Data format descriptor, key/value data and supercompression global data inside the file: `basisu` adds the
        // last one's offset unchecked.
        for (offset, length) in [
            (u32_at(48).map(u64::from), u32_at(52).map(u64::from)),
            (u32_at(56).map(u64::from), u32_at(60).map(u64::from)),
            (u64_at(64), u64_at(72)),
        ] {
            let (Some(offset), Some(length)) = (offset, length) else {
                return Err("truncated header".into());
            };
            if offset.checked_add(length).is_none_or(|end| end > bytes.len() as u64) {
                return Err("header range out of bounds".into());
            }
        }
        // Key/value entries are padded to 4 bytes; `basisu` steps its padded cursor past an unaligned end and underflows.
        if [u32_at(56), u32_at(60)].iter().any(|v| v.is_none_or(|v| v % 4 != 0)) {
            return Err("key/value data not 4-byte aligned".into());
        }
        // One 2D image: `basisu` multiplies the level, layer and face counts unchecked (XUASTC, found by the
        // damaged-file test).
        let (depth, layers, faces) = (header(28)?, header(32)?, header(36)?);
        if depth != 0 || layers > 1 || faces != 1 {
            return Err("not a single 2D image".into());
        }
        let most = 32 - width.max(height).leading_zeros();
        if !(1..=most).contains(&level_count) {
            return Err(format!("{level_count} levels"));
        }
        let layout = Ktx2 {
            width,
            height,
            levels: level_count,
        };
        for (level, blocks) in layout.level_bytes().enumerate() {
            let at = 80 + 24 * level;
            let (Some(offset), Some(length), Some(uncompressed)) = (u64_at(at), u64_at(at + 8), u64_at(at + 16)) else {
                return Err("truncated level index".into());
            };
            if offset.checked_add(length).is_none_or(|end| end > bytes.len() as u64) || uncompressed > blocks as u64 {
                return Err(format!("level {level} out of bounds"));
            }
        }
        Ok(layout)
    }
}

/// Transcodes a Basis Universal KTX2 texture to BC7, every mip level (ADR 0029). Untrusted input: the container
/// is checked to be a single 2D image of bounded size with a full or partial mip chain before any level is
/// transcoded, and each level's size against its blocks after.
pub fn transcode_ktx2(bytes: &[u8]) -> Result<TextureImage, String> {
    let layout = Ktx2::read(bytes)?;
    let Ktx2 { width, height, .. } = layout;
    let t = basisu::Transcoder::new(bytes).map_err(|e| format!("{e:?}"))?;
    if t.base_dimensions() != (width, height) {
        return Err("inconsistent size".into());
    }
    if t.layer_count() > 1 || t.face_count() != 1 || t.is_video() || t.level_count() != layout.levels {
        return Err("not a single 2D image with mips".into());
    }
    let mut levels = Vec::with_capacity(layout.levels as usize);
    for (level, size) in (0..layout.levels).zip(layout.level_bytes()) {
        let blocks = t
            .transcode(level, basisu::TargetFormat::Bc7Rgba, basisu::DecodeFlags::NONE)
            .map_err(|e| format!("level {level}: {e:?}"))?;
        if blocks.len() != size {
            return Err(format!("level {level}: {} bytes", blocks.len()));
        }
        levels.push(blocks);
    }
    Ok(TextureImage {
        width,
        height,
        texels: Texels::Bc7(levels),
    })
}

#[cfg(test)]
mod tests {
    use civbb_format::BlobId;
    use civbb_format::material::ColorSpace;

    use super::*;

    #[test]
    fn textures_past_the_budget_are_left_out() {
        let mut png = Vec::new();
        image::RgbaImage::new(4, 4)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
        let texture = Texture {
            name: "t".into(),
            format: ImageFormat::Png,
            color_space: ColorSpace::Srgb,
            blob: BlobId::of(&png),
        };
        avatar.textures = vec![texture; 4];
        // 64 bytes each: two fit into 150, and nothing after the first that does not.
        let shown = |budget| {
            decode_within(&avatar, |_| Some(&png[..]), budget)
                .iter()
                .map(Option::is_some)
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(150), [true, true, false, false]);
        assert_eq!(shown(256), [true; 4]);
    }

    #[test]
    fn the_size_is_known_before_decoding() {
        let encoded = |format| {
            let mut bytes = Vec::new();
            image::RgbImage::new(7, 5)
                .write_to(&mut Cursor::new(&mut bytes), format)
                .unwrap();
            bytes
        };
        let files = [
            (ImageFormat::Png, encoded(image::ImageFormat::Png)),
            (ImageFormat::Jpeg, encoded(image::ImageFormat::Jpeg)),
            (
                ImageFormat::Ktx2,
                include_bytes!("../../client/tests/data/etc1s.ktx2").to_vec(),
            ),
            (
                ImageFormat::Ktx2,
                include_bytes!("../../client/tests/data/uastc.ktx2").to_vec(),
            ),
            (
                ImageFormat::Ktx2,
                include_bytes!("../../client/tests/data/xuastc.ktx2").to_vec(),
            ),
        ];
        for (format, bytes) in files {
            let texture = Texture {
                name: "t".into(),
                format,
                color_space: ColorSpace::Srgb,
                blob: BlobId::of(&bytes),
            };
            let decoded = decode(&texture, &bytes).unwrap();
            assert_eq!(decoded_size(&texture, &bytes), Ok(decoded.bytes()), "{format:?}");
        }
    }
}
