//! The network thread (design doc §5 Threads, §12 Transport; ADR 0140): QUIC I/O on its own Tokio runtime, joined to
//! the simulation by bounded queues that the simulation only ever tries, so a frame never waits on the network.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{BuildHasher, RandomState};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use civbb_protocol::grab::{self, Hold};
use civbb_protocol::message::MAX_ACKS;
use civbb_protocol::pose::{self, Pose};
use civbb_protocol::thing::{Hand, Item, MAX_THINGS, Request, Thing, ThingId};
use civbb_protocol::{
    ALPN, AvatarId, ClientControl, ClientDatagram, Identity, InstanceId, Message, PlayerId, Refusal, SeatKey,
    ServerControl, ServerDatagram, Token, VERSION, frame,
};
use quinn::congestion::{Controller, ControllerFactory};
use quinn::crypto::rustls::QuicClientConfig;
use quinn::rustls::pki_types::CertificateDer;
use quinn::rustls::{self, RootCertStore};
use quinn::{ConnectionError, ReadError, SendDatagramError, TransportErrorCode, WriteError};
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
/// The things a client believes in: a full instance, and as many again, as a node may name new ones before it says that old ones are
/// gone. The node is not trusted, and each costs an island.
const THINGS: usize = 2 * MAX_THINGS;
/// Requests about things queued for the network thread; one that finds it full is lost, as one past the node's rate is.
const REQUESTS: usize = 16;
/// New tokens fetched in a row that a node refuses before the link gives up.
const RENEWALS: u32 = 3;
/// The error of a node whose pong cannot be.
const CLOCK: &str = "the node sent an impossible time";
/// How long connecting, the hello and the join may take together.
const CONNECT: Duration = Duration::from_secs(10);
/// The waits before connecting again after a connection was lost ([`pause`]): the first, and the longest they grow to.
const PAUSES: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(15)];
/// After a connection that lasted this long the waits begin at the first again.
const STEADY: Duration = Duration::from_secs(30);
/// Microseconds the node's clock may be behind what this client expects of it after a time without it. Clocks drift apart by
/// less in hours; the clock of a node that started anew is behind by as long as the old one ran.
const DRIFT: i64 = 1_000_000;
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
    /// The node's certificate (DER), the only one trusted.
    pub certificate: Vec<u8>,
    /// What to join.
    pub place: Place,
}

/// What to join on a node.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    /// This instance, on a node without a hub.
    Instance(InstanceId),
    /// The instance that a hub's token is for (ADR 0204). It counts once: after a lost connection the link gets its player back
    /// without it. When the node has given that up, the link ends, unless it can get a new one ([`Link::renewing`]).
    Token(Token),
}

/// Why there is no new token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Denied {
    /// For the player.
    pub why: String,
    /// Asking again in a while may help.
    pub passes: bool,
}

/// Gets what it takes to join the same instance once more. Called on a thread of its own, so it may block.
pub type Renew = Arc<dyn Fn() -> Result<Connect, Denied> + Send + Sync>;

impl From<InstanceId> for Place {
    fn from(instance: InstanceId) -> Place {
        Place::Instance(instance)
    }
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
        /// Who it is, whatever its number.
        who: Identity,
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
    /// What the node offers to make things of, and whether this player is the host (ADR 0217).
    Items {
        /// It may remove all things.
        host: bool,
        /// The items.
        items: Vec<Item>,
    },
    /// How it is with these things now.
    Things(Vec<Thing>),
    /// These things are gone.
    ThingsGone(Vec<ThingId>),
    /// Whether nobody hears this player any more, or everybody again: the instance's owner or a moderator says so (ADR 0233). After
    /// [`Event::Joined`] everybody does until told otherwise.
    Muted(bool),
    /// All there is about dressing between this player and `who` (ADR 0244), from this player's side.
    Dressing {
        /// The other player.
        who: PlayerId,
        /// It asks to dress this one, which has not answered.
        asks: bool,
        /// It lets this one dress it.
        lets: bool,
        /// This one lets it.
        may: bool,
    },
    /// A hand holds a bone, and nothing it held before (ADR 0266): anybody's, this player's too.
    Grabbed {
        /// Whose hand.
        by: PlayerId,
        /// Which.
        hand: Hand,
        /// What it holds.
        hold: Hold,
    },
    /// A hand holds no bone any more, or this player's was refused one.
    LetGo {
        /// Whose hand.
        by: PlayerId,
        /// Which.
        hand: Hand,
        /// The chain stays in the shape it has.
        pose: bool,
    },
    /// The connection was lost, and why, or could not be made. It is tried again until [`Event::Joined`] or
    /// [`Event::Ended`] follows.
    Lost(String),
    /// The connection is over for good: refused or left, or the node broke the protocol. Nothing follows.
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

    /// [`Link::numbering`].
    pub fn numbering(&self) -> u32 {
        self.clock.numbering()
    }

    /// A line without a network thread, where what others say is put in and the clock is the test's.
    #[cfg(test)]
    pub(crate) fn loose() -> (Line, mpsc::Sender<Heard>, Arc<Clock>) {
        let ((spoken, _), (put, heard)) = (mpsc::channel(SPOKEN), mpsc::channel(HEARD));
        let clock = Arc::new(Clock::default());
        let line = Line {
            spoken,
            heard,
            clock: clock.clone(),
        };
        (line, put, clock)
    }
}

/// The simulation's end of the network thread. Dropping it leaves the instance and ends the thread.
pub struct Link {
    poses: mpsc::Sender<(i64, Pose)>,
    requests: mpsc::Sender<ClientControl>,
    avatar: watch::Sender<Option<AvatarId>>,
    events: mpsc::Receiver<Event>,
    clock: Arc<Clock>,
    line: Option<Line>,
}

impl Link {
    /// Starts the network thread, which connects to `to.addr` and joins `to.place`.
    pub fn connect(to: Connect) -> std::io::Result<Link> {
        Link::start(to, None)
    }

    /// [`Link::connect`] with a token, and `renew` for a new one whenever the node wants one (ADR 0229).
    pub fn renewing(to: Connect, renew: Renew) -> std::io::Result<Link> {
        Link::start(to, Some(renew))
    }

    fn start(to: Connect, renew: Option<Renew>) -> std::io::Result<Link> {
        let (poses, poses_rx) = mpsc::channel(POSES);
        let (requests, requests_rx) = mpsc::channel(REQUESTS);
        let (events_tx, events) = mpsc::channel(EVENTS);
        let (avatar, avatar_rx) = watch::channel(None);
        let (spoken, spoken_rx) = mpsc::channel(SPOKEN);
        let (heard_tx, heard) = mpsc::channel(HEARD);
        let clock = Arc::new(Clock::default());
        let mut key = [0; 16];
        let random = rustls::crypto::ring::default_provider().secure_random;
        (random.fill(&mut key)).map_err(|_| std::io::Error::other("no random numbers"))?;
        let far = Far {
            to,
            key: SeatKey(key),
            poses: poses_rx,
            requests: requests_rx,
            avatar: avatar_rx,
            events: events_tx,
            spoken: spoken_rx,
            heard: heard_tx,
            clock: clock.clone(),
            was: None,
            restarted: false,
            spent: false,
            renew,
            renewed: 0,
        };
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        std::thread::Builder::new().name("civbb-net".into()).spawn(move || {
            prioritise();
            runtime.block_on(run(far));
        })?;
        Ok(Link {
            poses,
            requests,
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

    /// Asks the node to do something with things; `false` when the queue is full or the connection is over. Before the next
    /// [`Event::Joined`] it is for nobody.
    pub fn ask(&self, request: Request) -> bool {
        self.requests.try_send(ClientControl::Thing { request }).is_ok()
    }

    /// As [`Link::ask`], for what a hand does with bones (ADR 0266).
    pub fn grab(&self, request: grab::Request) -> bool {
        self.requests.try_send(ClientControl::Grab { request }).is_ok()
    }

    /// The server clock now, in microseconds: synced before [`Event::Joined`], refined by a ping a second.
    pub fn server_time(&self) -> i64 {
        self.clock.now()
    }

    /// Counts up when the node numbers its players anew, before the [`Event::Joined`] with the first new number: whoever had a
    /// number before may not be who has it now.
    pub fn numbering(&self) -> u32 {
        self.clock.numbering()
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

/// Why a session ended, if the player did not leave.
#[derive(Debug)]
enum End {
    /// The connection was lost or could not be made; the next one may hold.
    Lost(String),
    /// The next one would end the same way: the node refused, broke the protocol or is not the one expected.
    Over(String),
    /// So would the next one with the same token.
    Token(String),
}

impl End {
    /// The node refused `step`.
    fn refused(step: &str, reason: Refusal) -> End {
        let why = format!("{step}refused: {reason}");
        match reason {
            Refusal::Token => End::Token(why),
            _ => End::Over(why),
        }
    }
}

impl From<ConnectionError> for End {
    fn from(e: ConnectionError) -> Self {
        // TLS found, on either side, that the certificate is another or that the protocol is not spoken here.
        let tls = |code: TransportErrorCode| (0x100..0x200).contains(&u64::from(code));
        match &e {
            ConnectionError::VersionMismatch => End::Over(e.to_string()),
            ConnectionError::TransportError(t) if tls(t.code) => End::Over(e.to_string()),
            ConnectionError::ConnectionClosed(c) if tls(c.error_code) => End::Over(e.to_string()),
            _ => End::Lost(e.to_string()),
        }
    }
}

impl From<ReadError> for End {
    fn from(e: ReadError) -> Self {
        match e {
            ReadError::ConnectionLost(e) => e.into(),
            e => End::Lost(e.to_string()),
        }
    }
}

impl From<WriteError> for End {
    fn from(e: WriteError) -> Self {
        match e {
            WriteError::ConnectionLost(e) => e.into(),
            e => End::Lost(e.to_string()),
        }
    }
}

impl From<SendDatagramError> for End {
    fn from(e: SendDatagramError) -> Self {
        match e {
            SendDatagramError::ConnectionLost(e) => e.into(),
            e => End::Lost(e.to_string()),
        }
    }
}

/// The control stream's receiving half and the bytes read past the last whole frame.
struct Control {
    recv: quinn::RecvStream,
    buf: Vec<u8>,
}

impl Control {
    /// The next message. Cancel-safe: a partial frame stays in `buf` and quinn's `read` loses nothing.
    async fn next(&mut self) -> Result<ServerControl, End> {
        loop {
            if let Some((m, used)) = frame::decode(&self.buf).map_err(|e| End::Over(format!("node sent {e}")))? {
                self.buf.drain(..used);
                return Ok(m);
            }
            let mut chunk = [0u8; 1024];
            match self.recv.read(&mut chunk).await? {
                Some(n) => self.buf.extend_from_slice(&chunk[..n]),
                None => return Err(End::Lost("the node ended the control stream".into())),
            }
        }
    }
}

/// Sends `m` on the control stream and returns the answer; a refusal is the error. One who is `returning` tries again where
/// the node has no room, or gave up on a client that took too long.
async fn ask(
    send: &mut quinn::SendStream,
    control: &mut Control,
    m: &ClientControl,
    (step, returning): (&str, bool),
) -> Result<ServerControl, End> {
    send.write_all(&frame::encode(m)).await?;
    match control.next().await? {
        ServerControl::Refused { reason } => {
            let passes = matches!(reason, Refusal::Full | Refusal::Protocol);
            Err(match End::refused(&format!("{step} "), reason) {
                End::Over(why) if returning && passes => End::Lost(why),
                end => end,
            })
        }
        answer => Ok(answer),
    }
}

/// The network thread's side of the [`Link`], and what it keeps from one connection to the next.
struct Far {
    to: Connect,
    /// By which the node knows the player again.
    key: SeatKey,
    poses: mpsc::Receiver<(i64, Pose)>,
    requests: mpsc::Receiver<ClientControl>,
    avatar: watch::Receiver<Option<AvatarId>>,
    events: mpsc::Sender<Event>,
    spoken: mpsc::Receiver<Spoken>,
    heard: mpsc::Sender<Heard>,
    clock: Arc<Clock>,
    /// Who the player was last.
    was: Option<PlayerId>,
    /// The node's clock started anew since then.
    restarted: bool,
    /// The token has been sent, so it counts no more.
    spent: bool,
    renew: Option<Renew>,
    /// How often it was asked since the last join.
    renewed: u32,
}

impl Far {
    /// Gets a new token, as the node refused the last one with `refused`; the reason it is over for good if there is none. Left
    /// alone if the hub may give one later: the next session asks the node again, and then the hub.
    async fn renew(&mut self, refused: String) -> Result<(), String> {
        let Some(renew) = self.renew.clone().filter(|_| self.renewed < RENEWALS) else {
            return Err(refused);
        };
        let answer = tokio::select! {
            answer = tokio::task::spawn_blocking(move || renew()) => answer,
            () = dropped(&mut self.poses) => return Err("left".into()),
        };
        match answer {
            Ok(Ok(to)) => {
                // Another node counts players and time in its own way.
                self.restarted |= to.addr != self.to.addr;
                (self.to, self.spent) = (to, false);
                self.renewed += 1;
                Ok(())
            }
            Ok(Err(denied)) if denied.passes => Ok(()),
            Ok(Err(denied)) => Err(denied.why),
            Err(_) => Err(refused),
        }
    }
}

/// Returns once the simulation dropped the link. The poses it sent before are for nobody.
async fn dropped(poses: &mut mpsc::Receiver<(i64, Pose)>) {
    while poses.recv().await.is_some() {}
}

/// The wait after `failed` waits in a row that led to no lasting connection: twice as long each time, within [`PAUSES`], less up
/// to half of it as `random` says, so that not everybody comes back to a node in the same moment.
fn pause(failed: u32, random: u64) -> Duration {
    let [first, longest] = PAUSES;
    let whole = first.saturating_mul(1 << failed.min(16)).min(longest);
    whole.mul_f64(1.0 - (random % 1024) as f64 / 2048.0)
}

/// Connects again and again until the player leaves or a session ends for good.
async fn run(mut far: Far) {
    let mut failed = 0;
    let why = loop {
        let began = Instant::now();
        let (why, token) = match session(&mut far).await {
            Ok(()) => break "left".to_owned(),
            Err(End::Over(why)) => break why,
            Err(End::Token(why)) if far.renew.is_none() => break why,
            Err(End::Token(why)) => (why, true),
            Err(End::Lost(why)) => (why, false),
        };
        if began.elapsed() > STEADY {
            failed = 0;
        }
        let _ = far.events.send(Event::Lost(why.clone())).await;
        if token && let Err(why) = far.renew(why).await {
            break why;
        }
        // The standard library seeds each hasher differently.
        let random = RandomState::new().hash_one(failed);
        tokio::select! {
            () = tokio::time::sleep(pause(failed, random)) => failed += 1,
            () = dropped(&mut far.poses) => break "left".to_owned(),
        }
    };
    let _ = far.events.send(Event::Ended(why)).await;
}

/// Connects, says hello, syncs the clock, joins, then relays poses both ways until the [`Link`] is dropped or the
/// connection ends.
async fn session(far: &mut Far) -> Result<(), End> {
    let (to, clock, returning) = (&far.to, &far.clock, far.was.is_some());
    let mut estimator = Estimator::default();
    let local: SocketAddr = match to.addr {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let mut endpoint = quinn::Endpoint::client(local).map_err(|e| End::Lost(e.to_string()))?;
    endpoint.set_default_client_config(client_config(&to.certificate).map_err(End::Over)?);
    let joining = async {
        let connecting = (endpoint.connect(to.addr, SERVER_NAME)).map_err(|e| End::Over(e.to_string()))?;
        let conn = connecting.await?;
        let (mut send, recv) = conn.open_bi().await?;
        let mut control = Control { recv, buf: Vec::new() };
        let hello = ClientControl::Hello {
            version: VERSION,
            build: env!("CARGO_PKG_VERSION").into(),
        };
        match ask(&mut send, &mut control, &hello, ("hello", returning)).await? {
            ServerControl::Welcome { .. } => {}
            other => return Err(End::Over(format!("node answered the hello with {other:?}"))),
        }
        // The clock is synced before the join, so every pose this client sends or receives has a server time.
        let sent = clock.local() as u64;
        let ping = ClientControl::Ping { time: sent };
        match ask(&mut send, &mut control, &ping, ("ping", returning)).await? {
            ServerControl::Pong { server, .. } => {
                let offset = estimator.pong(sent, server, clock.local());
                let expected = clock.now();
                clock.set(offset.ok_or_else(|| End::Over(CLOCK.into()))?);
                far.restarted |= expected - clock.now() > DRIFT;
            }
            other => return Err(End::Over(format!("node answered the ping with {other:?}"))),
        }
        let key = far.key;
        let join = match to.place {
            Place::Instance(instance) => ClientControl::Join { instance, key },
            Place::Token(token) if std::mem::replace(&mut far.spent, true) => ClientControl::Join {
                instance: token.instance(),
                key,
            },
            Place::Token(token) => ClientControl::Enter { token, key },
        };
        match ask(&mut send, &mut control, &join, ("join", returning)).await? {
            ServerControl::Joined { you, .. } => {
                // The same number is the same player, which the node kept (ADR 0213). Else numbers count up, so a lower one is
                // another count: the instance was opened anew.
                if far.was.is_some_and(|was| far.restarted || you < was) {
                    clock.renumber();
                }
                (far.was, far.restarted, far.renewed) = (Some(you), false, 0);
                let _ = far.events.send(Event::Joined { you }).await;
            }
            other => return Err(End::Over(format!("node answered the join with {other:?}"))),
        }
        Ok((conn, send, control))
    };
    let (conn, mut send, mut control) = tokio::select! {
        joined = tokio::time::timeout(CONNECT, joining) => {
            joined.map_err(|_| End::Lost(format!("no join within {} s", CONNECT.as_secs())))??
        }
        () = dropped(&mut far.poses) => return Ok(()),
    };
    match relay(far, &conn, &mut send, &mut control, estimator).await {
        Ok(()) => {
            let _ = send.write_all(&frame::encode(&ClientControl::Leave)).await;
            let _ = send.finish();
            conn.close(0u32.into(), b"left");
            endpoint.wait_idle().await;
            Ok(())
        }
        Err(End::Lost(why)) => {
            conn.close(0u32.into(), b"lost");
            // The node says why it closes the connection first, which may be here and not read yet.
            loop {
                match control.next().await {
                    Ok(ServerControl::Refused { reason }) => return Err(End::refused("", reason)),
                    Ok(_) => {}
                    Err(_) => return Err(End::Lost(why)),
                }
            }
        }
        over => over,
    }
}

/// Relays poses, voices and what the node announces both ways, from the join until the connection ends or, `Ok`, the [`Link`]
/// is dropped.
async fn relay(
    far: &mut Far,
    conn: &quinn::Connection,
    send: &mut quinn::SendStream,
    control: &mut Control,
    mut estimator: Estimator,
) -> Result<(), End> {
    let Far {
        poses,
        requests,
        avatar,
        events,
        spoken,
        heard,
        clock,
        ..
    } = far;
    let (events, clock) = (&*events, &**clock);
    let mut sender = pose::Sender::default();
    let mut receivers: HashMap<PlayerId, pose::Receiver> = HashMap::new();
    let mut things = BTreeSet::new();
    // What was said before the join was for nobody, and its times are from before the clock was synced. What was asked for was
    // about things that may be others now.
    while spoken.try_recv().is_ok() {}
    while requests.try_recv().is_ok() {}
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
                    return Ok(());
                };
                let update = sender.update(&pose);
                let datagram = ClientDatagram::Pose {
                    time: time as u32,
                    update: update.into(),
                }
                .encode();
                conn.send_datagram(datagram.into())?;
            }
            Some((seq, time, frame)) = spoken.recv() => {
                let datagram = ClientDatagram::Voice {
                    seq,
                    time: time as u32,
                    frame,
                }
                .encode();
                conn.send_datagram(datagram.into())?;
            }
            Some(request) = requests.recv() => {
                send.write_all(&frame::encode(&request)).await?;
            }
            _ = ack.tick(), if !acks.is_empty() => {
                let mut newest: Vec<_> = std::mem::take(&mut acks).into_iter().collect();
                while !newest.is_empty() {
                    let rest = newest.split_off(newest.len().min(MAX_ACKS));
                    let datagram = ClientDatagram::Ack { acks: newest }.encode();
                    conn.send_datagram(datagram.into())?;
                    newest = rest;
                }
            }
            _ = pings.tick() => {
                let m = frame::encode(&ClientControl::Ping { time: clock.local() as u64 });
                send.write_all(&m).await?;
            }
            Ok(()) = avatar.changed() => {
                let named = *avatar.borrow_and_update();
                if let Some(avatar) = named {
                    let m = frame::encode(&ClientControl::Avatar { avatar });
                    send.write_all(&m).await?;
                }
            }
            m = control.next() => match m? {
                ServerControl::PlayerJoined {
                    player,
                    who,
                    avatar,
                    pose,
                } => {
                    receivers.entry(player).or_default();
                    if receivers.len() > PLAYERS {
                        return Err(End::Over("the node announced too many players".into()));
                    }
                    let _ = events.send(Event::PlayerJoined { player, who, avatar }).await;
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
                    let offset = estimator.pong(time, server, clock.local());
                    clock.set(offset.ok_or_else(|| End::Over(CLOCK.into()))?);
                    if !std::mem::replace(&mut present, true) {
                        let _ = events.send(Event::Present).await;
                    }
                }
                ServerControl::Refused { reason } => return Err(End::refused("", reason)),
                ServerControl::Items { host, items } => {
                    let _ = events.send(Event::Items { host, items }).await;
                }
                ServerControl::Things { things: now } => {
                    things.extend(now.iter().map(|t| t.id));
                    if things.len() > THINGS {
                        return Err(End::Over("the node announced too many things".into()));
                    }
                    let _ = events.send(Event::Things(now)).await;
                }
                ServerControl::ThingsGone { things: gone } => {
                    gone.iter().for_each(|id| _ = things.remove(id));
                    let _ = events.send(Event::ThingsGone(gone)).await;
                }
                ServerControl::Muted { muted } => {
                    let _ = events.send(Event::Muted(muted)).await;
                }
                ServerControl::Dressing { who, asks, lets, may } => {
                    let _ = events.send(Event::Dressing { who, asks, lets, may }).await;
                }
                ServerControl::Grabbed { by, hand, hold } => {
                    let _ = events.send(Event::Grabbed { by, hand, hold }).await;
                }
                ServerControl::LetGo { by, hand, pose } => {
                    let _ = events.send(Event::LetGo { by, hand, pose }).await;
                }
                other => return Err(End::Over(format!("node sent {other:?} after the join"))),
            },
            d = conn.read_datagram() => {
                match ServerDatagram::decode(&d?) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_grow_to_a_limit_and_differ() {
        let ms = |failed, random| pause(failed, random).as_millis();
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 99].map(|failed| ms(failed, 0)),
            [1000, 2000, 4000, 8000, 15000, 15000, 15000]
        );
        assert_eq!((ms(0, 512), ms(0, 1023)), (750, 500));
    }
}
