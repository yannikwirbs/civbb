//! The settings' file (ADR 0230): read once at the start, then written by a thread of its own, which gathers changes and puts
//! them into what is in the file by then, so that two clients with one folder keep each other's.

use std::fs::{self, File, TryLockError};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::Settings;

/// The form of the file. It counts up when an older client would misread a file; new keys alone don't need that, as whoever
/// doesn't know them leaves them there.
pub const VERSION: u64 = 1;
/// A larger file is not read.
const MAX_FILE: u64 = 8 << 20;
/// The avatars with kept parameters; past them those worn longest ago go.
pub const MAX_AVATARS: usize = 100;
/// Of them, those with the same name: who builds an avatar again and again doesn't push out all others.
pub const SAME_NAME: usize = 4;
/// The items with a kept adjustment; past them those dialled longest ago go.
pub const MAX_ITEMS: usize = 100;

/// Changes are written once there were none for this long ...
const QUIET: Duration = Duration::from_secs(1);
/// ... or this long after the first of them.
const LONGEST: Duration = Duration::from_secs(10);
/// How long after a write that failed the next one comes.
const RETRY: Duration = Duration::from_secs(5);
/// How long to wait for another client that is writing: a busy disk can take seconds for one write (CI, 2026-12-27). Without the
/// lock the file stays whole, but its change may be lost.
const PATIENCE: Duration = Duration::from_secs(15);

/// What is in the file.
enum Found {
    Nothing,
    Kept(Value, Box<Settings>),
    /// Not this program's, or no longer.
    Damaged(String),
    /// Of a client newer than this.
    Newer,
    Unreadable(String),
}

fn read(path: &Path) -> Found {
    let mut bytes = Vec::new();
    match File::open(path).and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes)) {
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Found::Nothing,
        Err(e) => return Found::Unreadable(e.to_string()),
    }
    if bytes.len() as u64 > MAX_FILE {
        return Found::Damaged("it is too large".into());
    }
    let all: Value = match serde_json::from_slice(&bytes) {
        Ok(all) => all,
        Err(e) => return Found::Damaged(e.to_string()),
    };
    match all.get("version").map(Value::as_u64) {
        Some(Some(v)) if v > VERSION => return Found::Newer,
        Some(Some(_)) => {}
        _ => return Found::Damaged("it has no version".into()),
    }
    match Settings::deserialize(&all) {
        Ok(settings) => Found::Kept(all, Box::new(settings)),
        Err(e) => Found::Damaged(e.to_string()),
    }
}

/// Puts `from` into `into`: objects key by key, anything else in place of what was there; null is nothing.
fn merge(into: &mut Value, from: Value) {
    let Value::Object(from) = from else {
        if !from.is_null() {
            *into = from;
        }
        return;
    };
    if !into.is_object() {
        *into = Value::Object(Map::new());
    }
    if let Value::Object(into) = into {
        for (key, value) in from.into_iter().filter(|(_, v)| !v.is_null()) {
            merge(into.entry(key).or_insert(Value::Null), value);
        }
    }
}

/// Drops what is over [`MAX_AVATARS`], [`SAME_NAME`] or [`MAX_ITEMS`].
fn trim(all: &mut Value) {
    trim_avatars(all);
    trim_items(all);
}

/// When an avatar or an item was last used.
fn used(of: &Value) -> u64 {
    of.get("used").and_then(Value::as_u64).unwrap_or(0)
}

/// Leaves the [`MAX_ITEMS`] of `all`'s items dialled last.
fn trim_items(all: &mut Value) {
    let Some(items) = all.get_mut("items").and_then(Value::as_object_mut) else {
        return;
    };
    let mut order: Vec<(u64, String)> = items.iter().map(|(key, i)| (used(i), key.clone())).collect();
    order.sort_by(|a, b| b.cmp(a));
    for (_, key) in order.into_iter().skip(MAX_ITEMS) {
        items.remove(&key);
    }
}

/// Leaves [`MAX_AVATARS`] of `all`'s avatars, at most [`SAME_NAME`] of one name, those worn last.
fn trim_avatars(all: &mut Value) {
    let Some(avatars) = all.get_mut("avatars").and_then(Value::as_object_mut) else {
        return;
    };
    let name = |a: &Value| a.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
    let mut order: Vec<(u64, String, String)> =
        (avatars.iter().map(|(key, a)| (used(a), name(a), key.clone()))).collect();
    order.sort_by(|a, b| b.cmp(a));
    let mut left: Vec<String> = Vec::new();
    for (_, name, key) in order {
        if left.len() == MAX_AVATARS || left.iter().filter(|n| **n == name).count() == SAME_NAME {
            avatars.remove(&key);
        } else {
            left.push(name);
        }
    }
}

/// Why nothing was written.
enum Failed {
    /// It may work later.
    Now(String),
    /// Not in this session.
    ForGood(String),
}

/// The file and what this client last knew to be in it.
struct Store {
    folder: PathBuf,
    known: Value,
}

impl Store {
    fn path(&self) -> PathBuf {
        self.folder.join("settings.json")
    }

    /// The lock that who writes or moves the file holds; `None` if another client keeps it too long.
    fn lock(&self) -> Option<File> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.folder.join("settings.lock"))
            .ok()?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Some(file),
                Err(TryLockError::WouldBlock) if start.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => return None,
            }
        }
    }

    /// Keeps the file as `settings.<why>.json`, in place of an earlier one.
    fn put_aside(&self, why: &str) -> std::io::Result<PathBuf> {
        let aside = self.folder.join(format!("settings.{why}.json"));
        fs::rename(self.path(), &aside)?;
        Ok(aside)
    }

    /// What is kept. A file that this client can't read as settings is put aside, and nothing is kept.
    fn open(&mut self) -> Settings {
        let path = self.path();
        let (why, what) = match read(&path) {
            Found::Nothing => return Settings::default(),
            Found::Kept(all, settings) => {
                self.known = all;
                return *settings;
            }
            Found::Unreadable(e) => {
                eprintln!("civbb-client: {}: {e}; the defaults hold", path.display());
                return Settings::default();
            }
            Found::Damaged(e) => ("damaged", e),
            Found::Newer => ("newer", "a newer version of this program wrote it".into()),
        };
        let lock = self.lock();
        // Another client that started now may have put it aside already, and written a new one.
        let same = match read(&path) {
            Found::Damaged(_) => why == "damaged",
            Found::Newer => why == "newer",
            _ => false,
        };
        let aside = same.then(|| self.put_aside(why));
        unlock(lock);
        let now = match aside {
            Some(Ok(aside)) => format!("it is now {}", aside.display()),
            Some(Err(e)) => format!("and could not be put aside ({e})"),
            None => "and another client put it aside".into(),
        };
        eprintln!("civbb-client: {}: {what}; {now}, and the defaults hold", path.display());
        Settings::default()
    }

    /// Puts `changes` into the file.
    fn write(&mut self, changes: &Value) -> Result<(), Failed> {
        fs::create_dir_all(&self.folder).map_err(|e| Failed::Now(e.to_string()))?;
        let lock = self.lock();
        let written = self.write_locked(changes);
        unlock(lock);
        written
    }

    fn write_locked(&mut self, changes: &Value) -> Result<(), Failed> {
        let failed = |e: std::io::Error| Failed::Now(e.to_string());
        let path = self.path();
        let mut all = match read(&path) {
            Found::Kept(all, _) => all,
            // What this client knows is better than nothing.
            Found::Nothing => self.known.clone(),
            Found::Damaged(_) => {
                self.put_aside("damaged").map_err(failed)?;
                self.known.clone()
            }
            Found::Newer => return Err(Failed::ForGood("a newer version of this program uses the file".into())),
            Found::Unreadable(e) => return Err(Failed::Now(e)),
        };
        merge(&mut all, changes.clone());
        merge(&mut all, json!({ "version": VERSION }));
        trim(&mut all);
        let text = serde_json::to_vec_pretty(&all).map_err(|e| Failed::ForGood(e.to_string()))?;
        if text.len() as u64 > MAX_FILE {
            return Err(Failed::ForGood("the file would be too large".into()));
        }
        // A name of its own, as the lock may be missing.
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let part = format!("settings.{}.{}.part", std::process::id(), NEXT.fetch_add(1, Relaxed));
        let part = self.folder.join(part);
        let written = (File::create(&part))
            .and_then(|mut f| f.write_all(&text).and_then(|()| f.sync_all()))
            .and_then(|()| fs::rename(&part, &path));
        if written.is_err() {
            let _ = fs::remove_file(&part);
        }
        self.known = all;
        written.map_err(failed)
    }
}

fn unlock(lock: Option<File>) {
    if let Some(file) = lock {
        let _ = file.unlock();
    }
}

/// What the thread still has to write.
#[derive(Default)]
struct Pending {
    changes: Settings,
    /// When the first and the last of them came.
    since: Option<(Instant, Instant)>,
    stop: bool,
}

#[derive(Default)]
struct Shared {
    pending: Mutex<Pending>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for changes to write, or with some left from before until it is time to try again: them, and whether they are
    /// the last.
    fn gather(&self, again: bool) -> (Settings, bool) {
        let start = Instant::now();
        let mut pending = self.lock();
        while !pending.stop {
            let wait = match pending.since {
                Some((first, last)) => {
                    (QUIET.saturating_sub(last.elapsed())).min(LONGEST.saturating_sub(first.elapsed()))
                }
                None if again => RETRY.saturating_sub(start.elapsed()),
                None => Duration::from_secs(3600),
            };
            if wait.is_zero() {
                break;
            }
            let woken = self.wake.wait_timeout(pending, wait);
            pending = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
        pending.since = None;
        (std::mem::take(&mut pending.changes), pending.stop)
    }
}

/// The thread that writes; dropped, it writes what is left first.
pub(super) struct Writer {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    /// What `folder` keeps, and the thread that writes there.
    pub fn open(folder: PathBuf) -> (Settings, Writer) {
        let known = Value::Null;
        let mut store = Store { folder, known };
        let settings = store.open();
        let shared = Arc::<Shared>::default();
        let theirs = shared.clone();
        let thread = std::thread::Builder::new()
            .name("civbb-settings".into())
            .spawn(move || run(&theirs, store))
            .inspect_err(|e| eprintln!("civbb-client: settings are not kept: {e}"))
            .ok();
        (settings, Writer { shared, thread })
    }

    /// Has the change `set` makes written soon.
    pub fn change(&self, set: impl FnOnce(&mut Settings)) {
        let mut pending = self.shared.lock();
        set(&mut pending.changes);
        let now = Instant::now();
        let first = pending.since.map(|(first, _)| first);
        pending.since = Some((first.unwrap_or(now), now));
        if first.is_none() {
            self.shared.wake.notify_one();
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(shared: &Shared, mut store: Store) {
    let (mut left, mut told) = (Value::Null, String::new());
    loop {
        let (changes, stop) = shared.gather(!left.is_null());
        if changes != Settings::default() {
            merge(&mut left, serde_json::to_value(changes).unwrap_or_default());
        }
        // At the end there is no later: a virus scanner may have the file open for a moment.
        for _ in 0..if stop { 5 } else { 1 } {
            if left.is_null() {
                break;
            }
            let (e, last) = match store.write(&left) {
                Ok(()) => {
                    (left, told) = (Value::Null, String::new());
                    break;
                }
                Err(Failed::Now(e)) => (e, false),
                Err(Failed::ForGood(e)) => (e, true),
            };
            if e != told {
                eprintln!("civbb-client: settings are not kept: {}: {e}", store.path().display());
                told = e;
            }
            if last {
                return;
            }
            if stop {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        if stop {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_go_into_what_is_there_and_leave_the_rest() {
        let mut all = json!({ "volume": 0.5, "speakers": "default", "later": [1, 2], "headset": { "seated": true } });
        merge(
            &mut all,
            json!({ "volume": null, "speakers": { "device": { "id": "a" } }, "headset": { "height": 1.7, "hands": null } }),
        );
        assert_eq!(
            all,
            json!({
                "volume": 0.5,
                "speakers": { "device": { "id": "a" } },
                "later": [1, 2],
                "headset": { "seated": true, "height": 1.7 },
            })
        );
        merge(&mut all, json!({ "speakers": "default" }));
        assert_eq!(all["speakers"], "default");
    }

    #[test]
    fn the_avatars_worn_last_stay_and_few_of_one_name() {
        let mut all = json!({ "avatars": {} });
        for i in 0..150 {
            let name = if i % 2 == 0 {
                "built often".into()
            } else {
                format!("{i}")
            };
            merge(
                &mut all,
                json!({ "avatars": { format!("{i:03}"): { "name": name, "used": i } } }),
            );
        }
        trim(&mut all);
        let avatars = all["avatars"].as_object().unwrap();
        let often = avatars.keys().filter(|k| k.parse::<u32>().unwrap() % 2 == 0);
        assert_eq!(often.collect::<Vec<_>>(), ["142", "144", "146", "148"]);
        assert_eq!(avatars.len(), 75 + SAME_NAME);
        for i in 150..400 {
            merge(
                &mut all,
                json!({ "avatars": { format!("{i:03}"): { "name": format!("{i}"), "used": i } } }),
            );
        }
        trim(&mut all);
        let avatars = all["avatars"].as_object().unwrap();
        assert_eq!(avatars.len(), MAX_AVATARS);
        assert_eq!(avatars.keys().next().unwrap(), "300");
    }
}
