//! Where this PC keeps what belongs to the player: a folder of the user's own, not the one the client was started from.

use std::path::{Path, PathBuf};

/// The folder unless `--data` says another; it may not exist yet. `None` for a user without such a place.
pub fn folder() -> Option<PathBuf> {
    let (base, below) = if cfg!(windows) {
        ("LOCALAPPDATA", "CIVBB/client")
    } else {
        ("HOME", ".local/share/civbb/client")
    };
    let base = std::env::var_os(base).filter(|v| !v.is_empty())?;
    Some(Path::new(&base).join(below))
}
