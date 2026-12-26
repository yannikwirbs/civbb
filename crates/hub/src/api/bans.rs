//! The routes by which an instance's owner kicks, bans and locks (ADR 0226). The hub keeps it and gives no tokens; a node only removes.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use super::{Body, Me};
use crate::db::{Account, Instance};
use crate::error::Error;
use crate::{Hub, now};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    locked: bool,
}

pub async fn lock(
    State(hub): State<Arc<Hub>>,
    me: Me,
    Path(id): Path<String>,
    Body(Change { locked }): Body<Change>,
) -> Result<Json<Instance>, Error> {
    Ok(Json(hub.db(move |db| db.lock(&me.account.id, &id, locked)).await?))
}

/// The path of an account at an instance.
type Whom = Path<(String, String)>;

impl Hub {
    async fn keep_out(&self, me: Me, Path((id, other)): Whom, for_good: bool) -> Result<StatusCode, Error> {
        self.db(move |db| db.keep_out(&me.account.id, &id, &other, for_good, now()))
            .await?;
        self.forgotten.notify_one();
        Ok(StatusCode::NO_CONTENT)
    }
}

pub async fn kick(State(hub): State<Arc<Hub>>, me: Me, whom: Whom) -> Result<StatusCode, Error> {
    hub.keep_out(me, whom, false).await
}

pub async fn ban(State(hub): State<Arc<Hub>>, me: Me, whom: Whom) -> Result<StatusCode, Error> {
    hub.keep_out(me, whom, true).await
}

pub async fn unban(State(hub): State<Arc<Hub>>, me: Me, Path((id, other)): Whom) -> Result<StatusCode, Error> {
    hub.db(move |db| db.let_back(&me.account.id, &id, &other, now()))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct Bans {
    accounts: Vec<Account>,
}

pub async fn list(State(hub): State<Arc<Hub>>, me: Me, Path(id): Path<String>) -> Result<Json<Bans>, Error> {
    let accounts = hub.db(move |db| db.banned(&me.account.id, &id)).await?;
    Ok(Json(Bans { accounts }))
}
