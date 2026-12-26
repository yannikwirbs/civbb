//! What the start screen keeps in the client's data folder: the key of this device, by which hubs know the account, and the address of
//! the hub used last. The key is a secret: whoever has it is that person.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use civbb_protocol::hex;
use civbb_ui::form::LETTERS;
use quinn::rustls::crypto::ring::default_provider;

/// The key's file.
pub const KEY: &str = "device.key";
/// The file with the hub's address.
const HUB: &str = "hub.txt";
/// The folder for others' avatars.
const AVATARS: &str = "avatars";

/// Where others' avatars are kept.
pub fn avatars(folder: &Path) -> PathBuf {
    folder.join(AVATARS)
}

/// The address of the hub used last.
pub fn hub(folder: &Path) -> Option<String> {
    let mut text = String::new();
    let file = fs::File::open(folder.join(HUB)).ok()?;
    file.take(4 * LETTERS as u64).read_to_string(&mut text).ok()?;
    let address = text.trim();
    (!address.is_empty()).then(|| address.to_owned())
}

/// Keeps `address` as that. Without it the player types it again, so a failure is only told.
pub fn keep_hub(folder: &Path, address: &str) {
    if let Err(e) = fs::write(folder.join(HUB), address) {
        eprintln!("civbb-client: {}: {e}", folder.join(HUB).display());
    }
}

/// The file with this device's key, as [`civbb_hub_client::device_key`] reads it; made if there is none, for its owner only. One that is
/// there is never replaced, whatever is in it: with it an account would be gone.
pub fn key(folder: &Path) -> Result<PathBuf, String> {
    let path = folder.join(KEY);
    make(folder, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

fn make(folder: &Path, path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = match options.open(path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(()),
        file => file?,
    };
    let mut seed = [0; 32];
    let random = default_provider().secure_random;
    (random.fill(&mut seed)).map_err(|_| std::io::Error::other("no random numbers"))?;
    file.write_all(hex::encode(&seed).as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use civbb_hub_client::device_key;

    use super::*;

    #[test]
    fn the_key_is_made_once_and_never_replaced() {
        let folder = std::env::temp_dir().join(format!("civbb-start-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        assert_eq!(hub(&folder), None);
        let first = device_key(&key(&folder).unwrap()).unwrap();
        assert_eq!(device_key(&key(&folder).unwrap()).unwrap(), first);
        keep_hub(&folder, "https://hub.example.org");
        assert_eq!(hub(&folder).as_deref(), Some("https://hub.example.org"));

        fs::write(folder.join(KEY), "damaged").unwrap();
        let path = key(&folder).unwrap();
        assert!(device_key(&path).unwrap_err().contains("not an account's key"));
        assert_eq!(fs::read_to_string(path).unwrap(), "damaged");
        fs::remove_dir_all(&folder).unwrap();
    }
}
