//! Compiled modules kept on disk.

use std::fs;
use std::path::{Path, PathBuf};

use civbb_script_host::{Actor, Frame, Host, Scene};

use crate::{module, patient};

fn answer(number: u32) -> Vec<u8> {
    module(&[], &format!(r#"(func (export "update") i32.const {number} drop)"#))
}

fn file(dir: &Path, wasm: &[u8]) -> PathBuf {
    dir.join(blake3::hash(wasm).to_hex().as_str())
}

#[test]
fn a_compiled_module_comes_from_the_cache() {
    let dir = std::env::temp_dir().join(format!("civbb-script-cache-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let host = Host::new(patient()).unwrap();
    let wasm = module(&[], r#"(func (export "update") unreachable)"#);
    let from_cache = || {
        let loaded = host.load(&wasm, Some(&dir)).unwrap();
        let mut actor = Actor::new(&host, &loaded, Scene::default(), 0).unwrap();
        actor.update(Frame::default());
        assert!(actor.stopped().is_some(), "the module that was asked for runs");
        loaded.from_cache
    };
    assert!(!from_cache());
    assert!(from_cache());
    let path = file(&dir, &wasm);
    let sound = fs::read(&path).unwrap();

    let mut flipped = sound.clone();
    flipped[sound.len() / 2] ^= 1;
    // Another module's sound file under this one's name.
    host.load(&answer(1), Some(&dir)).unwrap();
    let other = fs::read(file(&dir, &answer(1))).unwrap();
    // A sound checksum over what wasmtime did not make.
    let mut hasher = blake3::Hasher::new();
    hasher.update(blake3::hash(&wasm).as_bytes()).update(b"no code");
    let foreign = [hasher.finalize().as_bytes(), &b"no code"[..]].concat();
    for damaged in [&sound[..sound.len() - 1], &sound[..16], &flipped, &other, &foreign, b""] {
        fs::write(&path, damaged).unwrap();
        assert!(!from_cache());
        assert!(from_cache());
    }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "no temporary file stays");

    // A cache that cannot be written is no error: here its folder is a file.
    assert!(!host.load(&wasm, Some(&path)).unwrap().from_cache);
    fs::remove_dir_all(&dir).unwrap();
}
