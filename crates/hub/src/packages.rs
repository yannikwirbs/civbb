//! The files of packages (ADR 0210): receiving one, signing it with the hub's key, keeping it under its content id, sending it.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use civbb_format::{Package, ReadLimits};
use civbb_protocol::hex;
use civbb_protocol::token::SigningKey;
use hyper::body::{Frame, SizeHint};
use serde::Deserialize;
use tokio::io::{AsyncRead, AsyncWriteExt, ReadBuf};

use crate::error::Error;
use crate::rates::Seat;
use crate::{check, credentials};

/// Bytes read from a file at once.
const CHUNK: usize = 256 * 1024;
/// Bytes a second that a body must move at least, on average.
const SLOWEST: u64 = 128 * 1024;
const MIB: u64 = 1 << 20;

/// What accounts may keep on the hub, and what checking an upload may take.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PackageConfig {
    /// Packages of an account.
    pub per_account: u32,
    /// MiB of all packages of an account.
    pub mib_per_account: u32,
    /// MiB of one package.
    pub mib: u32,
    /// MiB of memory that checking one may take.
    pub check_mib: u32,
    /// Seconds that checking one may take.
    pub check_seconds: u32,
}

impl Default for PackageConfig {
    fn default() -> Self {
        PackageConfig {
            per_account: 20,
            mib_per_account: 1024,
            mib: 200,
            check_mib: 1536,
            check_seconds: 60,
        }
    }
}

impl PackageConfig {
    /// Bytes of one package at most.
    pub fn most(&self) -> u64 {
        u64::from(self.mib) * MIB
    }

    pub(crate) fn quota(&self) -> crate::db::Quota {
        crate::db::Quota {
            packages: self.per_account,
            bytes: u64::from(self.mib_per_account) * MIB,
        }
    }

    pub(crate) fn check(&self) -> check::Limits {
        check::Limits {
            memory: u64::from(self.check_mib) * MIB,
            seconds: self.check_seconds,
        }
    }
}

/// The start of a package's file, which reaches to the end of its manifest.
fn head(file: impl Read) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    let most = 16 + ReadLimits::default().max_manifest_bytes as u64;
    file.take(most).read_to_end(&mut head)?;
    Ok(head)
}

/// How long `bytes` may take to cross the network.
pub fn transfer(bytes: u64) -> Duration {
    Duration::from_secs(bytes / SLOWEST)
}

/// The folder with the packages.
pub struct Store {
    folder: PathBuf,
    /// Uploads that are not checked yet. A folder of its own, so that nobody takes one for a package.
    incoming: PathBuf,
}

/// An upload on its way; its file goes with it unless it was kept.
pub struct Upload(PathBuf);

impl Drop for Upload {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn failed(path: &Path) -> impl Fn(io::Error) -> Error {
    move |e| Error::Internal(format!("{}: {e}", path.display()))
}

impl Store {
    /// The packages in the data folder `data`, without uploads that an earlier run of the hub left behind.
    pub fn open(data: &Path) -> Result<Store, Error> {
        let folder = data.join("packages");
        let incoming = folder.join("incoming");
        let wrong = failed(&incoming);
        fs::create_dir_all(&incoming).map_err(&wrong)?;
        for left in fs::read_dir(&incoming).map_err(&wrong)? {
            fs::remove_file(left.map_err(&wrong)?.path()).map_err(&wrong)?;
        }
        drop(wrong);
        Ok(Store { folder, incoming })
    }

    /// Where the package `id` lies, if that is an id: nothing else becomes a path.
    pub fn path(&self, id: &str) -> Option<PathBuf> {
        hex::array::<32>(id)?;
        Some(self.folder.join(format!("{id}.civpkg")))
    }

    /// Writes a body of exactly `bytes` to a new file.
    pub async fn receive(&self, mut body: Body, bytes: u64) -> Result<Upload, Error> {
        let path = self.incoming.join(hex::encode(&credentials::random::<16>()?));
        let wrong = failed(&path);
        let mut file = tokio::fs::File::create_new(&path).await.map_err(&wrong)?;
        let upload = Upload(path.clone());
        let mut left = bytes;
        while let Some(frame) = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
            // Whoever sent it is gone, or stopped halfway.
            let Ok(data) = frame.map_err(|_| Error::Body)?.into_data() else {
                continue;
            };
            left = left.checked_sub(data.len() as u64).ok_or(Error::TooLarge)?;
            file.write_all(&data).await.map_err(&wrong)?;
        }
        if left > 0 {
            return Err(Error::Body);
        }
        file.flush().await.map_err(&wrong)?;
        Ok(upload)
    }

    /// The format version of the package `id`, as its file says; 0 if that can't be read.
    pub fn version(&self, id: &str) -> u32 {
        let version = || {
            let file = fs::File::open(self.path(id)?).ok()?;
            Package::peek_version(&head(file).ok()?).ok()
        };
        version().unwrap_or(0)
    }

    /// Removes the files of packages that are not in `keep`.
    pub fn sweep(&self, keep: &HashSet<String>) -> Result<(), Error> {
        for entry in fs::read_dir(&self.folder).map_err(failed(&self.folder))? {
            let path = entry.map_err(failed(&self.folder))?.path();
            let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            if self.path(id).as_ref() == Some(&path) && !keep.contains(id) {
                fs::remove_file(&path).map_err(failed(&path))?;
            }
        }
        Ok(())
    }
}

impl Upload {
    /// The file, to read.
    pub fn open(&self) -> Result<fs::File, Error> {
        fs::File::open(&self.0).map_err(failed(&self.0))
    }

    /// Replaces the signature by one of `key` over the same manifest; the content id, which that leaves alone. Only for what
    /// the checker let pass.
    pub fn sign(&self, key: &SigningKey) -> Result<String, Error> {
        let wrong = failed(&self.0);
        let mut file = (fs::OpenOptions::new().read(true).write(true).open(&self.0)).map_err(&wrong)?;
        let head = head(&file).map_err(&wrong)?;
        let signed = Package::sign_head(&head, key);
        let (id, signed) = signed.map_err(|e| Error::Internal(format!("signing a checked package: {e}")))?;
        file.rewind().map_err(&wrong)?;
        file.write_all(&signed).map_err(&wrong)?;
        file.sync_all().map_err(&wrong)?;
        Ok(hex::encode(&id.0))
    }

    /// Moves the file to `path`.
    pub fn keep(self, path: &Path) -> Result<(), Error> {
        fs::rename(&self.0, path).map_err(failed(path))
    }
}

/// A file as the body of an answer, read as fast as it is taken.
pub struct Sending {
    file: tokio::fs::File,
    left: u64,
    chunk: Vec<u8>,
    _seat: Seat,
}

impl Sending {
    /// All `bytes` of `file`, which hold `seat` until they are sent or nobody wants them any more.
    pub fn new(file: tokio::fs::File, bytes: u64, seat: Seat) -> Sending {
        Sending {
            file,
            left: bytes,
            chunk: Vec::new(),
            _seat: seat,
        }
    }
}

impl HttpBody for Sending {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        let Sending { file, left, chunk, .. } = &mut *self;
        if *left == 0 {
            return Poll::Ready(None);
        }
        chunk.resize(CHUNK.min(usize::try_from(*left).unwrap_or(CHUNK)), 0);
        let mut read = ReadBuf::new(chunk);
        ready!(Pin::new(file).poll_read(cx, &mut read))?;
        let n = read.filled().len();
        if n == 0 {
            return Poll::Ready(Some(Err(io::ErrorKind::UnexpectedEof.into())));
        }
        *left -= n as u64;
        chunk.truncate(n);
        Poll::Ready(Some(Ok(Frame::data(std::mem::take(chunk).into()))))
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left)
    }
}
