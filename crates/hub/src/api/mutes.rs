//! The routes by which an instance's owner and moderators mute somebody for everybody in it (ADR 0233). The hub keeps it; the node drops
//! the voice.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;

use super::Me;
use super::bans::{Accounts, Whom};
use crate::error::Error;
use crate::{Hub, now};

impl Hub {
    async fn set_mute(&self, me: Me, Path((id, other)): Whom, muted: bool) -> Result<StatusCode, Error> {
        self.db(move |db| match muted {
            true => db.mute(&me.account.id, &id, &other, now()),
            false => db.unmute(&me.account.id, &id, &other, now()),
        })
        .await?;
        self.forgotten.notify_one();
        Ok(StatusCode::NO_CONTENT)
    }
}

pub async fn mute(State(hub): State<Arc<Hub>>, me: Me, whom: Whom) -> Result<StatusCode, Error> {
    hub.set_mute(me, whom, true).await
}

pub async fn unmute(State(hub): State<Arc<Hub>>, me: Me, whom: Whom) -> Result<StatusCode, Error> {
    hub.set_mute(me, whom, false).await
}

pub async fn list(State(hub): State<Arc<Hub>>, me: Me, Path(id): Path<String>) -> Result<Json<Accounts>, Error> {
    let accounts = hub.db(move |db| db.muted(&me.account.id, &id, now())).await?;
    Ok(Json(Accounts { accounts }))
}
