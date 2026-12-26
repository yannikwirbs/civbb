//! The routes by which an instance's owner names moderators and removes them (ADR 0231).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;

use super::Me;
use super::bans::{Accounts, Whom};
use crate::error::Error;
use crate::{Hub, now};

pub async fn name(State(hub): State<Arc<Hub>>, me: Me, Path((id, other)): Whom) -> Result<StatusCode, Error> {
    hub.db(move |db| db.name_moderator(&me.account.id, &id, &other, now()))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(State(hub): State<Arc<Hub>>, me: Me, Path((id, other)): Whom) -> Result<StatusCode, Error> {
    hub.db(move |db| db.remove_moderator(&me.account.id, &id, &other))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list(State(hub): State<Arc<Hub>>, me: Me, Path(id): Path<String>) -> Result<Json<Accounts>, Error> {
    let accounts = hub.db(move |db| db.moderators(&me.account.id, &id, now())).await?;
    Ok(Json(Accounts { accounts }))
}
