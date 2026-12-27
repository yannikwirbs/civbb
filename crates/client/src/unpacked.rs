//! A package's textures unpacked, several at once, and those that had to be transcoded kept on disk (ADR 0252): an avatar seen
//! before shows without transcoding.

use std::cmp::Reverse;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use civbb_format::material::{ImageFormat, Texture};
use civbb_format::{BlobId, Document};
use civbb_texture::{Ktx2, Texels, TextureImage, decode_planned, plan};
use lz4_flex::block::{compress, decompress_into, get_maximum_output_size};

use crate::cache::{Cache, Kind, disk};
use crate::package::Handle;

/// Raise it when a new `basisu`, or a change of how `civbb_texture` transcodes, gives other texels than before: what was
/// kept until then is not read any more, and goes first.
const UNPACKER: u32 = 1;

/// The unpacked textures, one file per KTX2 blob, named by its hash: the hash of all levels' lz4 block, keyed with that name, and
/// the block. Width, height and levels come from the blob's own header.
const UNPACKED: Kind = Kind {
    folder: "unpacked",
    version: UNPACKER,
    ending: "unpacked",
};

/// Threads that unpack, beside the one of the I/O pool that loads the package: together at most half of the logical cores,
/// so that frames keep the others.
fn pool() -> &'static TaskPool {
    static POOL: OnceLock<TaskPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let n = std::thread::available_parallelism().map_or(1, |n| n.get() / 4).max(1);
        TaskPoolBuilder::new()
            .num_threads(n)
            .thread_name("civbb unpack".into())
            .build()
    })
}

/// A texture that was transcoded and is not kept yet.
pub(crate) struct Fresh {
    index: usize,
    name: [u8; 32],
}

/// The textures kept unpacked in the folder of `--cache`. Whoever can write there can change the client too: the hashes
/// are there against damage, not against attackers.
pub(crate) struct Unpacked {
    cache: Cache,
}

/// [`civbb_texture::decode_textures`] on several threads, the largest blob first; what `kept` has is not transcoded.
/// Also what it may keep from now on. A panic in a decoder is passed on to the caller.
pub(crate) fn textures<'b>(
    kept: Option<&Unpacked>,
    avatar: &Document,
    blob: impl Fn(BlobId) -> Option<&'b [u8]>,
) -> (Vec<Option<TextureImage>>, Vec<Fresh>) {
    let mut jobs: Vec<(usize, &[u8])> = (plan(avatar, blob).into_iter().enumerate())
        .filter_map(|(index, bytes)| Some((index, bytes?)))
        .collect();
    jobs.sort_by_key(|&(_, bytes)| Reverse(bytes.len()));
    let done = pool().scope(|scope| {
        for (index, bytes) in jobs {
            let texture = &avatar.textures[index];
            scope.spawn(async move { (index, unpack(kept, texture, bytes)) });
        }
    });
    let mut textures: Vec<Option<TextureImage>> = avatar.textures.iter().map(|_| None).collect();
    let mut fresh = Vec::new();
    for (index, (image, name)) in done {
        textures[index] = image;
        fresh.extend(name.map(|name| Fresh { index, name }));
    }
    (textures, fresh)
}

/// One texture, and the name to keep it under if it is to be kept.
fn unpack(kept: Option<&Unpacked>, texture: &Texture, bytes: &[u8]) -> (Option<TextureImage>, Option<[u8; 32]>) {
    // Only what takes long: PNG and JPEG are in packages built without the compiler's stages.
    let ktx2 = (texture.format == ImageFormat::Ktx2).then(|| Ktx2::read(bytes).ok());
    let Some((kept, layout)) = kept.zip(ktx2.flatten()) else {
        return (decode_planned(texture, bytes), None);
    };
    // The package's blobs were checked against their hashes, so nobody puts texels under another blob's name.
    let name = texture.blob.0;
    if let Some(image) = kept.read(name, layout) {
        return (Some(image), None);
    }
    let image = decode_planned(texture, bytes);
    let name = image.is_some().then_some(name);
    (image, name)
}

impl Unpacked {
    /// Those in the folder that `--cache` names, of at most `limit` bytes. Touches no disk.
    pub(crate) fn new(folder: &Path, limit: u64) -> Arc<Unpacked> {
        Arc::new(Unpacked {
            cache: Cache::new(folder, limit, &UNPACKED),
        })
    }

    /// Deletes what is over the limit, on the disk thread.
    pub(crate) fn trim(self: &Arc<Self>) {
        let unpacked = self.clone();
        disk().spawn(async move { unpacked.cache.make_room(0) }).detach();
    }

    /// The texture kept under `name`, if its file is whole.
    fn read(&self, name: [u8; 32], layout: Ktx2) -> Option<TextureImage> {
        let size: usize = layout.level_bytes().sum();
        let most = get_maximum_output_size(size) as u64 + 32;
        // Let go at once: that also notes when it was last seen.
        let (file, _) = self.cache.read(name, most)?;
        let (hash, block) = file.split_first_chunk::<32>()?;
        if blake3::keyed_hash(&name, block) != *hash {
            return None;
        }
        let mut texels = vec![0; size];
        if decompress_into(block, &mut texels).ok()? != size {
            return None;
        }
        let mut rest = &texels[..];
        let levels = (layout.level_bytes())
            .map(|length| {
                let (level, after) = rest.split_at(length);
                rest = after;
                level.to_vec()
            })
            .collect();
        Some(TextureImage {
            width: layout.width,
            height: layout.height,
            texels: Texels::Bc7(levels),
        })
    }

    fn write(&self, name: [u8; 32], levels: &[Vec<u8>]) -> std::io::Result<()> {
        let block = compress(&levels.concat());
        let mut file = blake3::keyed_hash(&name, &block).as_bytes().to_vec();
        file.extend_from_slice(&block);
        self.cache.write(name, &file).map(drop)
    }

    /// Writes the `fresh` ones of `textures`; a line on stderr if that fails.
    fn keep(&self, textures: &[Option<TextureImage>], fresh: &[Fresh]) {
        if self.cache.limit() == 0 {
            return;
        }
        for Fresh { index, name } in fresh {
            let Some(Texels::Bc7(levels)) = textures[*index].as_ref().map(|t| &t.texels) else {
                continue;
            };
            if let Err(e) = self.write(*name, levels) {
                let folder = self.cache.folder().display();
                eprintln!("civbb-client: {folder} keeps no textures: {e}");
                return;
            }
        }
    }

    /// [`Unpacked::keep`] for those of `package`, on the disk thread: the avatar is shown meanwhile.
    pub(crate) fn keep_later(self: &Arc<Self>, package: Handle, fresh: Vec<Fresh>) {
        if fresh.is_empty() {
            return;
        }
        let unpacked = self.clone();
        disk()
            .spawn(async move { unpacked.keep(&package.textures, &fresh) })
            .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use civbb_format::material::ColorSpace;

    use super::*;

    /// All three are 16x8 with every mip level.
    const KTX2: [&[u8]; 2] = [
        include_bytes!("../tests/data/etc1s.ktx2"),
        include_bytes!("../tests/data/uastc.ktx2"),
    ];

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("civbb-unpacked-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Folder(folder)
        }

        fn file(&self, ktx2: &[u8]) -> PathBuf {
            let name: String = BlobId::of(ktx2).0.iter().map(|b| format!("{b:02x}")).collect();
            self.0.join("unpacked").join(format!("{name}.{UNPACKER}.unpacked"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn avatar() -> Document {
        let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
        avatar.textures = KTX2
            .map(|bytes| Texture {
                name: "t".into(),
                format: ImageFormat::Ktx2,
                color_space: ColorSpace::Srgb,
                blob: BlobId::of(bytes),
            })
            .to_vec();
        avatar
    }

    /// The levels of each texture, and how many were transcoded.
    fn load(kept: &Unpacked) -> (Vec<Vec<Vec<u8>>>, usize) {
        let blob = |id| KTX2.into_iter().find(|bytes| BlobId::of(bytes) == id);
        let (textures, fresh) = textures(Some(kept), &avatar(), blob);
        kept.keep(&textures, &fresh);
        let levels = (textures.into_iter())
            .map(|t| {
                let image = t.expect("unpacked");
                assert_eq!((image.width, image.height), (16, 8));
                match image.texels {
                    Texels::Bc7(levels) => levels,
                    Texels::Rgba8(_) => panic!("BC7"),
                }
            })
            .collect();
        (levels, fresh.len())
    }

    fn transcoded() -> Vec<Vec<Vec<u8>>> {
        KTX2.map(|bytes| match civbb_texture::transcode_ktx2(bytes).unwrap().texels {
            Texels::Bc7(levels) => levels,
            Texels::Rgba8(_) => panic!("BC7"),
        })
        .to_vec()
    }

    #[test]
    fn what_was_unpacked_is_read_again() {
        let folder = Folder::new("again");
        let kept = Unpacked::new(&folder.0, 1 << 20);
        assert_eq!(load(&kept), (transcoded(), 2));
        assert_eq!(load(&kept), (transcoded(), 0));
        // It is the file that is read: other texels in it are what shows.
        let mut other = transcoded();
        other[0].iter_mut().for_each(|level| level.fill(7));
        kept.write(BlobId::of(KTX2[0]).0, &other[0]).unwrap();
        assert_eq!(load(&kept), (other, 0));
    }

    #[test]
    fn a_damaged_file_is_unpacked_anew() {
        let folder = Folder::new("damaged");
        let kept = Unpacked::new(&folder.0, 1 << 20);
        load(&kept);
        let path = folder.file(KTX2[0]);
        let whole = fs::read(&path).unwrap();
        let mut flipped = whole.clone();
        *flipped.last_mut().unwrap() ^= 1;
        let others = fs::read(folder.file(KTX2[1])).unwrap();
        let huge = vec![0; 1 << 16];
        for damaged in [whole[..whole.len() - 1].to_vec(), flipped, Vec::new(), others, huge] {
            fs::write(&path, damaged).unwrap();
            assert_eq!(load(&kept), (transcoded(), 1));
            assert_eq!(fs::read(&path).unwrap(), whole);
        }
    }

    #[test]
    fn a_limit_of_zero_keeps_nothing() {
        let folder = Folder::new("nothing");
        let kept = Unpacked::new(&folder.0, 0);
        assert_eq!(load(&kept), (transcoded(), 2));
        assert_eq!(load(&kept), (transcoded(), 2));
        assert!(!folder.0.exists());
    }
}
