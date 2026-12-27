//! The routes by which an account blocks others (ADR 0245). The hub keeps the list; nodes keep the two apart.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;

use super::Me;
use super::bans::Accounts;
use crate::error::Error;
use crate::{Hub, now};

impl Hub {
    async fn set_block(&self, me: Me, other: String, blocked: bool) -> Result<StatusCode, Error> {
        self.db(move |db| match blocked {
            true => db.block(&me.account.id, &other, now()),
            false => db.unblock(&me.account.id, &other),
        })
        .await?;
        self.forgotten.notify_one();
        Ok(StatusCode::NO_CONTENT)
    }
}

pub async fn block(State(hub): State<Arc<Hub>>, me: Me, Path(other): Path<String>) -> Result<StatusCode, Error> {
    hub.set_block(me, other, true).await
}

pub async fn unblock(State(hub): State<Arc<Hub>>, me: Me, Path(other): Path<String>) -> Result<StatusCode, Error> {
    hub.set_block(me, other, false).await
}

pub async fn list(State(hub): State<Arc<Hub>>, me: Me) -> Result<Json<Accounts>, Error> {
    let accounts = hub.db(move |db| db.blocked(&me.account.id)).await?;
    Ok(Json(Accounts { accounts }))
}
