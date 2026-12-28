//! The routes of instances: opening and closing them, links that invite, and tokens to join (ADR 0204).

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use civbb_protocol::token::LIFE;
use civbb_protocol::{AccountId, hex};
use serde::{Deserialize, Serialize};

use super::{Body, Me};
use crate::credentials;
use crate::db::{Instance, Kind, LINK_LIFE, LINK_USES, Listed};
use crate::error::Error;
use crate::nodes::{Node, number};
use crate::{Hub, now};

impl Hub {
    /// The node of that name, if the configuration still has it.
    pub(crate) fn node(&self, name: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.name == name)
    }

    /// Forgets the instance `id` and has it closed.
    async fn forget(&self, id: String) -> Result<(), Error> {
        self.db(move |db| db.forget_instance(&id)).await?;
        self.forgotten.notify_one();
        Ok(())
    }

    /// Has an instance closed that its node may have opened after the hub forgot it.
    async fn close_later(&self, id: String, node: &Node) -> Result<(), Error> {
        let node = node.name.clone();
        self.db(move |db| db.close_later(&id, &node)).await?;
        self.forgotten.notify_one();
        Ok(())
    }

    /// The instance `id`, if `me` may join it.
    async fn instance(&self, me: &Me, id: &str) -> Result<Instance, Error> {
        let (me, id) = (me.account.id.clone(), id.to_owned());
        self.db(move |db| db.instance(&me, &id, now())).await
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    #[serde(rename = "type")]
    kind: Option<Kind>,
    max_players: Option<NonZeroU32>,
}

/// Opens an instance on the first node that takes it, in the order of the configuration.
pub async fn open(
    State(hub): State<Arc<Hub>>,
    me: Me,
    Body(new): Body<Open>,
) -> Result<(StatusCode, Json<Instance>), Error> {
    let kind = new.kind.unwrap_or(Kind::InviteOnly);
    let max_players = new.max_players.map(NonZeroU32::get);
    let mut refused = Error::NodeUnreachable;
    for node in &hub.nodes {
        let id = hex::encode(&credentials::random::<8>()?);
        // Stored first: should this request end halfway, its owner sees the instance and can close it.
        let (owner, key, name) = (me.account.id.clone(), id.clone(), node.name.clone());
        hub.db(move |db| db.add_instance((&owner, &key), &name, kind, max_players, now()))
            .await?;
        let mutes = Listed::default();
        match node.open(&hub.join_key, number(&id)?, max_players, &mutes).await {
            Ok(_) => match hub.instance(&me, &id).await {
                Ok(instance) => return Ok((StatusCode::CREATED, Json(instance))),
                Err(e) => {
                    // Its owner's account was deleted meanwhile, and the node may have been told to close it before it opened it.
                    hub.close_later(id, node).await?;
                    return Err(e);
                }
            },
            Err(e) => {
                eprintln!("civbb-hub: node {:?} opened no instance: {e}", node.name);
                // Only its answer may have been lost.
                hub.forget(id).await?;
                refused = e;
            }
        }
    }
    Err(refused)
}

#[derive(Serialize)]
pub struct Instances {
    instances: Vec<Instance>,
}

pub async fn list(State(hub): State<Arc<Hub>>, me: Me) -> Result<Json<Instances>, Error> {
    let instances = hub.db(move |db| db.instances(&me.account.id, now())).await?;
    Ok(Json(Instances { instances }))
}

pub async fn close(State(hub): State<Arc<Hub>>, me: Me, Path(id): Path<String>) -> Result<StatusCode, Error> {
    let which = id.clone();
    let instance = hub.db(move |db| db.own_instance(&me.account.id, &which)).await?;
    if let Some(node) = hub.node(&instance.node) {
        node.close(number(&id)?).await?;
    }
    // Closes it once more: somebody may have joined, and so opened it again, before it was forgotten.
    hub.forget(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewLink {
    uses: u32,
    expires_in: i64,
}

#[derive(Serialize)]
pub struct Link {
    code: String,
    uses: u32,
    expires_in: i64,
}

pub async fn link(
    State(hub): State<Arc<Hub>>,
    me: Me,
    Path(id): Path<String>,
    Body(NewLink { uses, expires_in }): Body<NewLink>,
) -> Result<(StatusCode, Json<Link>), Error> {
    if !(1..=LINK_USES).contains(&uses) || !(1..=LINK_LIFE).contains(&expires_in) {
        return Err(Error::Body);
    }
    let code = hub
        .db(move |db| db.link(&me.account.id, &id, uses, expires_in, now()))
        .await?;
    Ok((StatusCode::CREATED, Json(Link { code, uses, expires_in })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Enter {
    code: String,
}

pub async fn enter(State(hub): State<Arc<Hub>>, me: Me, Body(link): Body<Enter>) -> Result<Json<Instance>, Error> {
    Ok(Json(
        hub.db(move |db| db.enter(&me.account.id, &link.code, now())).await?,
    ))
}

pub async fn leave(State(hub): State<Arc<Hub>>, me: Me, Path(id): Path<String>) -> Result<StatusCode, Error> {
    hub.db(move |db| db.leave(&me.account.id, &id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// All a client needs to join.
#[derive(Serialize)]
pub struct Ticket {
    token: String,
    expires_in: u64,
    /// Where the node is.
    address: String,
    /// What to trust it by, DER as hex.
    certificate: String,
}

pub async fn token(
    State(hub): State<Arc<Hub>>,
    me: Me,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<Ticket>), Error> {
    let (who, which) = (me.account.id.clone(), id.clone());
    let (instance, mutes, blocks) = hub
        .db(move |db| Ok((db.joining(&who, &which, now())?, db.mutes(&which)?, db.blocks(&who)?)))
        .await?;
    let node = hub.node(&instance.node).ok_or(Error::NodeUnreachable)?;
    // A node forgets a list two minutes after it was told, and a token counts from the time that `open` returns: so before
    // that. An older list that arrives after a newer one is ignored by its count.
    if blocks.changes > 0 {
        node.block(&me.account.id, &blocks).await?;
    }
    hub.remove_first(node, &me.account.id).await?;
    // A node that started anew has forgotten its instances: this opens it again.
    let place = node
        .open(&hub.join_key, number(&id)?, instance.max_players, &mutes)
        .await?;
    // Closed meanwhile? Then nobody else would close what was just opened. And if the device was removed or the account
    // is kept out now, the node may have been told so before it gave the time that the token counts from.
    let (who, device, which) = (me.account.id.clone(), me.device, id.clone());
    let still = hub.db(move |db| match db.has_device(&device)? {
        true => db.admitted(&who, &which, now()),
        false => Err(Error::Session),
    });
    if let Err(e) = still.await {
        hub.close_later(id, node).await?;
        return Err(e);
    }
    let account = hex::array(&me.account.id).ok_or_else(|| Error::Internal("an account's id is no id".into()))?;
    let ticket = Ticket {
        token: hex::encode(&place.token(AccountId(account), &hub.join_key)?.0),
        expires_in: LIFE.as_secs(),
        address: node.address.clone(),
        certificate: hex::encode(&node.certificate),
    };
    (hub.whereabouts).coming(&node.name, &me.account.id, &id, Instant::now());
    Ok((StatusCode::CREATED, Json(ticket)))
}
