//! The routes of packages: uploading, listing, downloading and removing them (ADR 0210).

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body as RawBody;
use axum::extract::{Path, Request, State};
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use civbb_format::package::Platform;
use civbb_protocol::hex;
use serde::Serialize;

use super::Me;
use crate::db::Package;
use crate::error::Error;
use crate::packages::{Sending, transfer};
use crate::rates::Limit;
use crate::server::Peer;
use crate::{Hub, check, now};

/// Packages an account may download at once.
const DOWNLOADS: usize = 8;

/// The size that a request says its body has.
fn size(headers: &HeaderMap) -> Option<u64> {
    headers.get(CONTENT_LENGTH)?.to_str().ok()?.parse().ok()
}

/// How long an upload may take from its first byte to the answer: the way here, two others' checks and its own.
pub fn patience(hub: &Hub, headers: &HeaderMap) -> Duration {
    let bytes = size(headers).unwrap_or(0).min(hub.packages.most());
    let checks = Duration::from_secs(3 * u64::from(hub.packages.check_seconds));
    hub.patience + transfer(bytes) + checks
}

pub async fn upload(
    State(hub): State<Arc<Hub>>,
    me: Me,
    Extension(peer): Extension<Peer>,
    request: Request,
) -> Result<(StatusCode, Json<Package>), Error> {
    let bytes = size(request.headers()).ok_or(Error::Body)?;
    if bytes > hub.packages.most() {
        return Err(Error::TooLarge);
    }
    let account = me.account.id;
    let _seat = hub.seats.take(Limit::Upload, &account, 1)?;
    hub.rates.take(Limit::Upload, &account, Instant::now())?;
    let quota = hub.packages.quota();
    let who = account.clone();
    hub.db(move |db| db.package_room(&who, bytes, quota)).await?;

    peer.stay(patience(&hub, request.headers()));
    let upload = hub.store.receive(request.into_body(), bytes).await?;
    let checked = {
        // One at a time: each may take a core and much memory.
        let turn = hub.checking.acquire().await;
        let _turn = turn.map_err(|e| Error::Internal(e.to_string()))?;
        check::run(&hub.checker, hub.packages.check(), upload.open()?, bytes).await?
    };
    let package = Package {
        id: String::new(),
        name: checked.name,
        platform: match checked.platform {
            Platform::Desktop => "desktop".into(),
            Platform::Quest => "quest".into(),
        },
        bytes: bytes as i64,
        cost: serde_json::to_value(&checked.cost).map_err(|e| Error::Internal(e.to_string()))?,
        created: now(),
        outdated: false,
    };
    let signer = hub.clone();
    let signed = tokio::task::spawn_blocking(move || Ok((upload.sign(&signer.package_key)?, upload))).await;
    let (id, upload) = signed.unwrap_or_else(|e| Err(Error::Internal(format!("signing failed: {e}"))))?;
    let path = (hub.store.path(&id)).ok_or_else(|| Error::Internal("a content id is no id".into()))?;
    let package = Package { id, ..package };
    let stored = package.clone();
    hub.db(move |db| db.add_package(&account, &stored, quota, || upload.keep(&path)))
        .await?;
    Ok((StatusCode::CREATED, Json(package)))
}

#[derive(Serialize)]
pub struct Packages {
    packages: Vec<Package>,
}

pub async fn list(State(hub): State<Arc<Hub>>, me: Me) -> Result<Json<Packages>, Error> {
    let packages = hub.db(move |db| db.packages(&me.account.id)).await?;
    Ok(Json(Packages { packages }))
}

/// Anybody with an account: whoever meets the avatar in an instance needs it.
pub async fn download(
    State(hub): State<Arc<Hub>>,
    me: Me,
    Extension(peer): Extension<Peer>,
    Path(id): Path<String>,
) -> Result<Response, Error> {
    hub.rates.take(Limit::Download, &me.account.id, Instant::now())?;
    let path = hub.store.path(&id).ok_or(Error::NotFound)?;
    let seat = hub.seats.take(Limit::Download, &me.account.id, DOWNLOADS)?;
    let wrong = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => Error::NotFound,
        _ => Error::Internal(format!("{}: {e}", path.display())),
    };
    let file = tokio::fs::File::open(&path).await.map_err(wrong)?;
    let bytes = file.metadata().await.map_err(wrong)?.len();
    peer.stay(hub.patience + transfer(bytes));
    let body = RawBody::new(Sending::new(file, bytes, seat));
    Ok(([(CONTENT_TYPE, "application/octet-stream")], body).into_response())
}

pub async fn remove(State(hub): State<Arc<Hub>>, me: Me, Path(id): Path<String>) -> Result<StatusCode, Error> {
    let files = hub.clone();
    hub.db(move |db| {
        db.remove_package(&me.account.id, &id)?;
        files.store.sweep(&db.owned_packages()?)
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct Key {
    public_key: String,
}

pub async fn key(State(hub): State<Arc<Hub>>) -> Json<Key> {
    let public_key = hex::encode(hub.package_key.verifying_key().as_bytes());
    Json(Key { public_key })
}
