//! The key the hub signs join tokens with: a file of its own beside the database, made once and read by nobody else.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

use civbb_protocol::hex;
use civbb_protocol::token::SigningKey;

use crate::credentials;
use crate::error::Error;

/// Its name in the data folder.
const JOIN: &str = "join.key";

/// The hub's key for join tokens, kept in the folder `data`; a new one if there is none yet.
pub fn join(data: &Path) -> Result<SigningKey, Error> {
    let path = data.join(JOIN);
    let wrong = |why: String| Error::Internal(format!("{}: {why}", path.display()));
    match fs::read_to_string(&path) {
        Ok(text) => {
            let seed = hex::array(text.trim());
            // Never replaced by itself: every node would have to learn the new one.
            let seed = seed.ok_or_else(|| wrong("damaged; without the file the hub makes a new key".into()))?;
            return Ok(SigningKey::from_bytes(&seed));
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(wrong(e.to_string())),
    }
    let seed: [u8; 32] = credentials::random()?;
    let mut new = fs::OpenOptions::new();
    new.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    let written = new.open(&path).and_then(|mut file| {
        file.write_all(hex::encode(&seed).as_bytes())?;
        file.sync_all()
    });
    written.map_err(|e| wrong(e.to_string()))?;
    Ok(SigningKey::from_bytes(&seed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_stays_and_a_damaged_one_is_not_replaced() {
        let data = std::env::temp_dir().join(format!("civbb-hub-key-{}", std::process::id()));
        fs::create_dir_all(&data).unwrap();
        let key = join(&data).unwrap();
        assert_eq!(join(&data).unwrap(), key);
        let text = fs::read_to_string(data.join(JOIN)).unwrap();
        fs::write(data.join(JOIN), &text[1..]).unwrap();
        let damaged = join(&data).map(|_| ()).unwrap_err().to_string();
        assert!(
            damaged.contains("damaged") && !damaged.contains(&text[1..]),
            "{damaged}"
        );
        fs::remove_dir_all(&data).unwrap();
    }
}
