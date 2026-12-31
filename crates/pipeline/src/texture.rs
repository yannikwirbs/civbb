//! Compiler stage 4 texture compression: images capped per platform and encoded to KTX2 with Basis Universal, UASTC
//! or XUASTC within the source's size (design doc §9, ADRs 0029, 0035).

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use basisu_c_sys::BasisTextureFormat;
use basisu_c_sys::common::{
    BU_COMP_FLAGS_KTX2_OUTPUT, BU_COMP_FLAGS_KTX2_UASTC_ZSTD, BU_COMP_FLAGS_SRGB, BU_COMP_FLAGS_THREADED,
};
use basisu_c_sys::extra::{
    BasisuEncoder, BasisuEncoderParams, SourceImage, SourceImageFormat, basisu_encoder_init, types,
};
use civbb_format::BlobId;
use civbb_format::material::{ColorSpace, ImageFormat};
use civbb_format::package::{ContentKind, Platform};
use image::RgbaImage;
use image::imageops::FilterType;

use crate::Imported;
use crate::budget::Budget;

/// Largest side a source image may have when decoded.
const MAX_DECODED_SIDE: u32 = 16384;

/// Largest texture side a runtime package for `platform` carries (ADR 0029); an item gets half of it.
pub fn max_side(platform: Platform, kind: ContentKind) -> u32 {
    let side = match platform {
        Platform::Desktop => 4096,
        Platform::Quest => 2048,
    };
    if kind == ContentKind::Item { side / 2 } else { side }
}

/// What compression did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Compressed {
    /// Textures encoded to KTX2.
    pub textures: usize,
    /// Of those, encoded as UASTC; the rest are XUASTC.
    pub uastc: usize,
    /// Of those, larger than their source image: no ladder codec fitted (JPEG sources).
    pub larger: usize,
    /// Textures halved to fit the platform's cap.
    pub capped: usize,
    /// Texture blob bytes before.
    pub bytes_before: usize,
    /// Texture blob bytes after.
    pub bytes_after: usize,
    /// Of the encoded textures, read from the cache instead of encoded.
    pub cached: usize,
}

/// Decodes a PNG or JPEG blob to RGBA8 with bounded dimensions.
pub fn decode(bytes: &[u8], format: ImageFormat) -> Result<RgbaImage, String> {
    let format = match format {
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Ktx2 => return Err("already KTX2".into()),
    };
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODED_SIDE);
    limits.max_image_height = Some(MAX_DECODED_SIDE);
    reader.limits(limits);
    Ok(reader.decode().map_err(|e| e.to_string())?.into_rgba8())
}

/// How a texture is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    /// UASTC LDR 4x4 without RDO, Zstandard-supercompressed: nearly lossless, transcodes to BC7 and ASTC directly.
    Uastc,
    /// XUASTC LDR 4x4 at a unified quality, 1 to 100 (below 100 the weight grid is DCT-coded).
    Xuastc(i32),
}

/// The codecs tried for each texture, best first: the first whose KTX2 is no larger than the texture's source blob
/// is kept, else the smallest of them (ADR 0035).
pub const LADDER: [Codec; 3] = [Codec::Uastc, Codec::Xuastc(90), Codec::Xuastc(75)];

/// Textures encoded at once, at most.
const MAX_WORKERS: usize = 4;

/// Texels of the textures being encoded at once, at most: an XUASTC encode takes about 300 bytes per texel on avatar
/// textures and 520 on noise, so this is about 6 GB, 9 GB at worst (ADR 0328).
const MAX_TEXELS: u64 = 4096 * 4096;

/// Encodes RGBA8 texels as KTX2 with `codec`, with the mips the renderer makes for RGBA8 textures
/// ([`civbb_core::mips::mips`]). Single-threaded.
pub fn encode_ktx2(image: &RgbaImage, srgb: bool, codec: Codec) -> Result<Vec<u8>, String> {
    encode_ktx2_on(image, srgb, codec, false)
}

/// [`encode_ktx2`], on all of the PC's threads when `all_threads`. The bytes are the same: without RDO the
/// encoder's threads work on separate blocks.
pub fn encode_ktx2_on(image: &RgbaImage, srgb: bool, codec: Codec, all_threads: bool) -> Result<Vec<u8>, String> {
    basisu_encoder_init();
    let mut encoder = BasisuEncoder::new();
    let (width, height) = image.dimensions();
    let mips = civbb_core::mips::mips(image.as_raw(), width, height, srgb);
    for (i, data) in std::iter::once(image.as_raw()).chain(&mips).enumerate() {
        let size = types::Extent3d {
            width: (width >> i).max(1),
            height: (height >> i).max(1),
            depth_or_array_layers: 1,
        };
        let format = SourceImageFormat::Rgba8;
        encoder
            .set_image_slice(i as u32, SourceImage { data, format, size })
            .map_err(|e| e.to_string())?;
    }
    // The encoder has its own copy of every slice.
    drop(mips);
    let mut flags = BU_COMP_FLAGS_KTX2_OUTPUT;
    if srgb {
        flags |= BU_COMP_FLAGS_SRGB;
    }
    if all_threads {
        flags |= BU_COMP_FLAGS_THREADED;
    }
    let (format, quality, effort) = match codec {
        Codec::Uastc => {
            flags |= BU_COMP_FLAGS_KTX2_UASTC_ZSTD;
            (BasisTextureFormat::UastcLdr4x4, 100, 2)
        }
        Codec::Xuastc(q) => (BasisTextureFormat::XuastcLdr4x4, q, 2),
    };
    encoder
        .compress(BasisuEncoderParams {
            basis_tex_format: format,
            quality_level: quality,
            effort_level: effort,
            flags_and_quality: flags,
            low_level_uastc_rdo_or_dct_quality: 0.0,
        })
        .map_err(|e| e.to_string())
}

/// Encodes `image` with each [`LADDER`] codec in turn until one is no larger than `budget` bytes; returns it, or the
/// smallest when none fits, and the codec.
fn encode_within(image: &RgbaImage, srgb: bool, budget: usize, all_threads: bool) -> Result<(Vec<u8>, Codec), String> {
    let mut best: Option<(Vec<u8>, Codec)> = None;
    for codec in LADDER {
        let ktx2 = encode_ktx2_on(image, srgb, codec, all_threads)?;
        if ktx2.len() <= budget {
            return Ok((ktx2, codec));
        }
        if best.as_ref().is_none_or(|(b, _)| ktx2.len() < b.len()) {
            best = Some((ktx2, codec));
        }
    }
    Ok(best.expect("the ladder is not empty"))
}

/// The texels `source` is encoded at, from its header alone: what it takes of [`MAX_TEXELS`]. 0 if the header
/// can't be read ([`decode`] says why).
fn encoded_texels(source: &[u8], format: ImageFormat, cap: u32) -> u64 {
    let format = match format {
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Ktx2 => return 0,
    };
    let reader = image::ImageReader::with_format(Cursor::new(source), format);
    let Ok((mut w, mut h)) = reader.into_dimensions() else {
        return 0;
    };
    while w.max(h) > cap {
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
    }
    u64::from(w) * u64::from(h)
}

/// Decodes `source`, halves it to within `cap` and encodes it within its own size, holding its `texels` of
/// `budget` from before the decode until the KTX2 is there. Returns also whether it was capped.
fn encode_taking(
    budget: &Budget,
    texels: u64,
    source: &[u8],
    format: ImageFormat,
    srgb: bool,
    cap: u32,
) -> Result<(Vec<u8>, Codec, bool), String> {
    let _taken = budget.take(texels);
    let mut image = decode(source, format)?;
    let capped = image.width().max(image.height()) > cap;
    while image.width().max(image.height()) > cap {
        let (w, h) = ((image.width() / 2).max(1), (image.height() / 2).max(1));
        image = image::imageops::resize(&image, w, h, FilterType::Triangle);
    }
    let (ktx2, codec) = encode_within(&image, srgb, source.len(), texels > MAX_TEXELS / 2)?;
    Ok((ktx2, codec, capped))
}

/// The dependencies whose versions decide encoded bytes besides this file and the mip function, as in
/// `Cargo.lock` (a test checks): part of every cache key (ADR 0097).
pub const ENCODING_DEPENDENCIES: [(&str, &str); 4] = [
    ("basisu_c_sys", "0.9.1"),
    ("image", "0.25.10"),
    ("png", "0.18.1"),
    ("zune-jpeg", "0.5.15"),
];

/// The cache file name of a texture: a hash of everything its encoded bytes depend on (ADR 0097).
fn cache_key(source: &[u8], format: ImageFormat, srgb: bool, cap: u32) -> String {
    let code = [include_str!("texture.rs"), include_str!("../../core/src/mips.rs")];
    let key = format!(
        "{ENCODING_DEPENDENCIES:?} {:?} {:?} {format:?} {srgb} {cap} {}",
        BlobId::of(code[0].as_bytes()),
        BlobId::of(code[1].as_bytes()),
        BlobId::of(source)
    );
    format!("{}.ktx2c", BlobId::of(key.as_bytes()))
}

/// A cache entry: the codec (0 UASTC, else the XUASTC quality), whether it was capped, then the KTX2 bytes.
fn read_cached(path: &Path) -> Option<(Vec<u8>, Codec, bool)> {
    let mut bytes = fs::read(path).ok()?;
    let codec = match *bytes.first()? {
        0 => Codec::Uastc,
        q @ 1..=100 => Codec::Xuastc(i32::from(q)),
        _ => return None,
    };
    let capped = *bytes.get(1)? == 1;
    bytes.drain(..2);
    Some((bytes, codec, capped))
}

/// Writes a cache entry through a temporary file, so a reader never sees a partial one.
fn write_cached(path: &Path, ktx2: &[u8], codec: Codec, capped: bool) -> Result<(), String> {
    let q = match codec {
        Codec::Uastc => 0,
        Codec::Xuastc(q) => u8::try_from(q).map_err(|e| e.to_string())?,
    };
    let mut bytes = vec![q, u8::from(capped)];
    bytes.extend_from_slice(ktx2);
    let tmp = path.with_extension(format!("{}.{:?}.tmp", std::process::id(), std::thread::current().id()));
    fs::write(&tmp, bytes)
        .and_then(|()| fs::rename(&tmp, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Encodes every PNG and JPEG texture of a validated import to KTX2, halving those larger than the platform's cap,
/// each with the best [`LADDER`] codec no larger than its source blob, and drops the source blobs. Textures are
/// encoded largest first, at most four at once with [`MAX_TEXELS`] texels among them; one with more than half of
/// that runs on all threads (ADR 0328).
pub fn compress(imported: &mut Imported, platform: Platform) -> Result<Compressed, String> {
    compress_cached(imported, platform, None)
}

/// [`compress`], reading and writing encoded textures in the directory `cache` when given (ADR 0097). The result
/// is the same with and without it.
pub fn compress_cached(
    imported: &mut Imported,
    platform: Platform,
    cache: Option<&Path>,
) -> Result<Compressed, String> {
    if let Some(dir) = cache {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let a = &mut imported.avatar;
    let cap = max_side(platform, a.kind());
    // The textures to encode as (texels, index), largest first.
    let mut todo: Vec<(u64, usize)> = (0..a.textures.len())
        .filter(|&i| a.textures[i].format != ImageFormat::Ktx2)
        .map(|i| {
            let t = &a.textures[i];
            let source = imported.blobs.get(&t.blob);
            (source.map_or(0, |b| encoded_texels(b, t.format, cap)), i)
        })
        .collect();
    todo.sort_by_key(|&(texels, i)| (std::cmp::Reverse(texels), i));
    let budget = Budget::new(MAX_TEXELS);
    let next = AtomicUsize::new(0);
    // Per texture: its KTX2 bytes, the codec, whether it was capped and whether it came from the cache.
    type Done = BTreeMap<usize, Result<(Vec<u8>, Codec, bool, bool), String>>;
    let done: Mutex<Done> = Mutex::new(BTreeMap::new());
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_WORKERS)
        .min(todo.len());
    let (textures, blobs) = (&a.textures, &imported.blobs);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some(&(texels, i)) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let t = &textures[i];
                    let result = (|| {
                        let bytes = blobs.get(&t.blob).ok_or("blob missing")?;
                        let srgb = t.color_space == ColorSpace::Srgb;
                        let entry = cache.map(|dir| dir.join(cache_key(bytes, t.format, srgb, cap)));
                        if let Some((ktx2, codec, capped)) = entry.as_deref().and_then(read_cached) {
                            return Ok((ktx2, codec, capped, true));
                        }
                        let (ktx2, codec, capped) = encode_taking(&budget, texels, bytes, t.format, srgb, cap)?;
                        if let Some(entry) = &entry {
                            write_cached(entry, &ktx2, codec, capped)?;
                        }
                        Ok((ktx2, codec, capped, false))
                    })()
                    .map_err(|e: String| format!("texture {:?}: {e}", t.name));
                    done.lock().expect("no worker panicked").insert(i, result);
                }
            });
        }
    });
    let mut c = Compressed {
        bytes_before: imported.blobs.values().map(Vec::len).sum(),
        ..Compressed::default()
    };
    for (i, result) in done.into_inner().expect("no worker panicked") {
        let (ktx2, codec, capped, cached) = result?;
        let t = &mut a.textures[i];
        let source = imported.blobs.get(&t.blob).map_or(0, Vec::len);
        c.larger += usize::from(ktx2.len() > source);
        t.format = ImageFormat::Ktx2;
        t.blob = BlobId::of(&ktx2);
        imported.blobs.insert(t.blob, ktx2);
        c.textures += 1;
        c.uastc += usize::from(codec == Codec::Uastc);
        c.capped += usize::from(capped);
        c.cached += usize::from(cached);
    }
    let module = a.world().and_then(|w| w.scripts.as_ref()).map(|s| s.module);
    let used: Vec<BlobId> = a.textures.iter().map(|t| t.blob).chain(module).collect();
    imported.blobs.retain(|id, _| used.contains(id));
    c.bytes_after = imported.blobs.values().map(Vec::len).sum();
    Ok(c)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn encoded(w: u32, h: u32, format: image::ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbImage::new(w, h)
            .write_to(&mut out, format)
            .expect("writes to memory");
        out.into_inner()
    }

    #[test]
    fn the_weight_is_the_texels_that_are_encoded() {
        for (w, h) in [(16, 16), (64, 3), (65, 40), (301, 5), (7, 1000)] {
            for (format, as_read) in [
                (ImageFormat::Png, image::ImageFormat::Png),
                (ImageFormat::Jpeg, image::ImageFormat::Jpeg),
            ] {
                let source = encoded(w, h, as_read);
                let budget = Budget::new(MAX_TEXELS);
                let (ktx2, ..) = encode_taking(&budget, 0, &source, format, true, 64).expect("encodes");
                // A KTX2 header holds the width at byte 20 and the height at byte 24.
                let side = |at: usize| u32::from_le_bytes(ktx2[at..at + 4].try_into().expect("4 bytes"));
                let texels = u64::from(side(20)) * u64::from(side(24));
                assert_eq!(encoded_texels(&source, format, 64), texels, "{w}x{h} {format:?}");
            }
        }
        assert_eq!(encoded_texels(b"no image", ImageFormat::Png, 64), 0);
    }

    #[test]
    fn an_encode_waits_for_its_share_of_the_budget() {
        let source = encoded(16, 16, image::ImageFormat::Png);
        let texels = encoded_texels(&source, ImageFormat::Png, 64);
        let budget = Budget::new(1000);
        let held = budget.take(999);
        std::thread::scope(|s| {
            let encode = s.spawn(|| encode_taking(&budget, texels, &source, ImageFormat::Png, true, 64));
            std::thread::sleep(Duration::from_millis(500));
            assert!(!encode.is_finished(), "encoded beside a full budget");
            drop(held);
            encode.join().expect("no panic").expect("encodes");
        });
    }
}
