//! The node (design doc §12, §12b; ADR 0138): one QUIC endpoint and many instances, each an actor task.
//!
//! [`Node::start`] binds the endpoint with a development certificate and spawns the accept loop; every connection
//! gets a task (`connection`) that speaks the control stream and forwards its datagrams to its instance's actor
//! (`instance`), which relays them to the other players.

mod addresses;
pub mod admin;
mod blocks;
mod congestion;
mod connection;
pub mod dev;
mod door;
mod dressing;
mod grabs;
mod instance;
mod interest;
pub mod items;
pub mod manager;
mod metrics;
mod removed;
pub mod secret;
mod things;
mod validate;
mod voice;
mod world;

use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use addresses::Addresses;
use civbb_protocol::InstanceId;
use civbb_protocol::thing::{Item, MAX_ITEM_NAME, MAX_ITEMS};
use civbb_protocol::token::VerifyingKey;
pub use connection::{GRACE, JOIN};
use door::Door;
pub use instance::PlayerInfo;
use instance::Rules;
use manager::{Limits, Manager};
use quinn::rustls::pki_types::CertificateDer;
pub use validate::Dropped;

/// Players an instance holds unless configured otherwise (design doc §12: full instances of 80).
pub const MAX_PLAYERS: usize = 80;

/// What a node hosts.
#[derive(Debug, Clone)]
pub struct Config {
    /// The UDP address to listen on; port 0 picks a free one.
    pub listen: SocketAddr,
    /// The instances to open at start; [`Manager::open`] opens more.
    pub instances: Vec<InstanceId>,
    /// Players per instance.
    pub max_players: usize,
    /// Whether the instances' worlds allow flying (ADR 0147); a server setting until worlds carry the rule.
    pub flight: bool,
    /// What players may spawn (ADR 0217), as [`items::read`] finds it: at most [`MAX_ITEMS`].
    pub items: Vec<Item>,
    /// The file its certificate and private key are kept in, made at the first start; a new certificate every time without
    /// one ([`dev::server_config`]).
    pub identity: Option<PathBuf>,
    /// The hub whose join tokens it takes, by its public key: then nobody joins without one (ADR 0204). Without a hub everybody
    /// joins who knows an instance's number.
    pub hub: Option<VerifyingKey>,
    /// What the whole node takes on.
    pub limits: Limits,
}

impl Default for Config {
    /// All interfaces, port 7777, no instance, no items, a new certificate, no hub.
    fn default() -> Self {
        Config {
            listen: SocketAddr::from(([0, 0, 0, 0], 7777)),
            instances: Vec::new(),
            max_players: MAX_PLAYERS,
            flight: false,
            items: Vec::new(),
            identity: None,
            hub: None,
            limits: Limits::default(),
        }
    }
}

/// A running node.
pub struct Node {
    /// The address it listens on.
    pub addr: SocketAddr,
    /// Its self-signed certificate, which clients trust explicitly: the hub hands it out with a join token, or its host does.
    pub certificate: CertificateDer<'static>,
    /// Its instances: opening, closing and listing them.
    pub manager: Arc<Manager>,
    endpoint: quinn::Endpoint,
    clock: Clock,
}

/// The node's clock (ADR 0148): microseconds since it started, which clients sync to and stamp poses with.
#[derive(Debug, Clone, Copy)]
pub struct Clock(Instant);

impl Clock {
    /// The time now.
    pub fn now(&self) -> u64 {
        self.0.elapsed().as_micros() as u64
    }
}

impl Node {
    /// Binds the endpoint, opens the instances and accepts connections on the current Tokio runtime.
    pub fn start(config: Config) -> io::Result<Node> {
        // What the protocol could not say.
        if config.items.len() > MAX_ITEMS || config.items.iter().any(|i| i.name.len() > MAX_ITEM_NAME) {
            return Err(io::Error::other("too many items, or one with too long a name"));
        }
        let (certificate, server) = dev::server_config(config.identity.as_deref())?;
        // Quinn's own ids have 24 random bits, and a Retry may give one that is in use: that client cannot join (#366).
        let mut ids = quinn::EndpointConfig::default();
        ids.cid_generator(|| Box::new(quinn_proto::RandomConnectionIdGenerator::default()));
        let socket = std::net::UdpSocket::bind(config.listen)?;
        let endpoint = quinn::Endpoint::new(ids, Some(server), socket, Arc::new(quinn::TokioRuntime))?;
        let addr = endpoint.local_addr()?;
        let clock = Clock(Instant::now());
        let door = config.hub.map(|hub| Door::new(hub, &certificate, clock)).transpose()?;
        let rules = Rules {
            max_players: config.max_players,
            flight: config.flight,
            items: config.items.into(),
        };
        let addresses = Addresses::new(config.limits.connections_per_address);
        let manager = Arc::new(Manager::new(config.limits, rules, door));
        for id in config.instances {
            (manager.open(id, None)).map_err(|e| io::Error::other(format!("instance {}: {e:?}", id.0)))?;
        }
        tokio::spawn(manager::watch_egress(manager.metrics.clone()));
        let (accept, shared) = (endpoint.clone(), manager.clone());
        tokio::spawn(async move {
            while let Some(incoming) = accept.accept().await {
                // A forged source address must not use up somebody else's share (ADR 0251).
                if !incoming.remote_address_validated() {
                    let _ = incoming.retry();
                    continue;
                }
                if accept.open_connections() >= shared.connections() {
                    incoming.refuse();
                    continue;
                }
                let Some(held) = addresses.admit(incoming.remote_address().ip(), Instant::now()) else {
                    incoming.refuse();
                    continue;
                };
                let manager = shared.clone();
                tokio::spawn(async move {
                    if let Ok(conn) = incoming.await {
                        connection::serve(conn, manager, clock).await;
                    }
                    drop(held);
                });
            }
        });
        Ok(Node {
            addr,
            certificate,
            manager,
            endpoint,
            clock,
        })
    }

    /// The messages dropped since the node started, by reason (ADR 0146).
    pub fn dropped(&self) -> Dropped {
        self.manager.metrics.dropped.dropped()
    }

    /// The node's clock (ADR 0148).
    pub fn clock(&self) -> Clock {
        self.clock
    }

    /// Closes every connection and stops accepting. Nobody is told that the others leave, though the connections close one
    /// after the other: clients let them stand still until the node is back (ADR 0190).
    pub fn close(&self) {
        self.endpoint.close(0u32.into(), b"node closing");
    }

    /// [`Node::close`], and waits until the clients have been told, so that the program may end. A client that does not
    /// answer is not waited for longer than a second.
    pub async fn stop(&self) {
        self.close();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(1), self.endpoint.wait_idle()).await;
    }
}
