//! The nodes that host the hub's instances, as its configuration names them, and what the hub asks of their admin APIs
//! (ADRs 0157, 0204).

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use axum::http::{Method, Request, StatusCode};
use civbb_protocol::token::{Claims, LIFE, SigningKey};
use civbb_protocol::{AccountId, InstanceId, NodeId, Token, hex};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpStream;

use crate::credentials;
use crate::db::Listed;
use crate::error::Error;
use crate::whereabouts::There;

/// How long a node may take to answer: less than a request to the hub itself may.
const WAIT: Duration = Duration::from_secs(3);
/// Bytes of a node's answer at most.
const ANSWER: usize = 1 << 20;

/// A node in the hub's configuration.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeConfig {
    /// What the hub calls it, for good: its instances are stored under the name.
    pub name: String,
    /// Where players connect, as `host:port`.
    pub address: String,
    /// The address of its admin API.
    pub admin: SocketAddr,
    /// The file with its admin token.
    pub token_file: PathBuf,
    /// The file with its certificate (DER), which players are given to trust.
    pub certificate: PathBuf,
}

/// A node and how to reach it.
pub struct Node {
    pub name: String,
    /// Where players connect.
    pub address: String,
    /// What they trust it by (DER).
    pub certificate: Vec<u8>,
    admin: SocketAddr,
    token: String,
    /// It did not answer the last time. The log tells only when that changes.
    away: AtomicBool,
}

/// The number on its node of the instance with this id.
pub fn number(id: &str) -> Result<InstanceId, Error> {
    let bytes = hex::array(id).ok_or(Error::NotFound)?;
    Ok(InstanceId(u64::from_be_bytes(bytes)))
}

/// The path of an instance in a node's admin API.
fn one(instance: InstanceId) -> String {
    format!("/instances/{}", instance.0)
}

/// What a node says about each of its instances; the hub needs no more of it.
#[derive(Deserialize)]
struct Players {
    instance: u64,
    /// Those whose line was lost count while their seats are kept (ADR 0213).
    players: u32,
    /// Their accounts. A node from before ADR 0228 does not say.
    accounts: Option<Vec<String>>,
}

/// Who is in a node's instances.
pub struct Inside {
    /// The ids of the instances that have players.
    pub busy: HashSet<String>,
    /// Which accounts are where, if the node says so.
    pub who: Option<There>,
}

/// What a node answers when an instance is open.
#[derive(Deserialize)]
struct Ready {
    run: u64,
    clock: u64,
}

impl Node {
    /// Reads the files that `config` names.
    pub fn new(config: &NodeConfig) -> Result<Node, Error> {
        let wrong = |why: String| Error::Internal(format!("node {:?}: {why}", config.name));
        let read = |path: &Path| std::fs::read(path).map_err(|e| wrong(format!("{}: {e}", path.display())));
        let port = config.address.rsplit_once(':').map(|(_, port)| port.parse::<u16>());
        if !matches!(port, Some(Ok(1..))) {
            return Err(wrong(format!(
                "address {:?}: host and port of where players connect",
                config.address
            )));
        }
        let token = String::from_utf8(read(&config.token_file)?);
        let token = token.map_err(|_| wrong(format!("{}: not a token", config.token_file.display())))?;
        Ok(Node {
            name: config.name.clone(),
            address: config.address.clone(),
            certificate: read(&config.certificate)?,
            admin: config.admin,
            token: token.trim().to_owned(),
            away: AtomicBool::new(false),
        })
    }

    /// Has the instance open, whether or not it was, with those muted whom the hub has muted there, and returns the claims of a token
    /// for it: they name this run of the node and an expiry on its clock.
    pub async fn open(
        &self,
        key: &SigningKey,
        instance: InstanceId,
        max_players: Option<u32>,
        mutes: &Listed,
    ) -> Result<Place, Error> {
        let node = NodeId::of(&self.certificate);
        let mut host = json!({
            "hub_key": hex::encode(key.verifying_key().as_bytes()),
            "node": hex::encode(&node.0),
        });
        if let Some(max_players) = max_players {
            host["max_players"] = max_players.into();
        }
        // A node from before ADR 0233 refuses this, so it does without only as long as nobody is muted.
        if mutes.changes > 0 {
            host["muted"] = json!({ "changes": mutes.changes, "accounts": mutes.accounts });
        }
        let (status, answer) = self.ask(Method::PUT, &one(instance), Some(host)).await?;
        let wrong = |why: &str| Err(Error::Internal(format!("node {:?}: {why}", self.name)));
        match status {
            StatusCode::OK => match serde_json::from_slice(&answer) {
                Ok(Ready { run, clock }) => Ok(Place {
                    node,
                    run,
                    instance,
                    clock,
                }),
                Err(e) => wrong(&format!("its answer: {e}")),
            },
            StatusCode::SERVICE_UNAVAILABLE => Err(Error::NodeFull),
            StatusCode::UNAUTHORIZED => wrong("it does not take the token in token_file"),
            StatusCode::CONFLICT if answer == b"hub_key" => wrong(
                "it takes no join tokens of this hub: put what `civbb-hub key` prints into its settings as hub_key",
            ),
            StatusCode::CONFLICT if answer == b"certificate" => {
                wrong("the file in `certificate` is not its certificate")
            }
            other => wrong(&format!("it answered {other}")),
        }
    }

    /// Closes the instance, if it is open.
    pub async fn close(&self, instance: InstanceId) -> Result<(), Error> {
        match self.ask(Method::DELETE, &one(instance), None).await?.0 {
            StatusCode::NO_CONTENT | StatusCode::NOT_FOUND => Ok(()),
            other => Err(Error::Internal(format!(
                "node {:?}: closing: it answered {other}",
                self.name
            ))),
        }
    }

    /// Has the account leave the instance, or all. Tokens for it from before count no more.
    pub async fn remove(&self, account: &str, from: Option<InstanceId>) -> Result<(), Error> {
        let path = format!("{}/players/{account}", from.map(one).unwrap_or_default());
        match self.ask(Method::DELETE, &path, None).await?.0 {
            StatusCode::NO_CONTENT => Ok(()),
            other => Err(Error::Internal(format!(
                "node {:?}: removing an account: it answered {other}",
                self.name
            ))),
        }
    }

    /// Tells the node whom the account has blocked (ADR 0245). It ignores a list whose count of changes is not newer.
    pub async fn block(&self, account: &str, blocks: &Listed) -> Result<(), Error> {
        let path = format!("/accounts/{account}/blocks");
        let list = json!({ "changes": blocks.changes, "accounts": blocks.accounts });
        match self.ask(Method::PUT, &path, Some(list)).await?.0 {
            StatusCode::NO_CONTENT => Ok(()),
            other => Err(Error::Internal(format!(
                "node {:?}: blocks: it answered {other}",
                self.name
            ))),
        }
    }

    /// Who is in its instances.
    pub async fn inside(&self) -> Result<Inside, Error> {
        let (status, answer) = self.ask(Method::GET, "/instances", None).await?;
        let wrong = |why: String| Error::Internal(format!("node {:?}: its instances: {why}", self.name));
        if status != StatusCode::OK {
            return Err(wrong(format!("it answered {status}")));
        }
        let all: Vec<Players> = serde_json::from_slice(&answer).map_err(|e| wrong(e.to_string()))?;
        let (mut busy, mut who) = (HashSet::new(), Some(There::new()));
        for i in all {
            let id = hex::encode(&i.instance.to_be_bytes());
            match (&mut who, i.accounts) {
                (Some(who), Some(accounts)) => {
                    for account in accounts {
                        who.entry(account).or_default().push(id.clone());
                    }
                }
                _ => who = None,
            }
            if i.players > 0 {
                busy.insert(id);
            }
        }
        Ok(Inside { busy, who })
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> Result<(StatusCode, Vec<u8>), Error> {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, self.admin.to_string())
            .header(AUTHORIZATION, format!("Bearer {}", self.token))
            .header(CONTENT_TYPE, "application/json")
            .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
            .map_err(|e| Error::Internal(format!("node {:?}: {e}", self.name)))?;
        let answer = async {
            let stream = TcpStream::connect(self.admin).await?;
            let (mut send, connection) = http1::handshake(TokioIo::new(stream)).await?;
            let ask = async move {
                let answer = send.send_request(request).await?;
                let status = answer.status();
                let body = to_bytes(Body::new(answer.into_body()), ANSWER).await?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>((status, body.to_vec()))
            };
            // The connection has to be driven for its answer, and ends once `send` is gone.
            let (answer, _) = tokio::join!(ask, connection);
            answer
        };
        let why = match tokio::time::timeout(WAIT, answer).await {
            Ok(Ok(answer)) => {
                if self.away.swap(false, Relaxed) {
                    eprintln!("civbb-hub: node {:?} answers again", self.name);
                }
                return Ok(answer);
            }
            Ok(Err(e)) => e.to_string(),
            Err(_) => "no answer in time".into(),
        };
        if !self.away.swap(true, Relaxed) {
            eprintln!("civbb-hub: node {:?} at {}: {why}", self.name, self.admin);
        }
        Err(Error::NodeUnreachable)
    }
}

/// An open instance on a run of its node, for which tokens can be signed.
pub struct Place {
    node: NodeId,
    run: u64,
    instance: InstanceId,
    /// The node's clock when it answered.
    clock: u64,
}

impl Place {
    /// A token that lets `account` in once.
    pub fn token(&self, account: AccountId, key: &SigningKey) -> Result<Token, Error> {
        let claims = Claims {
            node: self.node,
            run: self.run,
            instance: self.instance,
            account,
            id: credentials::random()?,
            expires: self.clock.saturating_add(LIFE.as_micros() as u64),
        };
        Ok(claims.sign(key))
    }
}
