//! The node (design doc §12, §12b; ADR 0138): one QUIC endpoint and many instances, each an actor task.
//!
//! [`Node::start`] binds the endpoint with a development certificate and spawns the accept loop; every connection
//! gets a task (`connection`) that speaks the control stream and forwards its datagrams to its instance's actor
//! (`instance`), which relays them to the other players.

mod connection;
pub mod dev;
mod instance;
mod interest;
mod validate;

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use civbb_protocol::InstanceId;
pub use connection::JOIN;
use quinn::rustls::pki_types::CertificateDer;
use tokio::sync::mpsc;
pub use validate::Dropped;

/// Players an instance holds unless configured otherwise (design doc §12: full instances of 80).
pub const MAX_PLAYERS: usize = 80;
/// Events queued for one instance; poses past it are dropped, joins and leaves wait.
const INSTANCE_QUEUE: usize = 1024;
/// Connections past every instance's capacity that may still connect, to be told the node is full.
const SPARE_CONNECTIONS: usize = 64;

/// What a node hosts.
#[derive(Debug, Clone)]
pub struct Config {
    /// The UDP address to listen on; port 0 picks a free one.
    pub listen: SocketAddr,
    /// The instances to open at start (the hub creates them through the node's API later, #189).
    pub instances: Vec<InstanceId>,
    /// Players per instance.
    pub max_players: usize,
    /// Whether the instances' worlds allow flying (ADR 0147); a server setting until worlds carry the rule.
    pub flight: bool,
}

/// The instances by id: the queue of each one's actor.
type Instances = HashMap<InstanceId, mpsc::Sender<instance::Event>>;

/// A running node.
pub struct Node {
    /// The address it listens on.
    pub addr: SocketAddr,
    /// Its self-signed certificate, which clients trust explicitly until the hub issues certificates (M1.7).
    pub certificate: CertificateDer<'static>,
    endpoint: quinn::Endpoint,
    counters: Arc<validate::Counters>,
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
        let (certificate, server) = dev::server_config()?;
        let endpoint = quinn::Endpoint::server(server, config.listen)?;
        let addr = endpoint.local_addr()?;
        let counters = Arc::new(validate::Counters::default());
        let clock = Clock(Instant::now());
        let mut instances = Instances::new();
        for id in config.instances {
            let (tx, rx) = mpsc::channel(INSTANCE_QUEUE);
            tokio::spawn(instance::run(
                id,
                config.max_players,
                config.flight,
                rx,
                counters.clone(),
            ));
            instances.insert(id, tx);
        }
        let instances = Arc::new(instances);
        let accept = endpoint.clone();
        let (shared, max_players) = (counters.clone(), config.max_players);
        tokio::spawn(async move {
            let most = instances.len() * max_players + SPARE_CONNECTIONS;
            while let Some(incoming) = accept.accept().await {
                if accept.open_connections() >= most {
                    incoming.refuse();
                    continue;
                }
                let (instances, counters) = (instances.clone(), shared.clone());
                tokio::spawn(async move {
                    if let Ok(conn) = incoming.await {
                        connection::serve(conn, instances, max_players, counters, clock).await;
                    }
                });
            }
        });
        Ok(Node {
            addr,
            certificate,
            endpoint,
            counters,
            clock,
        })
    }

    /// The messages dropped since the node started, by reason (ADR 0146).
    pub fn dropped(&self) -> Dropped {
        self.counters.dropped()
    }

    /// The node's clock (ADR 0148).
    pub fn clock(&self) -> Clock {
        self.clock
    }

    /// Closes every connection and stops accepting.
    pub fn close(&self) {
        self.endpoint.close(0u32.into(), b"node closing");
    }
}
