//! Files kept on disk up to a size, such as the packages from the hub (ADR 0221): the least recently seen goes first, never one in
//! use, and never a file that this client did not write.

use std::fs::{self, File};
use std::io::{ErrorKind, Read, Result, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use civbb_format::FORMAT_VERSION;
use civbb_protocol::AvatarId;

use crate::net::remote;

/// How much is kept unless the user says otherwise: 10 GiB, some 500 avatars of the usual 18 MB, so those of a regular round of
/// friends and of many evenings among strangers, and little beside the games on the same disk.
pub const LIMIT: u64 = 10 << 30;

/// Nobody writes at one file for so long: what is left of one was left by a client that ended meanwhile.
const LEFT: Duration = Duration::from_secs(3600);

/// The thread that writes and deletes in the caches, one after the other, while the avatars are shown already.
pub(crate) fn disk() -> &'static TaskPool {
    static POOL: OnceLock<TaskPool> = OnceLock::new();
    POOL.get_or_init(|| {
        (TaskPoolBuilder::new().num_threads(1))
            .thread_name("civbb cache".into())
            .build()
    })
}

/// What one cache keeps: in which folder of the one of `--cache` (that one may be full of somebody's own packages, ADR 0181),
/// of which version, under which ending.
pub(crate) struct Kind {
    pub(crate) folder: &'static str,
    /// Files of older versions, which no client reads any more, go first.
    pub(crate) version: u32,
    pub(crate) ending: &'static str,
}

/// The packages fetched from the hub, by content id.
pub(crate) const PACKAGES: Kind = Kind {
    folder: "from-hub",
    version: FORMAT_VERSION,
    ending: "fetched",
};

/// A folder of files of one [`Kind`], each named `<32 bytes in hex>.<version>.<ending>`. Several clients can share it.
pub(crate) struct Cache {
    folder: PathBuf,
    limit: u64,
    kind: &'static Kind,
}

/// A kept file that is used: while this lives no client deletes it. Its file's time says when it was last seen.
pub(crate) struct InUse(File);

impl InUse {
    fn new(file: File) -> Result<InUse> {
        // The system's lock ends with the process, however that ends.
        file.try_lock_shared()?;
        let _ = file.set_modified(SystemTime::now());
        Ok(InUse(file))
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        let _ = self.0.set_modified(SystemTime::now());
    }
}

impl Cache {
    /// The cache of `kind` in the folder that `--cache` names, of at most `limit` bytes. Touches no disk.
    pub(crate) fn new(folder: &Path, limit: u64, kind: &'static Kind) -> Cache {
        Cache {
            folder: folder.join(kind.folder),
            limit,
            kind,
        }
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    pub(crate) fn limit(&self) -> u64 {
        self.limit
    }

    fn path(&self, key: [u8; 32]) -> PathBuf {
        let Kind { version, ending, .. } = self.kind;
        self.folder.join(format!("{}.{version}.{ending}", hex(key)))
    }

    /// The file `key`, if it is kept and at most `most` bytes long; nothing is verified.
    pub(crate) fn read(&self, key: [u8; 32], most: u64) -> Option<(Vec<u8>, InUse)> {
        let file = File::options().read(true).write(true).open(self.path(key)).ok()?;
        let in_use = InUse::new(file).ok()?;
        let length = in_use.0.metadata().ok()?.len();
        if length > most {
            return None;
        }
        let mut bytes = Vec::with_capacity(usize::try_from(length).ok()?);
        (&in_use.0).take(most).read_to_end(&mut bytes).ok()?;
        Some((bytes, in_use))
    }

    /// Keeps a file that this client can read, if the limit leaves room for it beside those in use.
    pub(crate) fn write(&self, key: [u8; 32], bytes: &[u8]) -> Result<Option<InUse>> {
        self.write_with(key, bytes.len() as u64, |file| file.write_all(bytes))
    }

    fn write_with(
        &self,
        key: [u8; 32],
        size: u64,
        fill: impl FnOnce(&mut File) -> Result<()>,
    ) -> Result<Option<InUse>> {
        if !self.make_room(size) {
            return Ok(None);
        }
        fs::create_dir_all(&self.folder)?;
        // Under another name first, so that nobody finds half of it.
        let name = format!("{}.{}.{}.part", hex(key), self.kind.version, std::process::id());
        let part = self.folder.join(name);
        let kept = File::create(&part).and_then(|mut file| {
            fill(&mut file)?;
            let in_use = InUse::new(file)?;
            fs::rename(&part, self.path(key))?;
            Ok(Some(in_use))
        });
        if kept.is_err() {
            let _ = fs::remove_file(&part);
        }
        kept
    }

    /// Deletes until `size` more bytes fit in the limit: files of older versions, then the least recently seen. If they cannot fit, all stays, except that what is over the limit already goes when `size` is 0.
    pub(crate) fn make_room(&self, size: u64) -> bool {
        let mut total = size;
        let mut kept = Vec::new();
        for entry in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let Some(own) = entry.file_name().to_str().and_then(|n| own(n, self.kind.ending)) else {
                continue;
            };
            let path = entry.path();
            // Not the entry's: Windows brings that up to date only when the file is closed.
            let Some(meta) = fs::symlink_metadata(&path).ok().filter(fs::Metadata::is_file) else {
                continue;
            };
            let seen = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            match own {
                Own::Part if seen.elapsed().is_ok_and(|age| age > LEFT) => drop(fs::remove_file(&path)),
                Own::Part => {}
                Own::Kept { version } => {
                    total = total.saturating_add(meta.len());
                    kept.push((version >= self.kind.version, seen, meta.len(), path));
                }
            }
        }
        kept.sort();
        let mut going = Vec::new();
        for (_, _, len, path) in kept {
            if total <= self.limit {
                break;
            }
            match File::open(&path) {
                // Nobody shows it, and until it is gone nobody starts to.
                Ok(file) if file.try_lock().is_ok() => going.push((file, path)),
                // Another client was faster.
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                _ => continue,
            }
            total -= len;
        }
        let mut fits = total <= self.limit;
        if fits || size == 0 {
            for (_file, path) in &going {
                fits &= fs::remove_file(path).is_ok();
            }
        }
        fits
    }
}

/// What this client writes into its folder.
#[derive(Debug, PartialEq)]
enum Own {
    Kept { version: u32 },
    Part,
}

fn hex(key: [u8; 32]) -> String {
    remote::hex(AvatarId(key))
}

/// What the file called `name` is, if it has a name that this client gives.
fn own(name: &str, ending: &str) -> Option<Own> {
    let mut fields = name.split('.');
    let id = fields.next()?;
    if id.len() != 64 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let number = |text: &str| text.parse::<u32>().ok().filter(|n| n.to_string() == text);
    let version = number(fields.next()?)?;
    match (fields.next()?, fields.next(), fields.next()) {
        (last, None, None) if last == ending => Some(Own::Kept { version }),
        (process, Some("part"), None) => number(process).map(|_| Own::Part),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("civbb-kept-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }

        /// The first digits of the packages kept for this format, in order.
        fn kept(&self) -> Vec<u8> {
            let is = |i: &u8| Cache::new(&self.0, 0, &PACKAGES).path(id(*i)).exists();
            (0..32).filter(is).collect()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn id(i: u8) -> [u8; 32] {
        [i; 32]
    }

    /// The file was last seen `minutes` ago.
    fn seen(path: &Path, minutes: u64) {
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(60 * minutes))
            .unwrap();
    }

    /// Ten bytes for each of `ids`, not in use, the first seen the longest ago.
    fn fill(cache: &Cache, ids: &[u8]) {
        for (i, &n) in ids.iter().enumerate() {
            drop(cache.write(id(n), &[n; 10]).unwrap().expect("room"));
            seen(&cache.path(id(n)), 50 - i as u64);
        }
    }

    #[test]
    fn the_least_recently_seen_goes_first() {
        let folder = Folder::new("oldest");
        let cache = Cache::new(&folder.0, 30, &PACKAGES);
        fill(&cache, &[1, 2, 3]);
        // Seen again, so it is the newest now.
        assert_eq!(cache.read(id(1), u64::MAX).unwrap().0, [1; 10]);
        drop(cache.write(id(4), &[4; 10]).unwrap().expect("room"));
        assert_eq!(folder.kept(), [1, 3, 4]);
        drop(cache.write(id(5), &[5; 15]).unwrap().expect("room"));
        assert_eq!(folder.kept(), [4, 5]);
        // A smaller limit than the last time.
        assert!(Cache::new(&folder.0, 20, &PACKAGES).make_room(0));
        assert_eq!(folder.kept(), [5]);
    }

    #[test]
    fn it_counts_as_seen_until_it_is_let_go() {
        let folder = Folder::new("until");
        let cache = Cache::new(&folder.0, 30, &PACKAGES);
        fill(&cache, &[1, 2, 3]);
        let (_, shown) = cache.read(id(1), u64::MAX).unwrap();
        seen(&cache.path(id(1)), 300);
        drop(shown);
        drop(cache.write(id(4), &[4; 10]).unwrap().expect("room"));
        assert_eq!(folder.kept(), [1, 3, 4]);
    }

    #[test]
    fn what_is_in_use_stays_for_other_clients_too() {
        let folder = Folder::new("in-use");
        // Two handles on one file exclude each other the same way within a process and between two.
        let (one, other) = (
            Cache::new(&folder.0, 30, &PACKAGES),
            Cache::new(&folder.0, 30, &PACKAGES),
        );
        fill(&one, &[1, 2, 3]);
        let (_, first) = one.read(id(1), u64::MAX).unwrap();
        seen(&one.path(id(1)), 300);
        let (_, again) = other.read(id(1), u64::MAX).unwrap();
        seen(&one.path(id(1)), 300);
        drop(first);
        seen(&one.path(id(1)), 300);
        let written = other.write(id(4), &[4; 10]).unwrap().expect("room");
        assert_eq!(folder.kept(), [1, 3, 4]);

        // Beside those two there is no room for this one, and nothing is deleted in vain.
        seen(&one.path(id(4)), 300);
        assert!(one.write(id(5), &[5; 15]).unwrap().is_none());
        assert_eq!(folder.kept(), [1, 3, 4]);
        assert!(!Cache::new(&folder.0, 5, &PACKAGES).make_room(0));
        assert_eq!(folder.kept(), [1, 4]);

        // The same one from two clients: the later file takes the place of one that is in use.
        let twice = one.write(id(4), &[6; 10]).unwrap().expect("room");
        assert_eq!(other.read(id(4), u64::MAX).unwrap().0, [6; 10]);
        drop((again, written, twice));
        assert!(!Cache::new(&folder.0, 5, &PACKAGES).make_room(10));
        assert!(Cache::new(&folder.0, 5, &PACKAGES).make_room(0));
        assert!(folder.kept().is_empty());
    }

    #[test]
    fn older_formats_go_first() {
        let folder = Folder::new("formats");
        let cache = Cache::new(&folder.0, 40, &PACKAGES);
        fill(&cache, &[1, 2]);
        let of = |version: u32| cache.folder.join(format!("{}.{version}.fetched", hex(id(9))));
        let (old, newer) = (of(FORMAT_VERSION - 1), of(FORMAT_VERSION + 1));
        fs::write(&old, [9; 10]).unwrap();
        fs::write(&newer, [9; 10]).unwrap();
        assert!(cache.read(id(9), u64::MAX).is_none());
        drop(cache.write(id(3), &[3; 10]).unwrap().expect("room"));
        assert_eq!((folder.kept(), old.exists()), (vec![1, 2, 3], false));
        drop(cache.write(id(4), &[4; 10]).unwrap().expect("room"));
        assert_eq!((folder.kept(), newer.exists()), (vec![2, 3, 4], true));
    }

    #[test]
    fn files_of_others_survive_every_limit() {
        let folder = Folder::new("foreign");
        let cache = Cache::new(&folder.0, 0, &PACKAGES);
        fs::create_dir_all(&cache.folder).unwrap();
        let hex = hex(id(7));
        let names = [
            "my avatar.civpkg".into(),
            "keys.pub".into(),
            "node.der".into(),
            format!("{hex}.civpkg"),
            format!("{hex}.fetched"),
            format!("{hex}.12.civpkg"),
            format!("{hex}.012.fetched"),
            format!("{hex}.+12.fetched"),
            format!("{hex}.12.fetched.bak"),
            format!("{hex}.12.part"),
            format!("{hex}.12.mine.part"),
            format!("{}.12.fetched", hex.replace('0', "A")),
            format!("{}.12.fetched", &hex[1..]),
            format!("{hex}0.12.fetched"),
        ];
        let everywhere = || names.iter().flat_map(|n| [folder.0.join(n), cache.folder.join(n)]);
        for path in everywhere() {
            fs::write(&path, b"mine").unwrap();
            seen(&path, 60 * 24 * 365);
        }
        // A folder with a name of ours, and files of ours where we do not write.
        let inside = cache.folder.join(format!("{hex}.12.fetched")).join("mine");
        fs::create_dir_all(inside.parent().unwrap()).unwrap();
        fs::write(&inside, b"mine").unwrap();
        let outside = folder.0.join(format!("{hex}.12.fetched"));
        fs::write(&outside, b"mine").unwrap();
        assert!(cache.make_room(0));
        assert!(cache.write(id(7), b"theirs").unwrap().is_none());
        for path in everywhere().chain([inside, outside]) {
            assert_eq!(fs::read(&path).unwrap(), b"mine", "{}", path.display());
        }
    }

    #[test]
    fn a_full_disk_leaves_nothing_behind() {
        let folder = Folder::new("full");
        let cache = Cache::new(&folder.0, 100, &PACKAGES);
        fill(&cache, &[1]);
        let full = cache.write_with(id(2), 20, |file| {
            file.write_all(&[2; 10])?;
            Err(ErrorKind::StorageFull.into())
        });
        assert_eq!(full.err().unwrap().kind(), ErrorKind::StorageFull);
        assert_eq!(fs::read_dir(&cache.folder).unwrap().count(), 1);
        assert_eq!(cache.read(id(1), u64::MAX).unwrap().0, [1; 10]);
    }

    #[test]
    fn a_part_goes_once_nobody_can_be_writing_it() {
        let folder = Folder::new("parts");
        let cache = Cache::new(&folder.0, 100, &PACKAGES);
        fs::create_dir_all(&cache.folder).unwrap();
        let part = |process: u32| cache.folder.join(format!("{}.12.{process}.part", hex(id(1))));
        fs::write(part(1), b"half").unwrap();
        fs::write(part(2), b"half").unwrap();
        seen(&part(1), 61);
        seen(&part(2), 59);
        assert!(cache.make_room(0));
        assert_eq!((part(1).exists(), part(2).exists()), (false, true));
    }
}
