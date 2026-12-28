//! Compiled modules kept on disk: `blake3(wasm)` names the file, a checksum in front catches damage (ADR 0278).

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use blake3::Hash;
use wasmtime::{Engine, Module};

/// Over the module's hash too, so that the file of another module is not taken for this one.
fn checksum(key: &Hash, body: &[u8]) -> Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(key.as_bytes()).update(body);
    hasher.finalize()
}

/// The cached module, if there is a sound one; an unsound file is deleted.
pub(crate) fn read(engine: &Engine, dir: &Path, key: &Hash) -> Option<Module> {
    let path = dir.join(key.to_hex().as_str());
    let bytes = fs::read(&path).ok()?;
    let module = bytes.split_first_chunk::<32>().and_then(|(sum, body)| {
        if checksum(key, body) != Hash::from_bytes(*sum) {
            return None;
        }
        // SAFETY: the bytes are what this program's own Cranelift made (`write`, in the user's own data folder, never
        // from the network); the checksum catches damage, and wasmtime refuses another version or other settings.
        // Whoever can write that folder on purpose can replace the program as well.
        unsafe { Module::deserialize(engine, body) }.ok()
    });
    if module.is_none() {
        // Failing to delete only means compiling again; `write` renames over it.
        let _ = fs::remove_file(&path);
    }
    module
}

/// Writes the module's compiled form under a temporary name, then renames it. Failing is no error.
pub(crate) fn write(dir: &Path, key: &Hash, module: &Module) {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let Ok(body) = module.serialize() else { return };
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let temporary = dir.join(format!("{}.{}-{number}.part", key.to_hex(), std::process::id()));
    let mut bytes = checksum(key, &body).as_bytes().to_vec();
    bytes.extend(body);
    if fs::write(&temporary, bytes)
        .and_then(|()| fs::rename(&temporary, dir.join(key.to_hex().as_str())))
        .is_err()
    {
        let _ = fs::remove_file(&temporary);
    }
}
