//! The bounded little-endian reader and writer every message is built on: lengths are checked before anything is read or allocated.

/// Why bytes are not a message. Decoding never panics; every failure is one of these.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The input ended inside a field.
    #[error("{0}: input ends early")]
    Truncated(&'static str),
    /// A length or count over its bound.
    #[error("{what}: length {len} over the limit {max}")]
    TooLong {
        /// The field.
        what: &'static str,
        /// The length the input states.
        len: u64,
        /// The bound.
        max: usize,
    },
    /// A tag no variant has.
    #[error("{what}: unknown tag {tag}")]
    UnknownTag {
        /// The enum.
        what: &'static str,
        /// The tag read.
        tag: u8,
    },
    /// A string that is not UTF-8.
    #[error("{0}: not UTF-8")]
    Utf8(&'static str),
    /// A varint over 32 bits or longer than needed (encodings are canonical).
    #[error("{0}: varint over 32 bits or not minimal")]
    Varint(&'static str),
    /// Bits or values a field may not hold.
    #[error("{0}: invalid")]
    Invalid(&'static str),
    /// Bytes after the message.
    #[error("{0} bytes after the message")]
    Trailing(usize),
}

/// Reads fields from a byte slice, refusing lengths over their bound before taking the bytes.
pub struct Reader<'a> {
    buf: &'a [u8],
}

impl<'a> Reader<'a> {
    /// A reader over `buf`.
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf }
    }

    /// The next `n` bytes.
    pub fn bytes(&mut self, n: usize, what: &'static str) -> Result<&'a [u8], Error> {
        if self.buf.len() < n {
            return Err(Error::Truncated(what));
        }
        let (head, rest) = self.buf.split_at(n);
        self.buf = rest;
        Ok(head)
    }

    /// The next `N` bytes as an array.
    pub fn array<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N], Error> {
        let mut array = [0; N];
        array.copy_from_slice(self.bytes(N, what)?);
        Ok(array)
    }

    /// One byte.
    pub fn u8(&mut self, what: &'static str) -> Result<u8, Error> {
        Ok(self.bytes(1, what)?[0])
    }

    /// A little-endian `u16`.
    pub fn u16(&mut self, what: &'static str) -> Result<u16, Error> {
        let b = self.bytes(2, what)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    /// A little-endian `u32`.
    pub fn u32(&mut self, what: &'static str) -> Result<u32, Error> {
        let b = self.bytes(4, what)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A little-endian `u64`.
    pub fn u64(&mut self, what: &'static str) -> Result<u64, Error> {
        let mut b = [0; 8];
        b.copy_from_slice(self.bytes(8, what)?);
        Ok(u64::from_le_bytes(b))
    }

    /// An unsigned LEB128 varint of at most 32 bits in its shortest form.
    pub fn varint(&mut self, what: &'static str) -> Result<u32, Error> {
        let mut value = 0u64;
        for i in 0..5 {
            let byte = self.u8(what)?;
            value |= u64::from(byte & 0x7f) << (7 * i);
            if byte & 0x80 == 0 {
                // A zero last byte after the first is a longer form of a shorter encoding.
                if (i > 0 && byte == 0) || value > u64::from(u32::MAX) {
                    return Err(Error::Varint(what));
                }
                return Ok(value as u32);
            }
        }
        Err(Error::Varint(what))
    }

    /// A varint length, refused when over `max`.
    pub fn len(&mut self, max: usize, what: &'static str) -> Result<usize, Error> {
        let len = self.varint(what)?;
        if len as usize > max {
            return Err(Error::TooLong {
                what,
                len: len.into(),
                max,
            });
        }
        Ok(len as usize)
    }

    /// Length-prefixed bytes of at most `max`.
    pub fn blob(&mut self, max: usize, what: &'static str) -> Result<&'a [u8], Error> {
        let len = self.len(max, what)?;
        self.bytes(len, what)
    }

    /// A length-prefixed UTF-8 string of at most `max` bytes.
    pub fn str(&mut self, max: usize, what: &'static str) -> Result<&'a str, Error> {
        std::str::from_utf8(self.blob(max, what)?).map_err(|_| Error::Utf8(what))
    }

    /// Bytes not read yet.
    pub fn remaining(&self) -> usize {
        self.buf.len()
    }

    /// Fails unless every byte was read.
    pub fn finish(self) -> Result<(), Error> {
        match self.buf.len() {
            0 => Ok(()),
            n => Err(Error::Trailing(n)),
        }
    }
}

/// Appends a little-endian `u16`.
pub fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Appends a little-endian `u32`.
pub fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Appends a little-endian `u64`.
pub fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Appends a varint in its shortest form.
pub fn put_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Appends length-prefixed bytes. Panics over `max`: the sender built a message no receiver accepts.
pub fn put_blob(out: &mut Vec<u8>, bytes: &[u8], max: usize, what: &str) {
    assert!(bytes.len() <= max, "{what}: {} bytes over the limit {max}", bytes.len());
    put_varint(out, bytes.len() as u32);
    out.extend_from_slice(bytes);
}
