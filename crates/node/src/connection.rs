//! One client connection: the control stream's hello, join and leave in order, its datagrams to its instance.

use std::sync::Arc;
use std::time::{Duration, Instant};

use civbb_protocol::script;
use civbb_protocol::{
    AvatarId, ClientControl, ClientDatagram, Message, Refusal, ServerControl, frame, grab, negotiate,
};
use quinn::ConnectionError;
use tokio::sync::{mpsc, oneshot};

use crate::Clock;
use crate::congestion::Trickling;
use crate::instance::{CLOSE_SLOW, Event, Seat};
use crate::manager::Manager;
use crate::metrics::Meter;
use crate::validate::{self, Bucket, Reason};

/// Control messages queued for one client before it counts as too slow ([`CLOSE_SLOW`]).
const CONTROL_QUEUE: usize = 512;
/// How long a client gets to receive what is still queued for it, a refusal last, before the connection closes.
const LINGER: Duration = Duration::from_secs(2);
/// How long a connection may exist without being in an instance: before its join and after leaving.
pub const JOIN: Duration = Duration::from_secs(5);
/// How long a player whose connection was lost keeps its seat, standing still for the others (ADR 0213). The client notices
/// up to 10 s after the node, waits a second or two and tries for 10 s at a time.
pub const GRACE: Duration = Duration::from_secs(20);
/// Unread control bytes a client may have in flight: a few of the largest frames.
const STREAM_WINDOW: u32 = 64 * 1024;
/// Datagrams queued for one client before older ones are dropped: about half a second of a full instance's poses.
/// Quinn's default of 1 MiB would play a slow receiver poses from many seconds ago.
const SEND_BUFFER: usize = 64 * 1024;
/// Datagrams received from one client and not read yet.
const RECEIVE_BUFFER: usize = 64 * 1024;
/// QUIC application close code after a refusal that ends the connection.
const CLOSE_REFUSED: u32 = 1;

/// Milliseconds without a packet after which a connection is dropped and its player leaves. Clients ping every second
/// (ADR 0148); with Quinn's default of 30 s a crashed player stood around that long.
const SILENT_MS: u32 = 10_000;
/// How long one control message may wait for the client to make room on its stream (ADR 0178): as long as for a packet. A
/// line that stalls doesn't come near it, as the room lasts for hundreds of messages; who doesn't read does.
const UNREAD: Duration = Duration::from_millis(SILENT_MS as u64);

/// What a client may make the node hold (ADR 0149): one control stream, and small windows. Quinn's defaults allow 200
/// streams of 1.25 MB each before the client has even joined. A client silent for [`SILENT_MS`] is gone.
pub fn transport() -> quinn::TransportConfig {
    let mut t = quinn::TransportConfig::default();
    t.max_concurrent_bidi_streams(1u32.into())
        .max_concurrent_uni_streams(0u32.into())
        .stream_receive_window(STREAM_WINDOW.into())
        .receive_window(STREAM_WINDOW.into())
        .datagram_receive_buffer_size(Some(RECEIVE_BUFFER))
        .datagram_send_buffer_size(SEND_BUFFER)
        .congestion_controller_factory(Arc::new(Trickling))
        .max_idle_timeout(Some(quinn::IdleTimeout::from(quinn::VarInt::from_u32(SILENT_MS))));
    t
}

/// Reads frames from the control stream; the buffer never holds more than one frame and one read.
struct Control {
    recv: quinn::RecvStream,
    buf: Vec<u8>,
}

impl Control {
    /// The next message, `Err` for bytes that are not one, `Ok(None)` when the stream ends.
    async fn next(&mut self) -> Result<Option<ClientControl>, civbb_protocol::Error> {
        loop {
            if let Some((m, used)) = frame::decode(&self.buf)? {
                self.buf.drain(..used);
                return Ok(Some(m));
            }
            let mut chunk = [0u8; 4096];
            match self.recv.read(&mut chunk).await {
                Ok(Some(n)) => self.buf.extend_from_slice(&chunk[..n]),
                Ok(None) | Err(_) => return Ok(None),
            }
        }
    }
}

/// Writes queued control messages until the queue closes, then finishes the stream and waits for the client to
/// receive it. A client that doesn't read for [`UNREAD`] is disconnected.
async fn write(conn: quinn::Connection, mut send: quinn::SendStream, mut out: mpsc::Receiver<ServerControl>) {
    while let Some(m) = out.recv().await {
        match tokio::time::timeout(UNREAD, send.write_all(&frame::encode(&m))).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => return,
            Err(_) => return conn.close(CLOSE_SLOW.into(), b"control stream not read"),
        }
    }
    let _ = send.finish();
    let _ = send.stopped().await;
}

/// Being in an instance: in which seat, its queue, and what the instance says when that is over.
struct Joined {
    seat: Seat,
    events: mpsc::Sender<Event>,
    over: oneshot::Receiver<Refusal>,
}

/// Serves `conn` until it ends and counts its traffic.
pub async fn serve(conn: quinn::Connection, manager: Arc<Manager>, clock: Clock) {
    let mut meter = Meter::new(conn.clone());
    let session = session(conn, &manager, clock);
    tokio::pin!(session);
    let mut second = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            () = &mut session => break,
            _ = second.tick() => meter.sample(&manager.metrics),
        }
    }
    meter.sample(&manager.metrics);
}

/// Speaks with a client until it closes or breaks the protocol, dropping what ADR 0146 doesn't accept.
async fn session(conn: quinn::Connection, manager: &Manager, clock: Clock) {
    let counters = &manager.metrics.dropped;
    let mut deadline = tokio::time::Instant::now() + JOIN;
    let Ok(Ok((send, recv))) = tokio::time::timeout_at(deadline, conn.accept_bi()).await else {
        conn.close(CLOSE_REFUSED.into(), b"no control stream");
        return;
    };
    let (out, queue) = mpsc::channel(CONTROL_QUEUE);
    let writer = tokio::spawn(write(conn.clone(), send, queue));
    let mut control = Control { recv, buf: Vec::new() };
    let mut greeted = false;
    let mut joined: Option<Joined> = None;
    let acks_per_second = validate::ACKS_PER_PLAYER * manager.rules.max_players.max(1) as f64;
    let mut poses = Bucket::new(validate::POSE_BURST, validate::POSES_PER_SECOND);
    let mut voices = Bucket::new(validate::VOICE_BURST, validate::VOICES_PER_SECOND);
    let mut acks = Bucket::new(acks_per_second, acks_per_second);
    let mut avatars = Bucket::new(validate::AVATAR_BURST, validate::AVATARS_PER_SECOND);
    let mut things = Bucket::new(validate::THING_BURST, validate::THINGS_PER_SECOND);
    let mut grabs = Bucket::new(validate::THING_BURST, validate::THINGS_PER_SECOND);
    // Of their own, so that a hand can always open.
    let mut releases = Bucket::new(validate::THING_BURST, validate::THINGS_PER_SECOND);
    let mut worlds = Bucket::new(validate::WORLD_BURST, validate::WORLDS_PER_SECOND);
    let mut state_bytes = Bucket::new(validate::STATE_BYTES_BURST, validate::STATE_BYTES_PER_SECOND);
    let mut scripts = Bucket::new(validate::SCRIPT_BURST, validate::SCRIPTS_PER_SECOND);
    let mut pings = Bucket::new(validate::PING_BURST, validate::PINGS_PER_SECOND);
    let mut joins = Bucket::new(validate::JOIN_BURST, validate::JOINS_PER_SECOND);
    let mut strikes = Bucket::new(validate::STRIKES, validate::STRIKES_PER_SECOND);
    // An avatar change over the rate waits here; a newer one replaces it.
    let mut avatar: Option<AvatarId> = None;
    let refusal = loop {
        tokio::select! {
            m = control.next() => match m {
                Ok(None) => break None,
                Ok(Some(ClientControl::Hello { version, .. })) if !greeted => match negotiate(version) {
                    Ok(version) => {
                        greeted = true;
                        let _ = out.send(ServerControl::Welcome { version }).await;
                    }
                    Err(reason) => break Some(reason),
                },
                Ok(Some(asked @ (ClientControl::Join { .. } | ClientControl::Enter { .. })))
                    if greeted && joined.is_none() =>
                {
                    // The end of the connection, so that a bad token costs its sender a handshake for each check here.
                    let (instance, guest) = match manager.admit(&asked) {
                        Ok(admitted) => admitted,
                        Err(reason) => break Some(reason),
                    };
                    let Some(events) = manager.events(instance) else {
                        // Without a token nobody learns which instances there are.
                        if !guest.new {
                            break Some(Refusal::Token);
                        }
                        let _ = out.send(ServerControl::Refused { reason: Refusal::NoInstance }).await;
                        continue;
                    };
                    // Only joins that succeeded count, so who waits for a free place may keep asking.
                    if joins.ready() > Instant::now() {
                        counters.count(Reason::Rate);
                        let _ = out.send(ServerControl::Refused { reason: Refusal::Denied }).await;
                        continue;
                    }
                    let ((reply, answer), (ended, over)) = (oneshot::channel(), oneshot::channel());
                    let join = Event::Join { conn: conn.clone(), guest, out: out.clone(), over: ended, reply };
                    if events.send(join).await.is_err() {
                        break Some(Refusal::Closed);
                    }
                    match answer.await {
                        Ok(Ok(seat)) => {
                            joins.take(1.0);
                            joined = Some(Joined { seat, events, over });
                        }
                        Ok(Err(Refusal::Token)) => break Some(Refusal::Token),
                        Ok(Err(reason)) => {
                            let _ = out.send(ServerControl::Refused { reason }).await;
                        }
                        Err(_) => break Some(Refusal::Closed),
                    }
                }
                Ok(Some(ClientControl::Avatar { avatar: named })) if joined.is_some() => {
                    match &joined {
                        Some(Joined { seat, events, .. }) if avatar.is_none() && avatars.take(1.0) => {
                            let _ = events.send(Event::Avatar { seat: *seat, avatar: named }).await;
                        }
                        _ => avatar = Some(named),
                    }
                }
                Ok(Some(ClientControl::Thing { request })) if let Some(Joined { seat, events, .. }) = &joined => {
                    if things.take(1.0) {
                        let _ = events.send(Event::Thing { seat: *seat, request }).await;
                    } else {
                        counters.count(Reason::Rate);
                    }
                }
                Ok(Some(ClientControl::Grab { request })) if let Some(Joined { seat, events, .. }) = &joined => {
                    let bucket = match request {
                        grab::Request::Grab { .. } => &mut grabs,
                        grab::Request::LetGo { .. } | grab::Request::ShakeOff { .. } => &mut releases,
                    };
                    if bucket.take(1.0) {
                        let _ = events.send(Event::Grab { seat: *seat, request }).await;
                    } else {
                        counters.count(Reason::Rate);
                    }
                }
                Ok(Some(ClientControl::World { module })) if let Some(Joined { seat, events, .. }) = &joined => {
                    if worlds.take(1.0) {
                        let _ = events.send(Event::World { seat: *seat, module }).await;
                    } else {
                        counters.count(Reason::Rate);
                    }
                }
                Ok(Some(ClientControl::Script { request })) if let Some(Joined { seat, events, .. }) = &joined => {
                    let paid = match &request {
                        script::Request::State(state) => state_bytes.take(state.cost() as f64),
                        script::Request::Own(_) | script::Request::Call { .. } => scripts.take(1.0),
                    };
                    if paid {
                        let _ = events.send(Event::Script { seat: *seat, request }).await;
                    } else {
                        counters.count(Reason::Rate);
                    }
                }
                Ok(Some(ClientControl::Ping { time })) if greeted => {
                    if pings.take(1.0) {
                        let _ = out.send(ServerControl::Pong { time, server: clock.now() }).await;
                    } else {
                        counters.count(Reason::Rate);
                    }
                }
                Ok(Some(ClientControl::Leave)) if joined.is_some() => {
                    avatar = None;
                    deadline = tokio::time::Instant::now() + JOIN;
                    if let Some(Joined { seat, events, .. }) = joined.take() {
                        let _ = events.send(Event::Leave { seat }).await;
                    }
                }
                Ok(Some(_)) | Err(_) => break Some(Refusal::Protocol),
            },
            // The instance drops its end when it is closed.
            Some(over) = async { Some((&mut joined.as_mut()?.over).await) }, if joined.is_some() => {
                break Some(over.unwrap_or(Refusal::Closed));
            }
            () = tokio::time::sleep_until(deadline), if joined.is_none() => break Some(Refusal::Protocol),
            () = tokio::time::sleep_until(avatars.ready().into()), if avatar.is_some() => {
                if avatars.take(1.0)
                    && let (Some(avatar), Some(Joined { seat, events, .. })) = (avatar.take(), &joined)
                {
                    let _ = events.send(Event::Avatar { seat: *seat, avatar }).await;
                }
            }
            d = conn.read_datagram(), if joined.is_some() => match d {
                Ok(bytes) => {
                    let Some(Joined { seat, events, .. }) = &joined else {
                        continue;
                    };
                    let seat = *seat;
                    // Over the rate first, so a flood costs no strikes; then bytes and values.
                    let event = match ClientDatagram::decode(&bytes) {
                        Ok(ClientDatagram::Pose { .. }) if !poses.take(1.0) => Err(Reason::Rate),
                        Ok(ClientDatagram::Voice { .. }) if !voices.take(1.0) => Err(Reason::Rate),
                        Ok(ClientDatagram::Ack { acks: a }) if !acks.take(a.len().max(1) as f64) => Err(Reason::Rate),
                        Ok(ClientDatagram::Pose { update, .. }) if !validate::in_range(&update) => Err(Reason::Range),
                        Ok(ClientDatagram::Voice { seq, time, frame }) => validate::on_time(time, clock.now())
                            .map(|()| Event::Voice { seat, seq, time, frame }),
                        Ok(ClientDatagram::Pose { time, update }) => {
                            validate::on_time(time, clock.now()).map(|()| Event::Pose { seat, time, update })
                        }
                        Ok(ClientDatagram::Ack { acks }) => Ok(Event::Acks { seat, acks }),
                        Err(_) => Err(Reason::Malformed),
                    };
                    match event {
                        // A full instance queue drops the datagram rather than slowing the connection.
                        Ok(event) => {
                            if events.try_send(event).is_err() {
                                counters.count(Reason::Busy);
                            }
                        }
                        Err(reason) => {
                            counters.count(reason);
                            if matches!(reason, Reason::Malformed | Reason::Range) && !strikes.take(1.0) {
                                break Some(Refusal::Protocol);
                            }
                        }
                    }
                }
                Err(_) => break None,
            },
        }
    };
    // Before the goodbye, however long that takes. Whose line went silent may come back, and so may who was too slow: the leave
    // that comes later counts only if it did not. When the node itself closes, nobody is told of leaves this way either.
    if let Some(Joined { seat, events, .. }) = joined.take() {
        use ConnectionError::{LocallyClosed, Reset, TimedOut};
        if refusal.is_none() && matches!(conn.close_reason(), Some(TimedOut | Reset | LocallyClosed)) {
            tokio::spawn(async move {
                tokio::time::sleep(GRACE).await;
                let _ = events.send(Event::Leave { seat }).await;
            });
        } else {
            let _ = events.send(Event::Leave { seat }).await;
        }
    }
    let goodbye = async move {
        if let Some(reason) = refusal {
            let _ = out.send(ServerControl::Refused { reason }).await;
        }
        drop(out);
        let _ = writer.await;
    };
    let _ = tokio::time::timeout(LINGER, goodbye).await;
    conn.close(CLOSE_REFUSED.into(), b"done");
}
