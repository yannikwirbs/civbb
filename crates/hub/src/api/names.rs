//! The route that gives the names of the players in an instance (ADR 0242): a node announces only their ids.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;

use super::bans::Accounts;
use super::{Body, Me};
use crate::error::Error;
use crate::{Hub, now};

/// Ids that one question holds at most.
const NAMES: usize = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskNames {
    accounts: Vec<String>,
}

pub async fn names(
    State(hub): State<Arc<Hub>>,
    me: Me,
    Path(id): Path<String>,
    Body(ask): Body<AskNames>,
) -> Result<Json<Accounts>, Error> {
    if !(1..=NAMES).contains(&ask.accounts.len()) {
        return Err(Error::Body);
    }
    let accounts = hub
        .db(move |db| db.names(&me.account.id, &id, &ask.accounts, now()))
        .await?;
    Ok(Json(Accounts { accounts }))
}
