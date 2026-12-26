//! The routes of an account's devices, and of its end (ADR 0215).

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use super::{Body, Client, Me, valid_name};
use crate::db::{DEVICE_CODE_LIFE, Device};
use crate::error::Error;
use crate::rates::Limit;
use crate::{Hub, credentials, now};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewDevice {
    /// The account it wants.
    name: String,
    public_key: String,
    challenge: String,
    signature: String,
}

#[derive(Serialize)]
pub struct DeviceCode {
    code: String,
    expires_in: i64,
}

/// From a device that has no account: a code to show, by which the account it names can add it.
pub async fn ask(
    State(hub): State<Arc<Hub>>,
    Extension(Client(client)): Extension<Client>,
    Body(new): Body<NewDevice>,
) -> Result<(StatusCode, Json<DeviceCode>), Error> {
    hub.rates.take(Limit::Enter, &client, Instant::now())?;
    if !valid_name(&new.name) {
        return Err(Error::Name);
    }
    let message = credentials::new_device_message(&hub.host, &new.challenge, &new.name);
    hub.prove(&new.public_key, &new.signature, &message, &new.challenge)?;
    let code = hub
        .db(move |db| db.request_device(&new.name, &new.public_key, now()))
        .await?;
    let code = DeviceCode {
        code,
        expires_in: DEVICE_CODE_LIFE,
    };
    Ok((StatusCode::CREATED, Json(code)))
}

#[derive(Serialize)]
pub struct Devices {
    devices: Vec<Device>,
}

pub async fn list(State(hub): State<Arc<Hub>>, me: Me) -> Result<Json<Devices>, Error> {
    let devices = hub.db(move |db| db.devices(&me.account.id, &me.device)).await?;
    Ok(Json(Devices { devices }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Add {
    code: String,
}

pub async fn add(
    State(hub): State<Arc<Hub>>,
    me: Me,
    Body(shown): Body<Add>,
) -> Result<(StatusCode, Json<Device>), Error> {
    hub.rates.take(Limit::AddDevice, &me.account.id, Instant::now())?;
    let device = hub
        .db(move |db| db.add_device(&me.account.id, &shown.code, now()))
        .await?;
    Ok((StatusCode::CREATED, Json(device)))
}

pub async fn remove(State(hub): State<Arc<Hub>>, me: Me, Path(id): Path<String>) -> Result<StatusCode, Error> {
    hub.db(move |db| db.remove_device(&me.account.id, &id)).await?;
    // Whoever has it may be in an instance.
    hub.forgotten.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes the account at once, whatever its nodes answer: they are asked afterwards, until they do.
pub async fn delete_account(State(hub): State<Arc<Hub>>, me: Me) -> Result<StatusCode, Error> {
    let (files, id) = (hub.clone(), me.account.id.clone());
    hub.db(move |db| {
        db.delete_account(&id, now())?;
        // The account is gone by now. Files that stay behind go with the next package that is removed, or the next start.
        if let Err(e) = db.owned_packages().and_then(|keep| files.store.sweep(&keep)) {
            eprintln!("civbb-hub: packages of a deleted account: {e}");
        }
        Ok(())
    })
    .await?;
    hub.forgotten.notify_one();
    eprintln!("civbb-hub: deleted account {}", me.account.id);
    Ok(StatusCode::NO_CONTENT)
}
