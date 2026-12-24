//! CBOR encoding, and decoding of untrusted input within a bound on the memory it takes (ADR 0188).

use std::fmt;

use serde::Serialize;
use serde::de::value::BorrowedStrDeserializer;
use serde::de::{DeserializeOwned, DeserializeSeed, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};

/// Maximum nesting depth accepted when decoding; deep nesting is a stack-exhaustion vector.
pub const MAX_DEPTH: usize = 64;

/// Longest accepted text in bytes: error messages may quote one, before anything is charged for the copy.
const MAX_TEXT: usize = 1 << 20;
/// serde allocates at most this much for the length a list states; past it the list doubles as it fills.
const PREALLOCATED: usize = 1 << 20;
/// What the allocator adds to a block: its header and rounding.
const BLOCK: usize = 32;
/// Entries in a node of a `BTreeMap`, which is allocated whole.
const NODE: usize = 11;
/// serde reads an internally tagged enum (`#[serde(tag = "type")]`) into a tree of its own first, and builds the type from
/// that, out of our sight. This is for an item of the tree: its place in the copy of its enum, 32 bytes,
/// and its share of the finished value (a test below checks the types that lists there hold).
const BUFFERED: usize = 128;

/// CBOR encode or decode failure.
#[derive(Debug, thiserror::Error)]
#[error("cbor: {0}")]
pub struct CborError(String);

impl serde::de::Error for CborError {
    fn custom<T: fmt::Display>(message: T) -> Self {
        Self(message.to_string())
    }
}

/// Encodes `value` as CBOR.
pub fn to_vec<T: Serialize>(value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::into_writer(value, &mut out).expect("writing CBOR to a Vec cannot fail");
    out
}

/// Decodes what [`to_vec`] wrote. Refuses input longer than `max_len`, nested deeper than [`MAX_DEPTH`], or whose value takes
/// more than `max_memory` bytes on the heap at any time while it is decoded. Everything is charged before it is allocated,
/// except up to 1 MiB for a list before its first element, one list at a time, and an error's message, which may
/// quote a text of up to [`MAX_TEXT`].
///
/// Only the CBOR that [`to_vec`] writes for this crate's types is read: no indefinite lengths, tags, or enum variants with
/// data that are not internally tagged.
pub fn from_slice<T: DeserializeOwned>(bytes: &[u8], max_len: usize, max_memory: usize) -> Result<T, CborError> {
    if bytes.len() > max_len {
        return Err(CborError(format!("{} bytes exceeds limit {max_len}", bytes.len())));
    }
    T::deserialize(&mut Decoder {
        rest: bytes,
        depth: MAX_DEPTH,
        memory: max_memory,
    })
}

struct Decoder<'de> {
    rest: &'de [u8],
    /// Levels that may still open.
    depth: usize,
    /// Bytes that may still be allocated.
    memory: usize,
}

/// Where an item goes.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// Elements in an allocation of their own.
    Collection,
    /// Fields inside a value that is already paid for.
    Fields,
    /// Part of serde's tree for a tagged enum.
    Buffer,
}

impl<'de> Decoder<'de> {
    fn take(&mut self, n: u64) -> Result<&'de [u8], CborError> {
        let taken = usize::try_from(n).ok().and_then(|n| self.rest.split_at_checked(n));
        let (head, tail) = taken.ok_or_else(|| CborError::custom("the input ends early"))?;
        self.rest = tail;
        Ok(head)
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], CborError> {
        let (head, tail) = (self.rest.split_first_chunk()).ok_or_else(|| CborError::custom("the input ends early"))?;
        self.rest = tail;
        Ok(*head)
    }

    /// An item's first byte and the number that follows from it: a value, a length, or a float's bits.
    #[inline]
    fn header(&mut self) -> Result<(u8, u64), CborError> {
        let [first] = self.bytes()?;
        let number = match first & 31 {
            small @ 0..=23 => u64::from(small),
            24 => self.bytes().map(u8::from_be_bytes)?.into(),
            25 => self.bytes().map(u16::from_be_bytes)?.into(),
            26 => self.bytes().map(u32::from_be_bytes)?.into(),
            27 => self.bytes().map(u64::from_be_bytes)?,
            _ => return Err(CborError::custom("indefinite or reserved length")),
        };
        Ok((first, number))
    }

    fn text(&mut self, len: u64) -> Result<&'de str, CborError> {
        if len > MAX_TEXT as u64 {
            return Err(CborError(format!("a text of {len} bytes exceeds limit {MAX_TEXT}")));
        }
        std::str::from_utf8(self.take(len)?).map_err(CborError::custom)
    }

    /// Fails unless `bytes` more may be allocated.
    fn check(&self, bytes: usize) -> Result<(), CborError> {
        if bytes > self.memory {
            return Err(CborError::custom("takes more memory than allowed"));
        }
        Ok(())
    }

    fn charge(&mut self, bytes: usize) -> Result<(), CborError> {
        self.check(bytes)?;
        self.memory -= bytes;
        Ok(())
    }

    fn item<V: Visitor<'de>>(&mut self, visitor: V, into: Place) -> Result<V::Value, CborError> {
        let (first, number) = self.header()?;
        if into == Place::Buffer {
            self.charge(BUFFERED)?;
        }
        match first {
            0x00..=0x1f => visitor.visit_u64(number),
            0x20..=0x3f => match i64::try_from(number) {
                Ok(n) => visitor.visit_i64(!n),
                Err(_) => Err(CborError::custom("integer too small")),
            },
            0x40..=0x5f => visitor.visit_borrowed_bytes(self.take(number)?),
            0x60..=0x7f => {
                let text = self.text(number)?;
                if !text.is_empty() {
                    self.charge(text.len() + BLOCK)?;
                }
                visitor.visit_borrowed_str(text)
            }
            0x80..=0xbf => {
                // Every element takes a byte at least.
                let len = usize::try_from(number).ok().filter(|&n| n <= self.rest.len());
                let left = len.ok_or_else(|| CborError::custom("a list or map is longer than the input"))?;
                if self.depth == 0 {
                    return Err(CborError(format!("nested deeper than {MAX_DEPTH}")));
                }
                self.depth -= 1;
                let mut items = Items {
                    left,
                    room: if into == Place::Fields { left } else { 0 },
                    capacity: 0,
                    into,
                    decoder: self,
                };
                let value = if first < 0xa0 {
                    visitor.visit_seq(&mut items)
                } else {
                    visitor.visit_map(&mut items)
                }?;
                if items.left > 0 {
                    return Err(CborError::custom("a list or map is longer than expected"));
                }
                self.depth += 1;
                Ok(value)
            }
            0xf4 => visitor.visit_bool(false),
            0xf5 => visitor.visit_bool(true),
            0xf6 => visitor.visit_unit(),
            0xf9 => visitor.visit_f64(half(number as u16)),
            0xfa => visitor.visit_f64(f32::from_bits(number as u32).into()),
            0xfb => visitor.visit_f64(f64::from_bits(number)),
            _ => Err(CborError(format!("unsupported item {first:#04x}"))),
        }
    }
}

/// A half-precision float, which the encoder uses wherever it is exact.
fn half(bits: u16) -> f64 {
    let fraction = f64::from(bits & 0x3ff);
    let value = match bits >> 10 & 31 {
        0 => fraction * 2f64.powi(-24),
        31 if fraction == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        exponent => (1024.0 + fraction) * 2f64.powi(i32::from(exponent) - 25),
    };
    if bits >> 15 == 1 { -value } else { value }
}

macro_rules! in_place {
    ($($method:ident($($argument:ty),*))*) => {$(
        #[inline]
        fn $method<V: Visitor<'de>>(self, $(_: $argument,)* visitor: V) -> Result<V::Value, CborError> {
            self.item(visitor, Place::Fields)
        }
    )*};
}

impl<'de> Deserializer<'de> for &mut Decoder<'de> {
    type Error = CborError;

    /// serde asks for "any" item only for its tree of a tagged enum.
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CborError> {
        self.item(visitor, Place::Buffer)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CborError> {
        self.item(visitor, Place::Collection)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CborError> {
        self.item(visitor, Place::Collection)
    }

    in_place! {
        deserialize_bool() deserialize_char() deserialize_f32() deserialize_f64()
        deserialize_i8() deserialize_i16() deserialize_i32() deserialize_i64()
        deserialize_u8() deserialize_u16() deserialize_u32() deserialize_u64()
        deserialize_str() deserialize_string() deserialize_bytes() deserialize_byte_buf()
        deserialize_unit() deserialize_unit_struct(&'static str) deserialize_ignored_any()
        deserialize_tuple(usize) deserialize_tuple_struct(&'static str, usize)
        deserialize_struct(&'static str, &'static [&'static str])
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CborError> {
        match self.rest {
            [0xf6, rest @ ..] => {
                self.rest = rest;
                visitor.visit_none()
            }
            _ => visitor.visit_some(self),
        }
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, CborError> {
        visitor.visit_newtype_struct(self)
    }

    /// Keys of a struct: compared, not kept.
    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CborError> {
        match self.header()? {
            (0x60..=0x7f, len) => visitor.visit_borrowed_str(self.text(len)?),
            _ => Err(CborError::custom("a name is not a text")),
        }
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, CborError> {
        match self.header()? {
            (0x60..=0x7f, len) => visitor.visit_enum(BorrowedStrDeserializer::new(self.text(len)?)),
            _ => Err(CborError::custom("an enum's variant is not a text")),
        }
    }
}

/// The elements of a list, or the entries of a map, that are still to come.
struct Items<'a, 'de> {
    decoder: &'a mut Decoder<'de>,
    left: usize,
    /// Elements for which there is room without another allocation.
    room: usize,
    /// Elements the last allocation holds.
    capacity: usize,
    into: Place,
}

impl Items<'_, '_> {
    /// Charges what a `Vec` allocates for its next element of `size` bytes. While it moves, both allocations live.
    #[inline]
    fn grow(&mut self, size: usize) -> Result<(), CborError> {
        if self.room == 0 {
            let more = match self.capacity {
                0 => {
                    self.decoder.charge(BLOCK)?;
                    self.left.min(PREALLOCATED / size.max(1)).max(1)
                }
                full => full,
            };
            self.decoder.check((self.capacity + more).saturating_mul(size))?;
            self.decoder.charge(more * size)?;
            self.capacity += more;
            self.room = more;
        }
        self.room -= 1;
        Ok(())
    }
}

impl<'de> SeqAccess<'de> for &mut Items<'_, 'de> {
    type Error = CborError;

    #[inline]
    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>, CborError> {
        if self.left == 0 {
            return Ok(None);
        }
        self.grow(size_of::<T::Value>())?;
        self.left -= 1;
        seed.deserialize(&mut *self.decoder).map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.left)
    }
}

impl<'de> MapAccess<'de> for &mut Items<'_, 'de> {
    type Error = CborError;

    #[inline]
    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, CborError> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        match self.into {
            Place::Collection => self.decoder.charge(NODE * (size_of::<K::Value>() + BLOCK))?,
            // serde keeps the entries as a `Vec` of pairs, whose halves are of one type.
            Place::Buffer => self.grow(2 * size_of::<K::Value>())?,
            Place::Fields => {}
        }
        seed.deserialize(&mut *self.decoder).map(Some)
    }

    #[inline]
    fn next_value_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<T::Value, CborError> {
        if self.into == Place::Collection {
            self.decoder.charge(NODE * size_of::<T::Value>())?;
        }
        seed.deserialize(&mut *self.decoder)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lists of these are built from serde's tree, where [`BUFFERED`] has to pay for them, three times over while a list
    /// grows. Each has at least two required fields: with their names five items.
    #[test]
    fn elements_inside_tagged_enums_are_paid_for() {
        use crate::*;
        let sizes = [
            size_of::<animator::BlendTree>(),
            size_of::<animator::ChildMotion>(),
            size_of::<animator::EntryOp>(),
            size_of::<animator::PartSource>(),
            size_of::<expressions::Control>(),
            size_of::<face::ShapeBind>(),
            size_of::<face::VisemeBinds>(),
            size_of::<hierarchy::BoneNode>(),
            size_of::<hierarchy::MuscleFrame>(),
        ];
        assert!(sizes.iter().all(|s| 3 * s <= 5 * BUFFERED), "{sizes:?}");
    }

    #[test]
    fn what_the_encoder_never_writes_is_refused() {
        let error = |bytes: &[u8]| from_slice::<Vec<Vec<u32>>>(bytes, 100, 10_000).unwrap_err().to_string();
        assert_eq!(
            from_slice::<Vec<Vec<u32>>>(b"\x81\x81\x18\x20", 100, 10_000).unwrap(),
            [[32]]
        );
        assert!(error(b"\x9f\xff").contains("indefinite"));
        assert!(error(b"\xc1\x80").contains("unsupported"));
        assert!(error(b"\x81\x81\x19\x01").contains("ends early"));
        assert!(error(b"\x9b\xff\xff\xff\xff\xff\xff\xff\xff").contains("longer than the input"));
        // A pair of three.
        assert!(from_slice::<[u8; 2]>(b"\x83\0\0\0", 100, 100).is_err());
        let deep = |n| from_slice::<serde::de::IgnoredAny>(&[vec![0x81; n], vec![0]].concat(), 100, 100);
        assert!(deep(MAX_DEPTH).is_ok());
        assert!(deep(MAX_DEPTH + 1).unwrap_err().to_string().contains("nested deeper"));
        let long = to_vec(&"x".repeat(MAX_TEXT + 1));
        assert!(from_slice::<String>(&long, usize::MAX, usize::MAX).is_err());
    }

    #[test]
    fn half_floats_read_as_the_encoder_meant_them() {
        for bits in 0..=u16::MAX {
            let [high, low] = bits.to_be_bytes();
            let theirs: f64 = ciborium::from_reader(&[0xf9, high, low][..]).unwrap();
            assert!(
                half(bits) == theirs || half(bits).is_nan() && theirs.is_nan(),
                "{bits:#x}"
            );
        }
    }
}
