//! Decoding a stranger's package root takes no more memory than its limit, whatever the root holds, and real avatars stay far
//! below that limit (ADR 0188). A measuring global allocator, so it has a file of its own; it counts per thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

use civbb_format::meta::Meta;
use civbb_format::package::Manifest;
use civbb_format::{Document, ReadLimits, cbor};
use serde_json::{Value, json};

#[allow(dead_code)]
#[path = "hostile/avatar.rs"]
mod avatar;

/// The system allocator, measuring what the current thread holds.
struct Measuring;

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

fn add(bytes: isize) {
    let _ = LIVE.try_with(|live| {
        live.set(live.get() + bytes);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(live.get())));
    });
}

// SAFETY: forwards every call unchanged to the system allocator; the counts are const-initialised thread locals, which never
// allocate.
unsafe impl GlobalAlloc for Measuring {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size() as isize);
        // SAFETY: the caller upholds `alloc`'s contract, passed on as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        add(-(layout.size() as isize));
        // SAFETY: the caller upholds `dealloc`'s contract, passed on as is.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // Both live while the block moves.
        add(new_size as isize);
        // SAFETY: the caller upholds `realloc`'s contract, passed on as is.
        let new = unsafe { System.realloc(ptr, layout, new_size) };
        add(-(layout.size() as isize));
        new
    }
}

#[global_allocator]
static GLOBAL: Measuring = Measuring;

/// The most that `f` allocated at any time, and its result.
fn peak<T>(f: impl FnOnce() -> T) -> (usize, T) {
    let before = LIVE.get();
    PEAK.set(before);
    let value = f();
    ((PEAK.get() - before) as usize, value)
}

/// What the limit does not count: 1 MiB for a list before its first element, and an error's text.
const UNCOUNTED: usize = (1 << 20) + (1 << 10);

fn decode(root: &[u8], memory: usize) -> Result<Document, cbor::CborError> {
    cbor::from_slice(root, usize::MAX, memory)
}

/// An avatar with every kind of list that a document has.
fn everything() -> Value {
    let mut a = avatar::everything();
    a.avatar_mut().unwrap().meta = Some(Meta::default());
    let mut a = serde_json::to_value(a).unwrap();
    let mut push = |list: &str, v: Value| {
        let list = a.pointer_mut(list).unwrap_or_else(|| panic!("no {list}"));
        list.as_array_mut().unwrap().push(v);
    };
    let actions = "/animator/layers/0/state_machine/states/0/actions";
    push(
        actions,
        json!({"type": "entries", "owner_only": false, "ops": [{"type": "set", "param": 0, "value": 1.0}]}),
    );
    push(
        actions,
        json!({"type": "pose_source", "parts": [{"part": "head", "source": "animation"}]}),
    );
    push(
        actions,
        json!({"type": "audio", "source": 0, "clip": {"clips": [0], "order": {"type": "cycle"}, "if_stopped": false},
            "stop_on_enter": false, "play_on_enter": true, "delay": 0.0, "stop_on_exit": false, "play_on_exit": false}),
    );
    push(
        "/audio/sources",
        json!({"node": 0, "play_on_active": true, "looping": true, "volume": 1.0, "pitch": 1.0, "spatial_blend": 1.0,
            "rolloff": {"type": "curve", "points": [[0.0, 1.0]]}, "min_distance": 1.0, "max_distance": 9.0, "doppler": 0.0}),
    );
    let bind = json!([{"mesh": 0, "shape": 0, "weight": 1.0}]);
    let range = json!({"input_max": 90.0, "output_scale": 1.0});
    a["role"]["face"]["eyes"] = json!({
        "driver": {"type": "shapes", "up": bind, "down": bind, "left": bind, "right": bind},
        "horizontal_inner": range, "horizontal_outer": range, "vertical_down": range, "vertical_up": range});
    a
}

/// Where a hostile list may stand: one pointer for each kind of list in `v`, and an unknown field `junk` for each kind of
/// tagged enum.
fn places(v: &Value, at: &str, kind: &str, seen: &mut BTreeSet<String>, out: &mut Vec<String>) {
    match v {
        Value::Array(list) => {
            if seen.insert(kind.to_owned()) {
                out.push(at.to_owned());
            }
            for (i, x) in list.iter().enumerate().take(12) {
                places(x, &format!("{at}/{i}"), &format!("{kind}/*"), seen, out);
            }
        }
        Value::Object(fields) => {
            let tag = fields.get("type").and_then(Value::as_str);
            let kind = format!("{kind}{}", tag.unwrap_or_default());
            if tag.is_some() && seen.insert(format!("{kind}/junk")) {
                out.push(format!("{at}/junk"));
            }
            for (k, x) in fields {
                places(x, &format!("{at}/{k}"), &format!("{kind}/{k}"), seen, out);
            }
        }
        _ => {}
    }
}

/// The root `document` with a list of `n` times the CBOR item `element` at `place`.
fn root_with(document: &Value, place: &str, element: &[u8], n: usize) -> Vec<u8> {
    const HERE: &str = "the list goes here";
    let mut document = document.clone();
    let (parent, field) = place.rsplit_once('/').unwrap();
    match document.pointer_mut(parent).unwrap() {
        Value::Array(a) => a[field.parse::<usize>().unwrap()] = HERE.into(),
        parent => parent[field] = HERE.into(),
    }
    let bytes = cbor::to_vec(&document);
    let marker = cbor::to_vec(&HERE);
    let at = bytes.windows(marker.len()).position(|w| w == marker).unwrap();
    let mut root = bytes[..at].to_vec();
    root.push(0x9a);
    root.extend((n as u32).to_be_bytes());
    root.extend(element.repeat(n));
    root.extend(&bytes[at + marker.len()..]);
    root
}

/// Every list of a document, and unknown lists in its tagged enums, filled with half a million of the smallest items there are,
/// or half a megabyte of the element it should hold. Each decodes within half, and four fifths, of the memory it would like to take.
#[test]
fn no_list_of_a_root_takes_more_memory_than_allowed() {
    let mut document = everything();
    decode(&cbor::to_vec(&document), usize::MAX).unwrap();
    let mut lists = Vec::new();
    places(&document, "", "", &mut BTreeSet::new(), &mut lists);
    assert!(lists.len() > 80, "{} lists", lists.len());
    // Trees in trees, whose tags are read again at every level.
    let children = lists.iter().find(|l| l.ends_with("/motion/children")).unwrap();
    let child = document.pointer_mut(&format!("{children}/0")).unwrap();
    for _ in 0..12 {
        let inner = child.clone();
        child["motion"] =
            json!({"type": "blend_tree", "kind": {"type": "direct"}, "children": [inner], "normalize": true});
    }
    let threads = 4;
    let run = |part: &[String]| {
        part.iter()
            .map(|l| fill(&document, l))
            .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    };
    let (whole, bounded) = std::thread::scope(|s| {
        let parts: Vec<_> = lists
            .chunks(lists.len().div_ceil(threads))
            .map(|p| s.spawn(move || run(p)))
            .collect();
        (parts.into_iter().map(|p| p.join().unwrap())).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    });
    println!(
        "{} lists, {whole} roots decoded, {bounded} refused for memory",
        lists.len()
    );
    assert!(whole > 80 && bounded > 500, "{whole} decoded, {bounded} refused");
}

/// Fills the list at `place`; how many roots decoded without a limit, and how often one was refused for a lower limit.
fn fill(document: &Value, place: &str) -> (usize, usize) {
    // Nothing, false, 0, no text, a text of one byte, no list, no map; lists and maps that open the next one, each stating a
    // length that serde allocates 1 MiB for.
    let mut elements: Vec<Vec<u8>> = [
        &b"\xf6"[..],
        b"\xf4",
        b"\0",
        b"\x60",
        b"\x61a",
        b"\x80",
        b"\xa0",
        b"\x99\x80\0",
        b"\xb9\x40\0\x61k",
    ]
    .map(<[u8]>::to_vec)
    .to_vec();
    // Lists in lists.
    elements.push([&[0x81; 20][..], &[0x80]].concat());
    if let Some(own) = document.pointer(&format!("{place}/0")) {
        elements.push(cbor::to_vec(own));
    }
    let (mut whole, mut bounded) = (0, 0);
    for element in elements {
        let n = if element.len() < 3 {
            1 << 19
        } else {
            (1 << 19) / element.len()
        };
        let root = root_with(document, place, &element, n);
        let (free, result) = peak(|| decode(&root, usize::MAX));
        whole += usize::from(result.is_ok());
        drop(result);
        for limit in [free / 2, free / 5 * 4] {
            let (held, result) = peak(|| decode(&root, limit));
            let what = format!("{place}: {n} times {:02x?}", &element[..element.len().min(8)]);
            assert!(held <= limit + UNCOUNTED, "{what}: {held} B with a limit of {limit}");
            if free > limit + UNCOUNTED {
                assert!(result.is_err(), "{what}: {free} B taken with a limit of {limit}");
                bounded += 1;
            }
        }
    }
    (whole, bounded)
}

/// The review's case (#250): a byte in the root, 24 in memory and up to three times that while the list grows.
#[test]
fn a_root_of_empty_tags_is_refused_before_it_fills_memory() {
    let limits = ReadLimits::default();
    let document = serde_json::to_value(avatar::everything()).unwrap();
    let root = root_with(&document, "/contacts/senders/0/tags", b"\x60", 16 << 20);
    let (held, result) = peak(|| decode(&root, limits.max_decoded_bytes));
    assert!(held <= limits.max_decoded_bytes + UNCOUNTED, "{held} B");
    let error = result.unwrap_err().to_string();
    assert!(error.contains("more memory than allowed"), "{error}");
}

/// Maps allocate room for 11 entries for their first.
#[test]
fn maps_take_no_more_memory_than_allowed() {
    let n = 1 << 17;
    let mut bytes = vec![0x9a];
    bytes.extend((n as u32).to_be_bytes());
    bytes.extend(b"\xa1\x60\0".repeat(n));
    let read = |limit| cbor::from_slice::<Vec<BTreeMap<String, u32>>>(&bytes, usize::MAX, limit);
    let (free, all) = peak(|| read(usize::MAX));
    assert_eq!(all.unwrap().len(), n);
    let (held, result) = peak(|| read(free / 2));
    assert!(
        result.is_err() && held <= free / 2 + UNCOUNTED,
        "{held} B, {free} B without a limit"
    );
}

/// The least memory limit, to 1 MiB, with which `root` decodes.
fn need(root: &[u8]) -> usize {
    let (mut low, mut high) = (0, 1 << 10);
    while high - low > 1 {
        let middle = (low + high) / 2;
        if decode(root, middle << 20).is_ok() {
            high = middle;
        } else {
            low = middle;
        }
    }
    high << 20
}

/// As large as the largest real avatar before it is compiled (35 MB, #250), with 35,000 curves (a real one plays
/// 6,831, ADR 0179) and 5,000 states: half of what is allowed is enough.
#[test]
fn a_large_avatar_stays_far_below_the_limits() {
    let mut a = civbb_corpus::generate(&civbb_corpus::Spec {
        sides: 48,
        rings: 32,
        shape_keys: 250,
        ..civbb_corpus::bloated()
    });
    let curves: usize = a.clips.iter().map(|c| c.curves.len()).sum();
    a.clips = vec![a.clips; 35_000 / curves].concat();
    let machines = &mut a.animator.as_mut().unwrap().layers;
    let states: usize = machines.iter().map(|l| l.state_machine.states.len()).sum();
    *machines = vec![machines.clone(); 5_000 / states].concat();
    let limits = ReadLimits::default();
    let root = cbor::to_vec(&a);
    let need = need(&root);
    println!("root {} MB, needs {} MB", root.len() >> 20, need >> 20);
    assert!(root.len() > 34 << 20, "{} B", root.len());
    assert!(root.len() * 3 < limits.max_root_bytes, "{} B", root.len());
    assert!(need * 2 < limits.max_decoded_bytes, "{need} B");
    assert_eq!(decode(&root, limits.max_decoded_bytes).unwrap(), a);
}

/// What the packages in `corpus/local`, or in the folder `CIVBB_PACKAGES`, take of the limits. Signatures are not checked.
/// `cargo test --release -p civbb-client --test decode -- --ignored --nocapture local`
#[test]
#[ignore = "reads local avatars"]
fn local_packages_stay_far_below_the_limits() {
    let folder = std::env::var("CIVBB_PACKAGES")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/local").into());
    let limits = ReadLimits::default();
    let (mut folders, mut read, mut close) = (vec![folder], 0, Vec::new());
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap_or_else(|e| panic!("{folder}: {e}")) {
            let path = entry.unwrap().path();
            let name = path.display().to_string();
            if path.is_dir() {
                folders.push(name);
            } else if path.extension().is_some_and(|x| x == "civpkg") {
                let Some(root) = root_of(&path) else {
                    println!("{name}: not a package of format {}", civbb_format::FORMAT_VERSION);
                    continue;
                };
                let start = Instant::now();
                let (held, result) = peak(|| decode(&root, usize::MAX));
                let took = start.elapsed();
                if let Err(e) = &result {
                    println!("{name}: {e}");
                    continue;
                }
                drop(result);
                let need = need(&root);
                read += 1;
                println!(
                    "{name}: root {:.1} MB, held {:.1} MB, needs a limit of {} MiB, {took:.0?}",
                    root.len() as f64 / 1e6,
                    held as f64 / 1e6,
                    need >> 20
                );
                if root.len() * 3 > limits.max_root_bytes || need * 3 > limits.max_decoded_bytes {
                    close.push(name);
                }
            }
        }
    }
    println!("{read} packages");
    assert!(read > 0 && close.is_empty(), "over a third of a limit: {close:?}");
}

/// The root of a package of this format.
fn root_of(package: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(package).unwrap();
    let manifest_end = 16 + u32::from_le_bytes(bytes.get(12..16)?.try_into().unwrap()) as usize;
    let manifest: Manifest = cbor::from_slice(bytes.get(16..manifest_end)?, usize::MAX, usize::MAX).ok()?;
    let mut at = manifest_end + 64;
    for blob in &manifest.blobs {
        let end = at + blob.size as usize;
        if blob.id == manifest.header.root && manifest.header.format_version == civbb_format::FORMAT_VERSION {
            return Some(bytes.get(at..end)?.to_vec());
        }
        at = end;
    }
    None
}
