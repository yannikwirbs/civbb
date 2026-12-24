//! The hub: accounts with device keys, invite codes and friends, over HTTP on SQLite (ADRs 0151, 0201).
//!
//! Everything a client sends is hostile until proven otherwise: `server` bounds connections, `api` requests, `rates` how
//! many, `credentials` decides who somebody is, `db` keeps it.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::net::TcpListener;
use tokio::sync::Mutex;

mod api;
mod credentials;
mod db;
mod error;
mod rates;
mod server;

pub use error::Error;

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
    db: Arc<Mutex<db::Db>>,
}

impl Hub {
    /// Opens the database, or makes it.
    pub fn open(config: Config) -> Result<Hub, Error> {
        let host = config.host.to_ascii_lowercase();
        if host.is_empty() || !host.bytes().all(|c| c.is_ascii_alphanumeric() || b".-:[]".contains(&c)) {
            let why = format!("host {host:?}: only the host and port of an address, as in hub.example.org");
            return Err(Error::Internal(why));
        }
        Ok(Hub {
            host,
            trusted_proxies: config.trusted_proxies.iter().map(IpAddr::to_canonical).collect(),
            invites_per_account: config.invites_per_account,
            patience: config.patience,
            challenges: credentials::Challenges::new()?,
            rates: rates::Rates::default(),
            db: Arc::new(Mutex::new(database(&config.data)?)),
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

fn database(data: &Path) -> Result<db::Db, Error> {
    let mut folder = std::fs::DirBuilder::new();
    folder.recursive(true);
    // The database names people and their friends: for its owner only.
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    (folder.create(data)).map_err(|e| Error::Internal(format!("{}: {e}", data.display())))?;
    db::Db::open(&data.join("hub.db"))
}

/// Seconds since 1970.
fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs() as i64)
}
