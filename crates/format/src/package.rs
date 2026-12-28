//! Runtime packages: a signed CBOR manifest followed by the BLAKE3-addressed blobs it lists.
//!
//! Wire layout (all integers little-endian):
//!
//! ```text
//! "CIVBBPKG" | container version u32 | manifest length u32 | manifest (CBOR) | Ed25519 signature (64)
//! | blob bytes, concatenated in manifest order
//! ```
//!
//! The signature covers [`SIGNATURE_DOMAIN`] followed by the manifest bytes. A reader checks the signature
//! before decoding the manifest, bounds every size before allocating, and hashes every blob.

use std::collections::BTreeMap;

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::blob::BlobId;
use crate::cbor::{self, CborError};
use crate::cost::CostProfile;
use crate::document::Document;

const MAGIC: &[u8; 8] = b"CIVBBPKG";
const CONTAINER_VERSION: u32 = 1;
/// Bytes before the manifest: magic, version and length.
const HEAD: usize = 16;
/// The most bytes a package has before its signature: what [`Package::peek`] needs of a file.
pub const MAX_HEAD: usize = HEAD + (1 << 20);
/// Prefix of the signed message, so a manifest signature can't be replayed as any other signature.
pub const SIGNATURE_DOMAIN: &[u8] = b"civbb-manifest-v1\0";

/// What a package contains.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentKind {
    Avatar,
    World,
    Item,
}

impl std::fmt::Display for ContentKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Avatar => "avatar",
            Self::World => "world",
            Self::Item => "item",
        })
    }
}

/// Target platform of a compiled variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Platform {
    /// PC VR and flat desktop.
    Desktop,
    /// Standalone Android headsets.
    Quest,
}

/// Everything in a manifest except the blob list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Header {
    /// [`crate::FORMAT_VERSION`] the content was compiled for.
    pub format_version: u32,
    /// Name and version of the compiler that built it, so old content can be recompiled (design doc §9).
    pub compiler: String,
    /// Content kind.
    pub kind: ContentKind,
    /// Platform variant.
    pub platform: Platform,
    /// The blob holding the CBOR-encoded root object (a [`crate::Document`]).
    pub root: BlobId,
    /// Measured cost; `None` before the measure stage has run.
    pub cost: Option<CostProfile>,
}

/// One listed blob.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobEntry {
    /// Content address.
    pub id: BlobId,
    /// Exact length in bytes.
    pub size: u64,
}

/// The signed part of a package, as it appears on the wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// Package metadata.
    pub header: Header,
    /// Blobs in ascending id order, without duplicates.
    pub blobs: Vec<BlobEntry>,
}

impl Manifest {
    /// Decodes a manifest of this reader's format version, in its one encoding.
    fn read(bytes: &[u8], limits: &ReadLimits) -> Result<Self, PackageError> {
        let manifest: Self = cbor::from_slice(bytes, limits.max_manifest_bytes, limits.max_decoded_bytes)?;
        if manifest.header.format_version != crate::FORMAT_VERSION {
            return Err(PackageError::FormatVersion {
                found: manifest.header.format_version,
                expected: crate::FORMAT_VERSION,
            });
        }
        if cbor::to_vec(&manifest) != bytes {
            return Err(PackageError::NotCanonical);
        }
        Ok(manifest)
    }
}

/// Size limits applied while reading an untrusted package; [`ReadLimits::of`] has them by its kind.
#[derive(Clone, Copy, Debug)]
pub struct ReadLimits {
    /// Largest accepted manifest.
    pub max_manifest_bytes: usize,
    /// Most blobs in one package.
    pub max_blobs: usize,
    /// Largest single blob.
    pub max_blob_bytes: u64,
    /// Largest total of all blobs.
    pub max_total_bytes: u64,
    /// Largest accepted root object (decoded with these bounds by [`Package::document`]).
    pub max_root_bytes: usize,
    /// Most memory that decoding the manifest or the root object may take (ADR 0188).
    pub max_decoded_bytes: usize,
}

impl Default for ReadLimits {
    fn default() -> Self {
        Self {
            max_manifest_bytes: MAX_HEAD - HEAD,
            max_blobs: 4096,
            max_blob_bytes: 256 << 20,
            max_total_bytes: 1 << 30,
            max_root_bytes: 128 << 20,
            max_decoded_bytes: 256 << 20,
        }
    }
}

/// Why a package was rejected.
#[allow(missing_docs)]
#[derive(Debug, thiserror::Error)]
pub enum PackageError {
    #[error("not a CIVBB package")]
    BadMagic,
    #[error("unsupported container version {0}")]
    UnsupportedVersion(u32),
    /// Built for another data model; rebuild it from its source (ADR 0087).
    #[error("built for format version {found}, this reader reads {expected}; rebuild it from its source")]
    FormatVersion { found: u32, expected: u32 },
    #[error("truncated package")]
    Truncated,
    #[error("trailing bytes after the last blob")]
    TrailingBytes,
    #[error("limit exceeded: {0}")]
    TooLarge(&'static str),
    #[error("manifest signature invalid")]
    BadSignature,
    #[error("manifest: {0}")]
    Manifest(#[from] CborError),
    #[error("blob list not sorted and unique")]
    UnsortedBlobs,
    #[error("blob {0} does not match its hash")]
    BlobMismatch(BlobId),
    /// Its bytes are not the ones this crate writes, so it would have two content ids.
    #[error("manifest not in its one encoding")]
    NotCanonical,
    #[error("root blob {0} not listed")]
    MissingRoot(BlobId),
    #[error("its manifest and its content disagree on what it is")]
    WrongKind,
}

/// A package in memory: header plus blobs by id.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    /// Metadata.
    pub header: Header,
    /// All blobs, keyed by their hash.
    pub blobs: BTreeMap<BlobId, Vec<u8>>,
}

impl Package {
    /// Adds a blob and returns its id. Adding identical bytes twice stores them once.
    pub fn add_blob(&mut self, bytes: Vec<u8>) -> BlobId {
        let id = BlobId::of(&bytes);
        self.blobs.entry(id).or_insert(bytes);
        id
    }

    /// The bytes of a blob, if present.
    pub fn blob(&self, id: BlobId) -> Option<&[u8]> {
        self.blobs.get(&id).map(Vec::as_slice)
    }

    /// Stores `document` as the root blob and sets the content kind from its role. Texture blobs must already be
    /// added.
    pub fn with_document(mut self, document: &Document) -> Self {
        self.header.kind = document.kind();
        self.header.root = self.add_blob(cbor::to_vec(document));
        self
    }

    /// Decodes the root blob as a [`Document`] of the kind that the manifest names.
    pub fn document(&self, limits: &ReadLimits) -> Result<Document, PackageError> {
        let root = self
            .blob(self.header.root)
            .ok_or(PackageError::MissingRoot(self.header.root))?;
        let document: Document = cbor::from_slice(root, limits.max_root_bytes, limits.max_decoded_bytes)?;
        if document.kind() != self.header.kind {
            return Err(PackageError::WrongKind);
        }
        Ok(document)
    }

    /// The manifest this package would be written with.
    pub fn manifest(&self) -> Manifest {
        Manifest {
            header: self.header.clone(),
            blobs: self
                .blobs
                .iter()
                .map(|(id, b)| BlobEntry {
                    id: *id,
                    size: b.len() as u64,
                })
                .collect(),
        }
    }

    /// The package's content id: the BLAKE3 hash of its manifest's CBOR bytes, as signed. The manifest lists every
    /// blob by hash, so the id pins all of the content; avatars go by it on the wire (ADR 0141).
    pub fn id(&self) -> BlobId {
        BlobId::of(&cbor::to_vec(&self.manifest()))
    }

    /// The content id of the package that starts with `bytes`, which reach at least to the end of its manifest: to find a
    /// package by its id without reading all of it. Nothing is verified.
    pub fn peek_id(bytes: &[u8]) -> Result<BlobId, PackageError> {
        Ok(BlobId::of(Reader(bytes).manifest(usize::MAX)?))
    }

    /// What the package that starts with `head` says it is: its content id and its kind. `head` is the first [`MAX_HEAD`]
    /// bytes of its file, or all of a shorter one. For who lists packages without loading them: a package of another format
    /// version is refused, and nothing else is verified, which is up to who loads it.
    pub fn peek(head: &[u8]) -> Result<(BlobId, ContentKind), PackageError> {
        let limits = ReadLimits::default();
        let bytes = Reader(head).manifest(limits.max_manifest_bytes)?;
        Ok((BlobId::of(bytes), Manifest::read(bytes, &limits)?.header.kind))
    }

    /// The format version that the package starting with `head` says it has, whatever that version is: its header may have
    /// other fields than this one's. `head` reaches at least to the end of the manifest. Nothing is verified.
    pub fn peek_version(head: &[u8]) -> Result<u32, PackageError> {
        #[derive(Deserialize)]
        struct Manifest {
            header: Header,
        }
        #[derive(Deserialize)]
        struct Header {
            format_version: u32,
        }
        let limits = ReadLimits::default();
        let bytes = Reader(head).manifest(limits.max_manifest_bytes)?;
        let manifest: Manifest = cbor::from_slice(bytes, limits.max_manifest_bytes, limits.max_decoded_bytes)?;
        Ok(manifest.header.format_version)
    }

    /// The content id of the package that starts with `head`, and that start signed with `key` instead: magic, version,
    /// manifest and signature, to write over the old one. `head` reaches at least to the end of the manifest. Nothing is
    /// verified; the signer has to know what it signs.
    pub fn sign_head(head: &[u8], key: &SigningKey) -> Result<(BlobId, Vec<u8>), PackageError> {
        let manifest = Reader(head).manifest(usize::MAX)?;
        let mut signed = head[..HEAD + manifest.len()].to_vec();
        signed.extend(key.sign(&signed_message(manifest)).to_bytes());
        Ok((BlobId::of(manifest), signed))
    }

    /// Serialises and signs the package.
    pub fn encode_signed(&self, key: &SigningKey) -> Vec<u8> {
        let manifest = cbor::to_vec(&self.manifest());
        let signature = key.sign(&signed_message(&manifest));
        let mut out = Vec::with_capacity(HEAD + 64 + manifest.len() + self.blobs.values().map(Vec::len).sum::<usize>());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&CONTAINER_VERSION.to_le_bytes());
        out.extend_from_slice(
            &u32::try_from(manifest.len())
                .expect("manifest under 4 GiB")
                .to_le_bytes(),
        );
        out.extend_from_slice(&manifest);
        out.extend_from_slice(&signature.to_bytes());
        for blob in self.blobs.values() {
            out.extend_from_slice(blob);
        }
        out
    }

    /// Parses and verifies an untrusted package against `key`. Returns only fully verified content.
    pub fn decode_verified(bytes: &[u8], key: &VerifyingKey, limits: &ReadLimits) -> Result<Self, PackageError> {
        Self::decode(bytes, Some(key), limits)
    }

    /// [`Package::decode_verified`] without looking at the signature: for the hub, which signs what passed its checks
    /// (ADR 0152). Everybody else wants to know who signed.
    pub fn decode_unsigned(bytes: &[u8], limits: &ReadLimits) -> Result<Self, PackageError> {
        Self::decode(bytes, None, limits)
    }

    fn decode(bytes: &[u8], key: Option<&VerifyingKey>, limits: &ReadLimits) -> Result<Self, PackageError> {
        let mut r = Reader(bytes);
        let manifest_bytes = r.manifest(limits.max_manifest_bytes)?;
        let signature = Signature::from_bytes(r.take(64)?.try_into().expect("took 64 bytes"));
        if let Some(key) = key {
            key.verify(&signed_message(manifest_bytes), &signature)
                .map_err(|_| PackageError::BadSignature)?;
        }

        let manifest = Manifest::read(manifest_bytes, limits)?;
        if manifest.blobs.len() > limits.max_blobs {
            return Err(PackageError::TooLarge("blob count"));
        }
        if !manifest.blobs.windows(2).all(|w| w[0].id < w[1].id) {
            return Err(PackageError::UnsortedBlobs);
        }
        let mut total = 0u64;
        for entry in &manifest.blobs {
            if entry.size > limits.max_blob_bytes {
                return Err(PackageError::TooLarge("blob"));
            }
            total += entry.size;
        }
        if total > limits.max_total_bytes {
            return Err(PackageError::TooLarge("total blob size"));
        }
        if !manifest.blobs.iter().any(|e| e.id == manifest.header.root) {
            return Err(PackageError::MissingRoot(manifest.header.root));
        }

        let mut blobs = BTreeMap::new();
        for entry in &manifest.blobs {
            let data = r.take(usize::try_from(entry.size).map_err(|_| PackageError::TooLarge("blob"))?)?;
            if BlobId::of(data) != entry.id {
                return Err(PackageError::BlobMismatch(entry.id));
            }
            blobs.insert(entry.id, data.to_vec());
        }
        if !r.0.is_empty() {
            return Err(PackageError::TrailingBytes);
        }
        Ok(Self {
            header: manifest.header,
            blobs,
        })
    }
}

fn signed_message(manifest: &[u8]) -> Vec<u8> {
    [SIGNATURE_DOMAIN, manifest].concat()
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    /// The bytes of the manifest, of at most `max`, after the magic and a version this reader knows.
    fn manifest(&mut self, max: usize) -> Result<&'a [u8], PackageError> {
        if self.take(8)? != MAGIC {
            return Err(PackageError::BadMagic);
        }
        let version = self.u32()?;
        if version != CONTAINER_VERSION {
            return Err(PackageError::UnsupportedVersion(version));
        }
        let len = self.u32()? as usize;
        if len > max {
            return Err(PackageError::TooLarge("manifest"));
        }
        self.take(len)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], PackageError> {
        if n > self.0.len() {
            return Err(PackageError::Truncated);
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(head)
    }

    fn u32(&mut self) -> Result<u32, PackageError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("took 4 bytes")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::sample_avatar;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn sample() -> (Package, Vec<u8>) {
        let mut pkg = Package {
            header: Header {
                format_version: crate::FORMAT_VERSION,
                compiler: "test".into(),
                kind: ContentKind::Avatar,
                platform: Platform::Desktop,
                root: BlobId([0; 32]),
                cost: Some(CostProfile::default()),
            },
            blobs: BTreeMap::new(),
        };
        let mut avatar = sample_avatar();
        avatar.textures[0].blob = pkg.add_blob(b"not really a png".to_vec());
        let pkg = pkg.with_document(&avatar);
        let bytes = pkg.encode_signed(&key());
        (pkg, bytes)
    }

    fn decode(bytes: &[u8]) -> Result<Package, PackageError> {
        Package::decode_verified(bytes, &key().verifying_key(), &ReadLimits::default())
    }

    #[test]
    fn round_trip() {
        let (pkg, bytes) = sample();
        let back = decode(&bytes).unwrap();
        assert_eq!(back, pkg);
        assert_eq!(
            back.document(&ReadLimits::default()).unwrap().textures[0].blob,
            pkg.document(&ReadLimits::default()).unwrap().textures[0].blob
        );
    }

    #[test]
    fn the_id_hashes_the_signed_manifest_bytes() {
        let (pkg, bytes) = sample();
        let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        assert_eq!(pkg.id(), BlobId::of(&bytes[16..16 + len]));
        assert_eq!(decode(&bytes).unwrap().id(), pkg.id());
        let mut other = pkg.clone();
        other.add_blob(b"another".to_vec());
        assert_ne!(other.id(), pkg.id());
        // Read off the head of the file, too.
        assert_eq!(Package::peek_id(&bytes).expect("a package"), pkg.id());
        assert!(Package::peek_id(&bytes[..20]).is_err());
    }

    /// The node lists items by the heads of their files.
    #[test]
    fn a_head_says_what_the_package_is() {
        let (pkg, bytes) = sample();
        let manifest = cbor::to_vec(&pkg.manifest()).len();
        assert_eq!(Package::peek(&bytes).unwrap(), (pkg.id(), ContentKind::Avatar));
        assert_eq!(Package::peek(&bytes[..HEAD + manifest]).unwrap().0, pkg.id());
        for len in 0..HEAD + manifest {
            assert!(Package::peek(&bytes[..len]).is_err(), "{len} bytes");
        }
        let mut item = pkg.clone();
        item.header.kind = ContentKind::Item;
        let signed = item.encode_signed(&key());
        assert_eq!(Package::peek(&signed).unwrap(), (item.id(), ContentKind::Item));
        // Its content is still an avatar, which whoever loads it sees.
        let read = decode(&signed).unwrap().document(&ReadLimits::default());
        assert!(matches!(read, Err(PackageError::WrongKind)), "{read:?}");
        let mut old = pkg.clone();
        old.header.format_version -= 1;
        let old = Package::peek(&old.encode_signed(&key()));
        assert!(matches!(old, Err(PackageError::FormatVersion { .. })), "{old:?}");
        let mut long = bytes[..12].to_vec();
        long.extend((MAX_HEAD as u32).to_le_bytes());
        long.resize(2 * MAX_HEAD, 0);
        assert!(matches!(Package::peek(&long), Err(PackageError::TooLarge(_))));
    }

    #[test]
    fn a_head_says_its_format_version() {
        let (mut pkg, bytes) = sample();
        let manifest = cbor::to_vec(&pkg.manifest()).len();
        assert_eq!(Package::peek_version(&bytes).unwrap(), crate::FORMAT_VERSION);
        for len in 0..HEAD + manifest {
            assert!(Package::peek_version(&bytes[..len]).is_err(), "{len} bytes");
        }
        assert!(Package::peek_version(&[7; 64]).is_err());
        pkg.header.format_version = crate::FORMAT_VERSION + 1;
        let other = pkg.encode_signed(&key());
        assert_eq!(Package::peek_version(&other).unwrap(), crate::FORMAT_VERSION + 1);
    }

    #[test]
    fn another_signature_leaves_the_id_and_the_content() {
        let (pkg, bytes) = sample();
        let hub = SigningKey::from_bytes(&[9; 32]);
        let head = 16 + cbor::to_vec(&pkg.manifest()).len();
        let (id, signed) = Package::sign_head(&bytes[..head], &hub).unwrap();
        let mut again = bytes.clone();
        again[..signed.len()].copy_from_slice(&signed);
        assert_eq!(id, pkg.id());
        assert_eq!(again, pkg.encode_signed(&hub));
        assert!(matches!(decode(&again), Err(PackageError::BadSignature)));
        // Whoever signed it, the content is read the same.
        let limits = ReadLimits::default();
        assert_eq!(Package::decode_unsigned(&bytes, &limits).unwrap(), pkg);
        assert!(Package::decode_unsigned(&bytes[..bytes.len() - 1], &limits).is_err());
        assert!(Package::sign_head(&bytes[..head - 1], &hub).is_err());
    }

    /// The same manifest in other bytes would be another id for the same content.
    #[test]
    fn a_manifest_has_one_encoding() {
        let (pkg, bytes) = sample();
        let manifest = cbor::to_vec(&pkg.manifest());
        // The map of the header and the blobs, with its length in two bytes instead of in the first.
        assert_eq!(manifest[0], 0xa2);
        let long = [&[0xb8, 2], &manifest[1..]].concat();
        let mut other = bytes[..12].to_vec();
        other.extend((long.len() as u32).to_le_bytes());
        other.extend(&long);
        other.extend(key().sign(&signed_message(&long)).to_bytes());
        other.extend(&bytes[16 + manifest.len() + 64..]);
        assert!(matches!(decode(&other), Err(PackageError::NotCanonical)));
    }

    #[test]
    fn identical_blobs_are_stored_once() {
        let (mut pkg, _) = sample();
        let n = pkg.blobs.len();
        let a = pkg.add_blob(b"x".to_vec());
        let b = pkg.add_blob(b"x".to_vec());
        assert_eq!(a, b);
        assert_eq!(pkg.blobs.len(), n + 1);
    }

    #[test]
    fn any_flipped_byte_is_rejected() {
        let (_, bytes) = sample();
        // Every region: magic, version, length, manifest, signature, blobs.
        for i in 0..bytes.len() {
            let mut t = bytes.clone();
            t[i] ^= 0x01;
            assert!(decode(&t).is_err(), "flip at byte {i} of {} accepted", bytes.len());
        }
    }

    #[test]
    fn wrong_key_is_rejected() {
        let (_, bytes) = sample();
        let other = SigningKey::from_bytes(&[8; 32]).verifying_key();
        let err = Package::decode_verified(&bytes, &other, &ReadLimits::default()).unwrap_err();
        assert!(matches!(err, PackageError::BadSignature));
    }

    #[test]
    fn truncation_and_trailing_bytes_are_rejected() {
        let (_, bytes) = sample();
        for len in 0..bytes.len() {
            assert!(decode(&bytes[..len]).is_err(), "truncated to {len} accepted");
        }
        let mut long = bytes.clone();
        long.push(0);
        assert!(matches!(decode(&long), Err(PackageError::TrailingBytes)));
    }

    #[test]
    fn other_format_versions_are_rejected() {
        let (pkg, _) = sample();
        for found in [crate::FORMAT_VERSION - 1, crate::FORMAT_VERSION + 1] {
            let mut old = pkg.clone();
            old.header.format_version = found;
            let err = decode(&old.encode_signed(&key())).unwrap_err();
            assert!(
                matches!(err, PackageError::FormatVersion { found: f, expected } if f == found && expected == crate::FORMAT_VERSION),
                "{err}"
            );
            assert!(err.to_string().contains(&found.to_string()));
        }
    }

    #[test]
    fn limits_are_enforced() {
        let (_, bytes) = sample();
        let tight = ReadLimits {
            max_blob_bytes: 4,
            ..ReadLimits::default()
        };
        let err = Package::decode_verified(&bytes, &key().verifying_key(), &tight).unwrap_err();
        assert!(matches!(err, PackageError::TooLarge("blob")));
    }
}
