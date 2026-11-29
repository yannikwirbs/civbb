//! Messages on a reliable stream: each one prefixed by its varint length, at most `MAX_FRAME` bytes.

use crate::message::Message;
use crate::wire::{Error, Reader, put_varint};

/// Longest message on a stream. A receiver refuses a longer stated length before buffering its bytes.
pub const MAX_FRAME: usize = 16 * 1024;

/// The message with its length prefix. Panics over `MAX_FRAME` (a bug in the sender).
pub fn encode<M: Message>(m: &M) -> Vec<u8> {
    let body = m.encode();
    assert!(
        body.len() <= MAX_FRAME,
        "frame of {} bytes over the limit {MAX_FRAME}",
        body.len()
    );
    let mut out = Vec::with_capacity(body.len() + 3);
    put_varint(&mut out, body.len() as u32);
    out.extend_from_slice(&body);
    out
}

/// The first message in `buf` and the bytes it took, or `None` while `buf` holds only part of it.
///
/// A length over `MAX_FRAME` fails as soon as its prefix is read, so a stream never buffers more than one frame.
pub fn decode<M: Message>(buf: &[u8]) -> Result<Option<(M, usize)>, Error> {
    let mut r = Reader::new(buf);
    let len = match r.len(MAX_FRAME, "frame") {
        Err(Error::Truncated(_)) => return Ok(None),
        other => other?,
    };
    let head = buf.len() - r.remaining();
    match r.bytes(len, "frame") {
        Ok(body) => Ok(Some((M::decode(body)?, head + len))),
        Err(Error::Truncated(_)) => Ok(None),
        Err(e) => Err(e),
    }
}
