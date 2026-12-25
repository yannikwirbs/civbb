//! What proves who somebody is (ADR 0201): challenges, signatures of device keys, session tokens, invite codes.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use civbb_protocol::hex::{array as unhex, encode as hex};
use ed25519_dalek::{Signature, VerifyingKey};

use crate::error::Error;

/// Seconds in which a challenge must come back signed.
pub const CHALLENGE_LIFE: i64 = 60;
/// Used challenges remembered at once; each needs a valid signature and is forgotten when it expires.
const SPENT: usize = 100_000;
/// Crockford's base 32: no I, L, O or U, which people misread.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Issues challenges and takes each back once. Nothing is stored for one until it comes back with a valid signature: the text
/// carries its own expiry and a keyed hash, so asking for many costs the hub no memory.
pub struct Challenges {
    /// New at every start, which ends the challenges given out before.
    key: [u8; 32],
    /// The nonces of used challenges, with their expiry.
    spent: Mutex<HashMap<[u8; 16], i64>>,
}

impl Challenges {
    /// With a fresh key.
    pub fn new() -> Result<Self, Error> {
        Ok(Challenges {
            key: random()?,
            spent: Mutex::default(),
        })
    }

    fn mac(&self, nonce: &[u8; 16], expires: i64) -> blake3::Hash {
        let mut data = [0; 24];
        data[..16].copy_from_slice(nonce);
        data[16..].copy_from_slice(&expires.to_be_bytes());
        blake3::keyed_hash(&self.key, &data)
    }

    /// A new challenge: nonce, expiry and their keyed hash, as hex.
    pub fn issue(&self, now: i64) -> Result<String, Error> {
        let (nonce, expires) = (random()?, now + CHALLENGE_LIFE);
        let mac = self.mac(&nonce, expires);
        Ok(hex(&nonce) + &hex(&expires.to_be_bytes()) + &hex(mac.as_bytes()))
    }

    /// Whether `text` is a challenge of this hub that has not expired and was not used; from now on it is.
    pub fn spend(&self, text: &str, now: i64) -> bool {
        let Some(bytes) = unhex::<56>(text) else { return false };
        let (mut nonce, mut expires, mut mac) = ([0; 16], [0; 8], [0; 32]);
        nonce.copy_from_slice(&bytes[..16]);
        expires.copy_from_slice(&bytes[16..24]);
        mac.copy_from_slice(&bytes[24..]);
        let expires = i64::from_be_bytes(expires);
        // `Hash` compares in constant time.
        if self.mac(&nonce, expires) != blake3::Hash::from_bytes(mac) || expires <= now {
            return false;
        }
        let mut spent = self.spent.lock().unwrap_or_else(PoisonError::into_inner);
        spent.retain(|_, expires| *expires > now);
        spent.len() < SPENT && spent.insert(nonce, expires).is_none()
    }
}

/// What a device signs to get a session: a purpose, the hub it means, the challenge.
pub fn sign_in_message(host: &str, challenge: &str) -> String {
    format!("civbb-hub sign in v1\n{host}\n{challenge}")
}

/// What a device signs to become the first of a new account. Lines cannot run into each other: a host and a valid name
/// hold no line break, a challenge is checked to be hex, and the code is last.
pub fn register_message(host: &str, challenge: &str, name: &str, invite: &str) -> String {
    format!("civbb-hub new account v1\n{host}\n{challenge}\n{name}\n{invite}")
}

/// What a device signs that wants to be added to the account called `name`, which holds no line break.
pub fn new_device_message(host: &str, challenge: &str, name: &str) -> String {
    format!("civbb-hub new device v1\n{host}\n{challenge}\n{name}")
}

/// Whether `signature` is `public_key`'s over `message`, both in lowercase hex. Strict: keys and signatures that fit
/// several messages are refused.
pub fn signed(public_key: &str, signature: &str, message: &str) -> bool {
    let key = unhex(public_key).and_then(|k| VerifyingKey::from_bytes(&k).ok());
    let signature = unhex(signature).map(|s| Signature::from_bytes(&s));
    (key.zip(signature)).is_some_and(|(k, s)| k.verify_strict(message.as_bytes(), &s).is_ok())
}

/// A new session token: 256 random bits.
pub fn token() -> Result<String, Error> {
    Ok(hex(&random::<32>()?))
}

/// A new id for an account or a device.
pub fn id() -> Result<String, Error> {
    Ok(hex(&random::<16>()?))
}

/// A new invite code: 80 random bits as `XXXX-XXXX-XXXX-XXXX`.
pub fn invite() -> Result<String, Error> {
    Ok(letters(&random::<16>()?))
}

/// A new code for a device to show: 40 random bits as `XXXX-XXXX`. Short, as people type it within minutes, and it tells a
/// request but proves nothing.
pub fn device_code() -> Result<String, Error> {
    Ok(letters(&random::<8>()?))
}

/// A letter for each byte, in groups of four.
fn letters(random: &[u8]) -> String {
    let letters: Vec<char> = (random.iter())
        .map(|b| char::from(ALPHABET[usize::from(b % 32)]))
        .collect();
    let groups: Vec<String> = letters.chunks(4).map(String::from_iter).collect();
    groups.join("-")
}

/// What is stored of a session token. A plain hash is enough for a random secret of this length.
pub fn token_hash(token: &str) -> String {
    hex(blake3::hash(token.as_bytes()).as_bytes())
}

/// What is stored of any code that people type, the same however somebody typed it.
pub fn invite_hash(code: &str) -> String {
    let plain: String = (code.chars().filter(|c| !matches!(c, '-' | ' ')))
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect();
    token_hash(&plain)
}

/// `N` random bytes.
pub fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_challenge_counts_once_in_its_time_and_unaltered() {
        let ours = Challenges::new().unwrap();
        let text = ours.issue(1000).unwrap();
        assert!(!ours.spend(&text, 1000 + CHALLENGE_LIFE), "expired");
        assert!(!Challenges::new().unwrap().spend(&text, 1000), "another hub's");
        for i in 0..text.len() {
            let mut other = text.clone().into_bytes();
            other[i] = if other[i] == b'0' { b'1' } else { b'0' };
            assert!(!ours.spend(&String::from_utf8(other).unwrap(), 1000), "altered at {i}");
        }
        assert!(!ours.spend(&text.to_uppercase(), 1000) && !ours.spend(&text[2..], 1000));
        assert!(ours.spend(&text, 1000 + CHALLENGE_LIFE - 1));
        assert!(!ours.spend(&text, 1000 + CHALLENGE_LIFE - 1), "used");

        // Used ones are forgotten when they could not come back anyway.
        assert!(ours.spend(&ours.issue(2000).unwrap(), 2000));
        assert_eq!(ours.spent.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_code_is_the_same_however_it_is_typed() {
        let code = invite().unwrap();
        assert_eq!(code.len(), 19);
        let plain = code.replace('-', "");
        assert!(plain.bytes().all(|c| ALPHABET.contains(&c)), "{code}");
        let sloppy = plain.to_lowercase().replace('0', "o").replace('1', "l");
        assert_eq!(invite_hash(&sloppy), invite_hash(&code));
        assert_ne!(invite_hash(&invite().unwrap()), invite_hash(&code));
    }

    #[test]
    fn keys_that_fit_any_message_are_refused() {
        // The neutral point as key and R with s = 0 passes the plain equation for every message.
        let neutral = format!("01{}", "00".repeat(31));
        assert!(!signed(&neutral, &format!("{neutral}{}", "00".repeat(32)), "anything"));
    }
}
