//! The network thread (design doc §5 Threads, §12 Transport; ADR 0140): QUIC I/O on its own Tokio runtime, joined to
//! the simulation by bounded queues that the simulation only ever tries, so a frame never waits on the network.

use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use civbb_protocol::message::MAX_ACKS;
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::{
    ALPN, AvatarId, ClientControl, ClientDatagram, InstanceId, Message, PlayerId, ServerControl, ServerDatagram,
    VERSION, frame,
};
use quinn::congestion::{Controller, ControllerFactory};
use quinn::crypto::rustls::QuicClientConfig;
use quinn::rustls::pki_types::CertificateDer;
use quinn::rustls::{self, RootCertStore};
use tokio::sync::{mpsc, watch};

use super::clock::{self, Clock, Estimator};

/// Poses queued for the network thread; the simulation drops a pose rather than wait when it is full.
const POSES: usize = 4;
/// Events queued for the simulation: a few seconds of relayed poses from a full instance. Poses past it are dropped,
/// joins and leaves wait.
const EVENTS: usize = 1024;
/// Voice frames queued for the network thread; a frame that finds it full is lost.
const SPOKEN: usize = 8;
/// Voice frames queued for the voice thread: a quarter of a second of the twelve speakers a node forwards.
const HEARD: usize = 128;
/// The other players a client believes in: more than six times a full instance (design doc §12). The node is not trusted, and
/// each costs an island.
const PLAYERS: usize = 512;
/// The error of a node whose pong cannot be.
const CLOCK: &str = "the node sent an impossible time";
/// How long connecting, the hello and the join may take together.
const CONNECT: Duration = Duration::from_secs(10);
/// The name the node's development certificate is issued to (`civbb_node::dev::SERVER_NAME`).
const SERVER_NAME: &str = "localhost";
/// Time between pings once joined (ADR 0148).
const PING: Duration = Duration::from_secs(1);
/// Time between acknowledgement datagrams, each with the newest update applied per player: one datagram per pose
/// would be 2,370 a second in a full instance. A base one interval older costs a delta nothing.
const ACKS: Duration = Duration::from_millis(33);

/// Bytes that may be on the way to the node unacknowledged ([`Steady`]): everything a client sends in a full instance, about
/// 20 kB/s, until the node gives a silent client up after 10 s.
const WINDOW: u64 = 256 * 1024;

/// A frame the player said: its count, its time and the packet.
type Spoken = (u16, i64, Vec<u8>);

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
    /// Everyone who was in the instance at the join has been reported, with the poses they had.
    Present,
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
        /// The server time it was sampled at, in microseconds.
        time: i64,
        /// The server time it arrived at.
        arrival: i64,
        /// The full pose, its update applied.
        pose: Box<Pose>,
    },
    /// The connection is over: refused, lost or left. Nothing follows.
    Ended(String),
}

/// A frame of another player's voice.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    /// Whose.
    pub player: PlayerId,
    /// The speaker's count of its frames.
    pub seq: u16,
    /// The server time of its first sample, in microseconds.
    pub time: i64,
    /// The server time it arrived at.
    pub arrival: i64,
    /// The Opus packet, as untrusted as its sender.
    pub frame: Vec<u8>,
}

/// The voice thread's end of the network thread ([`Link::voice`]).
pub struct Line {
    spoken: mpsc::Sender<Spoken>,
    heard: mpsc::Receiver<Heard>,
    clock: Arc<Clock>,
}

impl Line {
    /// Sends the player's `seq`th voice frame, an Opus packet recorded from server time `time` on; `false` when the queue
    /// is full or the connection is over.
    pub fn send(&self, seq: u16, time: i64, frame: Vec<u8>) -> bool {
        self.spoken.try_send((seq, time, frame)).is_ok()
    }

    /// The next frame heard, if one is waiting.
    pub fn poll(&mut self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }

    /// The server clock now, in microseconds.
    pub fn server_time(&self) -> i64 {
        self.clock.now()
    }
}

/// The simulation's end of the network thread. Dropping it leaves the instance and ends the thread.
pub struct Link {
    poses: mpsc::Sender<(i64, Pose)>,
    avatar: watch::Sender<Option<AvatarId>>,
    events: mpsc::Receiver<Event>,
    clock: Arc<Clock>,
    line: Option<Line>,
}

impl Link {
    /// Starts the network thread, which connects to `to.addr` and joins `to.instance`.
    pub fn connect(to: Connect) -> std::io::Result<Link> {
        let (poses, poses_rx) = mpsc::channel(POSES);
        let (events_tx, events) = mpsc::channel(EVENTS);
        let (avatar, avatar_rx) = watch::channel(None);
        let (spoken, spoken_rx) = mpsc::channel(SPOKEN);
        let (heard_tx, heard) = mpsc::channel(HEARD);
        let clock = Arc::new(Clock::default());
        let shared = clock.clone();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        std::thread::Builder::new().name("civbb-net".into()).spawn(move || {
            prioritise();
            runtime.block_on(async move {
                let reason = match session(to, poses_rx, avatar_rx, &events_tx, (spoken_rx, heard_tx), &shared).await {
                    Ok(()) => "left".to_owned(),
                    Err(e) => e,
                };
                let _ = events_tx.send(Event::Ended(reason)).await;
            });
        })?;
        Ok(Link {
            poses,
            avatar,
            events,
            line: Some(Line {
                spoken,
                heard,
                clock: clock.clone(),
            }),
            clock,
        })
    }

    /// The end for the voice thread, once. Without it, or once it is dropped, voices are not kept.
    pub fn voice(&mut self) -> Option<Line> {
        self.line.take()
    }

    /// Hands the player's pose, stamped with the server time now, to the network thread; `false` when its queue is
    /// full or the connection is over.
    pub fn send(&self, pose: Pose) -> bool {
        self.poses.try_send((self.clock.now(), pose)).is_ok()
    }

    /// The server clock now, in microseconds: synced before [`Event::Joined`], refined by a ping a second.
    pub fn server_time(&self) -> i64 {
        self.clock.now()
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

/// Lets the calling thread run before the frame's and other programs' threads: a voice frame that waits for them is late
/// (ADR 0166).
fn prioritise() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
        // SAFETY: the pseudo handle of the calling thread is always valid.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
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
    // The client opens the only stream; a node has none to open.
    let mut transport = quinn::TransportConfig::default();
    transport
        .max_concurrent_bidi_streams(0u32.into())
        .max_concurrent_uni_streams(0u32.into())
        .congestion_controller_factory(Arc::new(Steady));
    let mut client = quinn::ClientConfig::new(Arc::new(crypto));
    client.transport_config(Arc::new(transport));
    Ok(client)
}

/// A congestion window that stays at [`WINDOW`] (ADR 0171). What a client sends is little and paced by its frames, so slowing
/// down saves nothing. The usual controllers' windows are full after seconds without an acknowledgement, and smaller after
/// every stall; then nothing is sent until a probe gets through, which takes up to as long again as the stall.
#[derive(Clone)]
struct Steady;

impl ControllerFactory for Steady {
    fn build(self: Arc<Self>, _: Instant, _: u16) -> Box<dyn Controller> {
        Box::new(Steady)
    }
}

impl Controller for Steady {
    fn on_congestion_event(&mut self, _: Instant, _: Instant, _: bool, _: u64) {}

    fn on_mtu_update(&mut self, _: u16) {}

    fn window(&self) -> u64 {
        WINDOW
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Steady)
    }

    fn initial_window(&self) -> u64 {
        WINDOW
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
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

/// Sends `m` on the control stream and returns the answer; a refusal is the error.
async fn ask(
    send: &mut quinn::SendStream,
    control: &mut Control,
    m: &ClientControl,
    step: &str,
) -> Result<ServerControl, String> {
    send.write_all(&frame::encode(m)).await.map_err(|e| e.to_string())?;
    match control.next().await? {
        ServerControl::Refused { reason } => Err(format!("{step} refused: {reason:?}")),
        answer => Ok(answer),
    }
}

/// Connects, says hello, syncs the clock, joins, then relays poses both ways until the [`Link`] is dropped or the
/// connection ends.
async fn session(
    to: Connect,
    mut poses: mpsc::Receiver<(i64, Pose)>,
    mut avatar: watch::Receiver<Option<AvatarId>>,
    events: &mpsc::Sender<Event>,
    (mut spoken, heard): (mpsc::Receiver<Spoken>, mpsc::Sender<Heard>),
    clock: &Clock,
) -> Result<(), String> {
    let mut estimator = Estimator::default();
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
        match ask(&mut send, &mut control, &hello, "hello").await? {
            ServerControl::Welcome { .. } => {}
            other => return Err(format!("node answered the hello with {other:?}")),
        }
        // The clock is synced before the join, so every pose this client sends or receives has a server time.
        let sent = clock.local() as u64;
        let ping = ClientControl::Ping { time: sent };
        match ask(&mut send, &mut control, &ping, "ping").await? {
            ServerControl::Pong { server, .. } => clock.set(estimator.pong(sent, server, clock.local()).ok_or(CLOCK)?),
            other => return Err(format!("node answered the ping with {other:?}")),
        }
        let join = ClientControl::Join { instance: to.instance };
        match ask(&mut send, &mut control, &join, "join").await? {
            ServerControl::Joined { you, .. } => {
                let _ = events.send(Event::Joined { you }).await;
            }
            other => return Err(format!("node answered the join with {other:?}")),
        }
        Ok::<_, String>((conn, send, control))
    };
    let (conn, mut send, mut control) = (tokio::time::timeout(CONNECT, joining).await)
        .map_err(|_| format!("no join within {} s", CONNECT.as_secs()))??;

    let mut sender = pose::Sender::default();
    let mut receivers: HashMap<PlayerId, pose::Receiver> = HashMap::new();
    // What was said before the join was for nobody, and its times are from before the clock was synced.
    while spoken.try_recv().is_ok() {}
    // An avatar named before the join is sent now.
    avatar.mark_changed();
    let mut acks = BTreeMap::new();
    let mut ack = tokio::time::interval(ACKS);
    ack.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first ping goes out at once: the node queued the join snapshot before it reads the ping, so the pong is the
    // snapshot's end.
    let mut pings = tokio::time::interval(PING);
    let mut present = false;
    loop {
        tokio::select! {
            pose = poses.recv() => {
                let Some((time, pose)) = pose else {
                    // The simulation dropped the link: leave and close.
                    let _ = send.write_all(&frame::encode(&ClientControl::Leave)).await;
                    let _ = send.finish();
                    conn.close(0u32.into(), b"left");
                    endpoint.wait_idle().await;
                    return Ok(());
                };
                let update = sender.update(&pose);
                let datagram = ClientDatagram::Pose {
                    time: time as u32,
                    update: update.into(),
                }
                .encode();
                conn.send_datagram(datagram.into()).map_err(|e| e.to_string())?;
            }
            Some((seq, time, frame)) = spoken.recv() => {
                let datagram = ClientDatagram::Voice {
                    seq,
                    time: time as u32,
                    frame,
                }
                .encode();
                conn.send_datagram(datagram.into()).map_err(|e| e.to_string())?;
            }
            _ = ack.tick(), if !acks.is_empty() => {
                let mut newest: Vec<_> = std::mem::take(&mut acks).into_iter().collect();
                while !newest.is_empty() {
                    let rest = newest.split_off(newest.len().min(MAX_ACKS));
                    let datagram = ClientDatagram::Ack { acks: newest }.encode();
                    conn.send_datagram(datagram.into()).map_err(|e| e.to_string())?;
                    newest = rest;
                }
            }
            _ = pings.tick() => {
                let m = frame::encode(&ClientControl::Ping { time: clock.local() as u64 });
                send.write_all(&m).await.map_err(|e| e.to_string())?;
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
                    receivers.entry(player).or_default();
                    if receivers.len() > PLAYERS {
                        return Err("the node announced too many players".into());
                    }
                    let _ = events.send(Event::PlayerJoined { player, avatar }).await;
                    // The join snapshot's pose is the first update of the node's relay: applied and acknowledged
                    // like a relayed one (ADR 0141).
                    if let Some((time, update)) = pose {
                        receive(&mut receivers, &mut acks, events, player, (time, clock), &update);
                    }
                }
                ServerControl::Avatar { player, avatar } => {
                    let _ = events.send(Event::Avatar { player, avatar }).await;
                }
                ServerControl::PlayerLeft { player } => {
                    receivers.remove(&player);
                    acks.remove(&player);
                    let _ = events.send(Event::PlayerLeft(player)).await;
                }
                ServerControl::Pong { time, server } => {
                    clock.set(estimator.pong(time, server, clock.local()).ok_or(CLOCK)?);
                    if !std::mem::replace(&mut present, true) {
                        let _ = events.send(Event::Present).await;
                    }
                }
                ServerControl::Refused { reason } => return Err(format!("refused: {reason:?}")),
                other => return Err(format!("node sent {other:?} after the join")),
            },
            d = conn.read_datagram() => {
                let d = d.map_err(|e| e.to_string())?;
                match ServerDatagram::decode(&d) {
                    Ok(ServerDatagram::Ack { seq }) => sender.ack(seq),
                    Ok(ServerDatagram::Pose { player, time, update }) => {
                        receive(&mut receivers, &mut acks, events, player, (time, clock), &update);
                    }
                    Ok(ServerDatagram::Voice { player, seq, time, frame }) => {
                        let arrival = clock.now();
                        // A full queue drops the frame: the voice thread conceals it.
                        let _ = heard.try_send(Heard {
                            player,
                            seq,
                            time: clock::expand(time, arrival),
                            arrival,
                            frame,
                        });
                    }
                    // An undecodable datagram is dropped, as datagrams may be.
                    Err(_) => {}
                }
            }
        }
    }
}

/// Applies a relayed pose update sampled at server time `time` (low 32 bits), notes it in `acks` and reports the pose
/// with its time and arrival on `clock`; a stale one, one without its base or one of a player not announced is dropped
/// unacknowledged.
fn receive(
    receivers: &mut HashMap<PlayerId, pose::Receiver>,
    acks: &mut BTreeMap<PlayerId, u16>,
    events: &mpsc::Sender<Event>,
    player: PlayerId,
    (time, clock): (u32, &Clock),
    update: &pose::Update,
) {
    let arrival = clock.now();
    let Some(pose) = receivers.get_mut(&player).and_then(|r| r.receive(update)) else {
        return;
    };
    let pose = Box::new(pose.clone());
    acks.insert(player, update.seq);
    // A full queue drops the pose: the next one supersedes it.
    let time = clock::expand(time, arrival);
    let _ = events.try_send(Event::Pose {
        player,
        time,
        arrival,
        pose,
    });
}
