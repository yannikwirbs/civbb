//! The network thread (design doc §5 Threads, §12 Transport; ADR 0140): QUIC I/O on its own Tokio runtime, joined to
//! the simulation by bounded queues that the simulation only ever tries, so a frame never waits on the network.

use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use civbb_protocol::pose::{self, Pose};
use civbb_protocol::{
    ALPN, AvatarId, ClientControl, ClientDatagram, InstanceId, Message, PlayerId, ServerControl, ServerDatagram,
    VERSION, frame,
};
use quinn::crypto::rustls::QuicClientConfig;
use quinn::rustls::pki_types::CertificateDer;
use quinn::rustls::{self, RootCertStore};
use tokio::sync::{mpsc, watch};

/// Poses queued for the network thread; the simulation drops a pose rather than wait when it is full.
const POSES: usize = 4;
/// Events queued for the simulation: a few seconds of relayed poses from a full instance. Poses past it are dropped,
/// joins and leaves wait.
const EVENTS: usize = 1024;
/// How long connecting, the hello and the join may take together.
const CONNECT: Duration = Duration::from_secs(10);
/// The name the node's development certificate is issued to (`civbb_node::dev::SERVER_NAME`).
const SERVER_NAME: &str = "localhost";

/// Where to connect and what to join.
#[derive(Clone, Debug)]
pub struct Connect {
    /// The node's UDP address.
    pub addr: SocketAddr,
    /// The node's certificate (DER), trusted explicitly until the hub issues certificates (M1.7).
    pub certificate: Vec<u8>,
    /// The instance to join.
    pub instance: InstanceId,
}

/// What the network thread reports to the simulation.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The node accepted the join.
    Joined {
        /// The local player's id in the instance.
        you: PlayerId,
    },
    /// Another player is in the instance, wearing `avatar` if it named one. A pose from the join snapshot follows
    /// as a [`Event::Pose`].
    PlayerJoined {
        /// The player.
        player: PlayerId,
        /// Its avatar.
        avatar: Option<AvatarId>,
    },
    /// A player wears another avatar.
    Avatar {
        /// The player.
        player: PlayerId,
        /// The avatar.
        avatar: AvatarId,
    },
    /// A player left the instance.
    PlayerLeft(PlayerId),
    /// Another player's newest pose.
    Pose {
        /// Whose.
        player: PlayerId,
        /// The full pose, its update applied.
        pose: Box<Pose>,
    },
    /// The connection is over: refused, lost or left. Nothing follows.
    Ended(String),
}

/// The simulation's end of the network thread. Dropping it leaves the instance and ends the thread.
pub struct Link {
    poses: mpsc::Sender<Pose>,
    avatar: watch::Sender<Option<AvatarId>>,
    events: mpsc::Receiver<Event>,
}

impl Link {
    /// Starts the network thread, which connects to `to.addr` and joins `to.instance`.
    pub fn connect(to: Connect) -> std::io::Result<Link> {
        let (poses, poses_rx) = mpsc::channel(POSES);
        let (events_tx, events) = mpsc::channel(EVENTS);
        let (avatar, avatar_rx) = watch::channel(None);
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        std::thread::Builder::new().name("civbb-net".into()).spawn(move || {
            runtime.block_on(async move {
                let reason = match session(to, poses_rx, avatar_rx, &events_tx).await {
                    Ok(()) => "left".to_owned(),
                    Err(e) => e,
                };
                let _ = events_tx.send(Event::Ended(reason)).await;
            });
        })?;
        Ok(Link { poses, avatar, events })
    }

    /// Hands the player's pose to the network thread; `false` when its queue is full or the connection is over.
    pub fn send(&self, pose: Pose) -> bool {
        self.poses.try_send(pose).is_ok()
    }

    /// Names the avatar the player wears, now or once joined; only the newest one is sent if several wait.
    pub fn set_avatar(&self, avatar: AvatarId) {
        self.avatar.send_replace(Some(avatar));
    }

    /// The next event, if one is waiting.
    pub fn poll(&mut self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

/// A client config that trusts only `certificate` and speaks the protocol's ALPN (as `civbb_node::dev`'s).
fn client_config(certificate: &[u8]) -> Result<quinn::ClientConfig, String> {
    let mut roots = RootCertStore::empty();
    (roots.add(CertificateDer::from(certificate.to_vec()))).map_err(|e| format!("certificate: {e}"))?;
    let mut config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![ALPN.to_vec()];
    let crypto = QuicClientConfig::try_from(config).map_err(|e| e.to_string())?;
    Ok(quinn::ClientConfig::new(Arc::new(crypto)))
}

/// The control stream's receiving half and the bytes read past the last whole frame.
struct Control {
    recv: quinn::RecvStream,
    buf: Vec<u8>,
}

impl Control {
    /// The next message. Cancel-safe: a partial frame stays in `buf` and quinn's `read` loses nothing.
    async fn next(&mut self) -> Result<ServerControl, String> {
        loop {
            if let Some((m, used)) = frame::decode(&self.buf).map_err(|e| format!("node sent {e}"))? {
                self.buf.drain(..used);
                return Ok(m);
            }
            let mut chunk = [0u8; 1024];
            match self.recv.read(&mut chunk).await {
                Ok(Some(n)) => self.buf.extend_from_slice(&chunk[..n]),
                Ok(None) => return Err("the node ended the control stream".into()),
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

/// Connects, says hello, joins, then relays poses both ways until the [`Link`] is dropped or the connection ends.
async fn session(
    to: Connect,
    mut poses: mpsc::Receiver<Pose>,
    mut avatar: watch::Receiver<Option<AvatarId>>,
    events: &mpsc::Sender<Event>,
) -> Result<(), String> {
    let local: SocketAddr = match to.addr {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let mut endpoint = quinn::Endpoint::client(local).map_err(|e| e.to_string())?;
    endpoint.set_default_client_config(client_config(&to.certificate)?);
    let joining = async {
        let conn =
            (endpoint.connect(to.addr, SERVER_NAME).map_err(|e| e.to_string())?.await).map_err(|e| e.to_string())?;
        let (mut send, recv) = conn.open_bi().await.map_err(|e| e.to_string())?;
        let mut control = Control { recv, buf: Vec::new() };
        let hello = ClientControl::Hello {
            version: VERSION,
            build: env!("CARGO_PKG_VERSION").into(),
        };
        let join = ClientControl::Join { instance: to.instance };
        for (m, step) in [(hello, "hello"), (join, "join")] {
            send.write_all(&frame::encode(&m)).await.map_err(|e| e.to_string())?;
            match (step, control.next().await?) {
                ("hello", ServerControl::Welcome { .. }) => {}
                ("join", ServerControl::Joined { you, .. }) => {
                    let _ = events.send(Event::Joined { you }).await;
                }
                (_, ServerControl::Refused { reason }) => return Err(format!("{step} refused: {reason:?}")),
                (_, other) => return Err(format!("node answered the {step} with {other:?}")),
            }
        }
        Ok::<_, String>((conn, send, control))
    };
    let (conn, mut send, mut control) = (tokio::time::timeout(CONNECT, joining).await)
        .map_err(|_| format!("no join within {} s", CONNECT.as_secs()))??;

    let mut sender = pose::Sender::default();
    let mut receivers: HashMap<PlayerId, pose::Receiver> = HashMap::new();
    // An avatar named before the join is sent now.
    avatar.mark_changed();
    loop {
        tokio::select! {
            pose = poses.recv() => {
                let Some(pose) = pose else {
                    // The simulation dropped the link: leave and close.
                    let _ = send.write_all(&frame::encode(&ClientControl::Leave)).await;
                    let _ = send.finish();
                    conn.close(0u32.into(), b"left");
                    endpoint.wait_idle().await;
                    return Ok(());
                };
                let update = sender.update(&pose);
                let datagram = ClientDatagram::Pose { update: update.into() }.encode();
                conn.send_datagram(datagram.into()).map_err(|e| e.to_string())?;
            }
            Ok(()) = avatar.changed() => {
                let named = *avatar.borrow_and_update();
                if let Some(avatar) = named {
                    let m = frame::encode(&ClientControl::Avatar { avatar });
                    send.write_all(&m).await.map_err(|e| e.to_string())?;
                }
            }
            m = control.next() => match m? {
                ServerControl::PlayerJoined { player, avatar, pose } => {
                    let _ = events.send(Event::PlayerJoined { player, avatar }).await;
                    // The join snapshot's pose is the first update of the node's relay: applied and acknowledged
                    // like a relayed one (ADR 0141).
                    if let Some(update) = pose {
                        receive(&conn, &mut receivers, events, player, &update)?;
                    }
                }
                ServerControl::Avatar { player, avatar } => {
                    let _ = events.send(Event::Avatar { player, avatar }).await;
                }
                ServerControl::PlayerLeft { player } => {
                    receivers.remove(&player);
                    let _ = events.send(Event::PlayerLeft(player)).await;
                }
                ServerControl::Refused { reason } => return Err(format!("refused: {reason:?}")),
                other => return Err(format!("node sent {other:?} after the join")),
            },
            d = conn.read_datagram() => {
                let d = d.map_err(|e| e.to_string())?;
                match ServerDatagram::decode(&d) {
                    Ok(ServerDatagram::Ack { seq }) => sender.ack(seq),
                    Ok(ServerDatagram::Pose { player, update }) => {
                        receive(&conn, &mut receivers, events, player, &update)?;
                    }
                    // An undecodable datagram is dropped, as datagrams may be.
                    Err(_) => {}
                }
            }
        }
    }
}

/// Applies a relayed pose update, acknowledges it and reports the pose; a stale one or one without its base is
/// dropped unacknowledged.
fn receive(
    conn: &quinn::Connection,
    receivers: &mut HashMap<PlayerId, pose::Receiver>,
    events: &mpsc::Sender<Event>,
    player: PlayerId,
    update: &pose::Update,
) -> Result<(), String> {
    let Some(pose) = receivers.entry(player).or_default().receive(update) else {
        return Ok(());
    };
    let pose = Box::new(pose.clone());
    let ack = ClientDatagram::Ack {
        acks: vec![(player, update.seq)],
    };
    conn.send_datagram(ack.encode().into()).map_err(|e| e.to_string())?;
    // A full queue drops the pose: the next one supersedes it.
    let _ = events.try_send(Event::Pose { player, pose });
    Ok(())
}
