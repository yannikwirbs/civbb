//! Bytes as lowercase hex, the text form of keys, ids and join tokens between hub, node and client.

use std::fmt::Write;

/// The bytes' lowercase hex.
pub fn encode(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, b| {
            let _ = write!(text, "{b:02x}");
            text
        })
}

/// The bytes of exactly their lowercase hex, so that equal bytes have one text.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|&[high, low]| Some(digit(high)? << 4 | digit(low)?))
        .collect()
}

/// [`decode`] for exactly `N` bytes.
pub fn array<const N: usize>(text: &str) -> Option<[u8; N]> {
    decode(text)?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_one_text_of_the_bytes_is_read() {
        assert_eq!(encode(&[0, 0xa5, 0xff]), "00a5ff");
        assert_eq!(array("00a5ff"), Some([0, 0xa5, 0xff]));
        assert_eq!(array::<2>("00a5ff"), None);
        for bad in ["0", "0A", "0g", " 0", "\u{e4}"] {
            assert_eq!(decode(bad), None, "{bad:?}");
        }
    }
}
