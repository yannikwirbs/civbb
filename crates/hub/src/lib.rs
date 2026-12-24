//! The hub: accounts with device keys, friends, and instances on nodes, over HTTP on SQLite (ADRs 0151, 0201, 0204).
//!
//! Everything a client sends is hostile until proven otherwise: `server` bounds connections, `api` requests, `rates` how
//! many, `credentials` decides who somebody is, `db` keeps it. `nodes` host the instances and believe only what `keys` signs.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use civbb_protocol::hex;
use civbb_protocol::token::SigningKey;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

mod api;
mod credentials;
mod db;
mod error;
mod keys;
mod nodes;
mod rates;
mod server;

pub use error::Error;
pub use nodes::NodeConfig;

/// How a hub runs.
#[derive(Clone, Debug)]
pub struct Config {
    /// The host, and the port unless it is 443, of the address clients use. They sign it.
    pub host: String,
    /// The folder with the database.
    pub data: PathBuf,
    /// Proxies whose `X-Forwarded-For` is believed.
    pub trusted_proxies: Vec<IpAddr>,
    /// Invite codes an account may make in 30 days.
    pub invites_per_account: u32,
    /// The nodes that host instances; a new one goes to the first that takes it.
    pub nodes: Vec<NodeConfig>,
    /// How long a request's head may take, and then the rest of it with its answer.
    pub patience: Duration,
}

/// A hub's state.
pub struct Hub {
    host: String,
    trusted_proxies: Vec<IpAddr>,
    invites_per_account: u32,
    patience: Duration,
    challenges: credentials::Challenges,
    rates: rates::Rates,
    /// Signs join tokens, and nothing else.
    join_key: SigningKey,
    nodes: Vec<nodes::Node>,
    db: Arc<Mutex<db::Db>>,
}

impl Hub {
    /// Opens the database and the key for join tokens, or makes them.
    pub fn open(config: Config) -> Result<Hub, Error> {
        let host = config.host.to_ascii_lowercase();
        if host.is_empty() || !host.bytes().all(|c| c.is_ascii_alphanumeric() || b".-:[]".contains(&c)) {
            let why = format!("host {host:?}: only the host and port of an address, as in hub.example.org");
            return Err(Error::Internal(why));
        }
        let names: BTreeSet<_> = config.nodes.iter().map(|n| &n.name).collect();
        if names.len() < config.nodes.len() {
            return Err(Error::Internal("two nodes have the same name".into()));
        }
        let db = database(&config.data)?;
        Ok(Hub {
            host,
            trusted_proxies: config.trusted_proxies.iter().map(IpAddr::to_canonical).collect(),
            invites_per_account: config.invites_per_account,
            patience: config.patience,
            challenges: credentials::Challenges::new()?,
            rates: rates::Rates::default(),
            join_key: keys::join(&config.data)?,
            nodes: config.nodes.iter().map(nodes::Node::new).collect::<Result<_, _>>()?,
            db: Arc::new(Mutex::new(db)),
        })
    }

    /// Answers requests on `listener` until the process ends.
    pub async fn serve(self, listener: TcpListener) -> std::io::Result<()> {
        let patience = self.patience;
        server::serve(listener, api::router(Arc::new(self)), patience).await
    }

    /// Runs queries off the async threads, one request at a time; the others wait without holding a thread.
    async fn db<T: Send + 'static>(
        &self,
        run: impl FnOnce(&mut db::Db) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let mut db = self.db.clone().lock_owned().await;
        let done = tokio::task::spawn_blocking(move || run(&mut db)).await;
        done.unwrap_or_else(|e| Err(Error::Internal(format!("a query failed: {e}"))))
    }

    /// Checks a device's signature over `message`, which holds `challenge`, and uses the challenge up.
    fn prove(&self, public_key: &str, signature: &str, message: &str, challenge: &str) -> Result<(), Error> {
        if !credentials::signed(public_key, signature, message) {
            return Err(Error::Signature);
        }
        if !self.challenges.spend(challenge, now()) {
            return Err(Error::Challenge);
        }
        Ok(())
    }
}

/// A new invite code from the operator, for the hub with its data in `data`, which may be running.
pub fn invite(data: &Path, days: u32) -> Result<String, Error> {
    database(data)?.invite(None, i64::from(days) * 24 * 60 * 60, now())
}

/// The public half of the key that the hub with its data in `data` signs join tokens with, for its nodes' `hub_key`. Makes the
/// key if there is none.
pub fn key(data: &Path) -> Result<String, Error> {
    folder(data)?;
    Ok(hex::encode(keys::join(data)?.verifying_key().as_bytes()))
}

fn database(data: &Path) -> Result<db::Db, Error> {
    folder(data)?;
    db::Db::open(&data.join("hub.db"))
}

/// Makes the data folder if there is none.
fn folder(data: &Path) -> Result<(), Error> {
    let mut folder = std::fs::DirBuilder::new();
    folder.recursive(true);
    // The database names people and their friends: for its owner only.
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    (folder.create(data)).map_err(|e| Error::Internal(format!("{}: {e}", data.display())))
}

/// Seconds since 1970.
fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs() as i64)
}
