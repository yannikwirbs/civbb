//! The admin API (ADR 0157): HTTP with JSON on a local address, every request carrying the node's token. The CLI
//! uses it, Prometheus scrapes it, and a hub opens instances through it (ADR 0204).
//!
//! | Request | Answer |
//! | --- | --- |
//! | `GET /instances` | 200, `[Listed]`: an [`Instance`] and the accounts in it |
//! | `POST /instances` with an [`Open`] | 201 and the `Instance`; 409 `exists`; 503 `full` |
//! | `PUT /instances/{id}` with a [`Host`] | opens it unless it is open, and mutes: 200 and [`Ready`]; 400; 409 `hub_key` or `certificate`; 503 `full` |
//! | `DELETE /instances/{id}` | 204; 404 |
//! | `GET /instances/{id}/players` | 200, `[Player]`; 404 |
//! | `DELETE /instances/{id}/players/{account}` | 204, whether or not it was there: it leaves, and needs a new token to come back |
//! | `DELETE /players/{account}` | 204: the same for every instance |
//! | `PUT /accounts/{account}/blocks` with [`Blocks`] | 204, whether or not it is here: who it is apart from; 400 `account` |
//! | `GET /metrics` | 200, Prometheus text |

use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use civbb_protocol::{AccountId, InstanceId, hex};
use serde::{Deserialize, Serialize};

use crate::manager::{InstanceInfo, Manager, OpenError};

/// How long [`request`] waits for the node.
const WAIT: Duration = Duration::from_secs(10);

/// A request to open an instance.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    /// Its id.
    pub instance: u64,
    /// Players it holds at most; the node's maximum if absent or larger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_players: Option<usize>,
}

/// A hub's request to have an instance open. It says whom the hub believes to speak with, so that a mistake in either's settings
/// shows here and not as players nobody lets in, or an instance open to all.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Host {
    /// The public key of the hub's join tokens, as hex.
    pub hub_key: String,
    /// The [`civbb_protocol::NodeId`] of the certificate the hub hands out, as hex.
    pub node: String,
    /// As in [`Open`], if it is not open yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_players: Option<usize>,
    /// Whom nobody hears there; if absent, that stays as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<Muted>,
}

/// Whom nobody hears in an instance, whether they are there or not (ADR 0233). Everybody else is heard.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Muted {
    /// The hub's count of the changes, from 1 on. An older state than the instance has does nothing, so requests may overtake each other.
    pub changes: u64,
    /// Their accounts, as hex.
    pub accounts: Vec<String>,
}

/// Whom an account has blocked: it and each of them get nothing of each other (ADR 0245).
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blocks {
    /// The hub's count of the changes. A state that is not newer than one the node has does nothing.
    pub changes: u64,
    /// Their accounts, as hex, all of them.
    pub accounts: Vec<String>,
}

/// What a hub needs to sign a token ([`civbb_protocol::token::Claims`]) for an instance that is open.
#[derive(Debug, Serialize, Deserialize)]
pub struct Ready {
    /// This start of the node.
    pub run: u64,
    /// The node's clock now, in microseconds.
    pub clock: u64,
}

/// An open instance.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Instance {
    /// Its id.
    pub instance: u64,
    /// Players in it.
    pub players: usize,
    /// Players it holds at most.
    pub max_players: usize,
    /// Where clients connect to join it.
    pub address: String,
}

/// An instance in the list: a hub learns with one request who is where (ADR 0228).
#[derive(Debug, Serialize)]
struct Listed {
    #[serde(flatten)]
    instance: Instance,
    /// Its players' accounts as hex, also while a lost line keeps their seats. Empty on a node without a hub.
    accounts: Vec<String>,
}

/// A player in an instance.
#[derive(Debug, Serialize, Deserialize)]
pub struct Player {
    /// Its id in the instance.
    pub player: u16,
    /// Its account as hex, on a node of a hub.
    pub account: Option<String>,
    /// The address it connects from.
    pub address: SocketAddr,
    /// The round trip to it, in milliseconds.
    pub rtt_ms: f64,
    /// The avatar it wears, as hex, once named.
    pub avatar: Option<String>,
}

struct Api {
    manager: Arc<Manager>,
    token: String,
    address: String,
}

impl Api {
    fn instance(&self, i: InstanceInfo) -> Instance {
        Instance {
            instance: i.instance.0,
            players: i.players,
            max_players: i.max_players,
            address: self.address.clone(),
        }
    }
}

/// Serves the API on `listener` for requests bearing `token`; `address` is where clients reach the node.
pub async fn serve(
    listener: tokio::net::TcpListener,
    manager: Arc<Manager>,
    token: String,
    address: String,
) -> io::Result<()> {
    let api = Arc::new(Api {
        manager,
        token,
        address,
    });
    let app = Router::new()
        .route("/instances", get(instances).post(open))
        .route("/instances/{id}", delete(close).put(host))
        .route("/instances/{id}/players", get(players))
        .route("/instances/{id}/players/{account}", delete(remove))
        .route("/players/{account}", delete(remove_everywhere))
        .route("/accounts/{account}/blocks", put(block))
        .route("/metrics", get(metrics))
        // Around the fallback too: without the token nothing tells which paths exist.
        .layer(middleware::from_fn_with_state(api.clone(), authorise))
        .with_state(api);
    axum::serve(listener, app).await
}

async fn authorise(State(api): State<Arc<Api>>, request: Request, next: Next) -> Response {
    let given = (request.headers().get(AUTHORIZATION)).and_then(|v| v.as_bytes().strip_prefix(b"Bearer "));
    if given.is_some_and(|t| same(t, api.token.as_bytes())) {
        next.run(request).await
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}

/// Whether two tokens are equal, in a time that does not tell where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

async fn instances(State(api): State<Arc<Api>>) -> Json<Vec<Listed>> {
    let mut all = Vec::new();
    for i in api.manager.instances() {
        // None if it closes just now.
        let players = api.manager.players(i.instance).await.unwrap_or_default();
        let accounts = players.iter().filter_map(|p| p.account);
        all.push(Listed {
            accounts: accounts.map(|a| hex::encode(&a.0)).collect(),
            instance: api.instance(i),
        });
    }
    Json(all)
}

async fn open(State(api): State<Arc<Api>>, Json(open): Json<Open>) -> Response {
    match api.manager.open(InstanceId(open.instance), open.max_players) {
        Ok(i) => {
            eprintln!(
                "civbb-node: opened instance {} for {} players",
                open.instance, i.max_players
            );
            (StatusCode::CREATED, Json(api.instance(i))).into_response()
        }
        Err(OpenError::Exists) => (StatusCode::CONFLICT, "exists").into_response(),
        Err(OpenError::Full) => (StatusCode::SERVICE_UNAVAILABLE, "full").into_response(),
    }
}

async fn host(State(api): State<Arc<Api>>, Path(id): Path<u64>, Json(host): Json<Host>) -> Response {
    let Some(door) = (api.manager.door.as_ref()).filter(|d| host.hub_key == hex::encode(d.hub.as_bytes())) else {
        return (StatusCode::CONFLICT, "hub_key").into_response();
    };
    if host.node != hex::encode(&door.node.0) {
        return (StatusCode::CONFLICT, "certificate").into_response();
    }
    let muted = host.muted.map(|m| {
        let accounts = m.accounts.iter().map(|a| hex::array(a).map(AccountId));
        accounts.collect::<Option<_>>().map(|accounts| (m.changes, accounts))
    });
    if muted == Some(None) {
        return (StatusCode::BAD_REQUEST, "account").into_response();
    }
    match api.manager.open(InstanceId(id), host.max_players) {
        Err(OpenError::Full) => return (StatusCode::SERVICE_UNAVAILABLE, "full").into_response(),
        Ok(i) => eprintln!(
            "civbb-node: opened instance {id} for {} players, for the hub",
            i.max_players
        ),
        Err(OpenError::Exists) => {}
    }
    // Before the answer: whoever joins with a token that the hub signs then is muted from the start.
    if let Some(Some((changes, accounts))) = muted {
        api.manager.mute(InstanceId(id), changes, accounts).await;
    }
    Json(Ready {
        run: door.run,
        clock: door.clock.now(),
    })
    .into_response()
}

async fn close(State(api): State<Arc<Api>>, Path(id): Path<u64>) -> StatusCode {
    if api.manager.close(InstanceId(id)).await {
        eprintln!("civbb-node: closed instance {id}");
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

async fn players(State(api): State<Arc<Api>>, Path(id): Path<u64>) -> Response {
    let Some(players) = api.manager.players(InstanceId(id)).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let players: Vec<Player> = (players.into_iter())
        .map(|p| Player {
            player: p.player.0,
            account: p.account.map(|a| hex::encode(&a.0)),
            address: p.address,
            rtt_ms: p.rtt.as_secs_f64() * 1000.0,
            avatar: p.avatar.map(|a| hex::encode(&a.0)),
        })
        .collect();
    Json(players).into_response()
}

async fn remove(State(api): State<Arc<Api>>, Path((id, account)): Path<(u64, String)>) -> StatusCode {
    take_out(&api, &account, Some(InstanceId(id))).await
}

async fn remove_everywhere(State(api): State<Arc<Api>>, Path(account): Path<String>) -> StatusCode {
    take_out(&api, &account, None).await
}

async fn take_out(api: &Api, account: &str, from: Option<InstanceId>) -> StatusCode {
    let Some(id) = hex::array(account) else {
        return StatusCode::BAD_REQUEST;
    };
    api.manager.remove(AccountId(id), from).await;
    match from {
        Some(InstanceId(i)) => eprintln!("civbb-node: removed account {account} from instance {i}"),
        None => eprintln!("civbb-node: removed account {account}"),
    }
    StatusCode::NO_CONTENT
}

/// Logs nothing: whom somebody blocks is nobody's business.
async fn block(State(api): State<Arc<Api>>, Path(account): Path<String>, Json(blocks): Json<Blocks>) -> Response {
    let id = |a: &str| hex::array(a).map(AccountId);
    let accounts: Option<BTreeSet<_>> = blocks.accounts.iter().map(|a| id(a)).collect();
    let (Some(account), Some(accounts)) = (id(&account), accounts) else {
        return (StatusCode::BAD_REQUEST, "account").into_response();
    };
    api.manager.block(account, blocks.changes, accounts).await;
    StatusCode::NO_CONTENT.into_response()
}

async fn metrics(State(api): State<Arc<Api>>) -> String {
    api.manager.metrics()
}

/// One request to a node's admin API: the status and the body. HTTP/1.0, so the body ends with the connection.
pub fn request(
    address: SocketAddr,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&Open>,
) -> io::Result<(u16, String)> {
    let mut stream = TcpStream::connect_timeout(&address, WAIT)?;
    stream.set_read_timeout(Some(WAIT))?;
    let body = body.map(serde_json::to_string).transpose()?.unwrap_or_default();
    // In one write: the node may refuse and close before a body sent later arrives, which resets the connection.
    let request = format!(
        "{method} {path} HTTP/1.0\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes())?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "not an HTTP answer");
    let (head, body) = answer.split_once("\r\n\r\n").ok_or_else(bad)?;
    let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or_else(bad)?;
    Ok((status, body.to_owned()))
}
