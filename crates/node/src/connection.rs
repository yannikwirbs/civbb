//! One client connection: the control stream's hello, join and leave in order, its datagrams to its instance.

use std::sync::Arc;
use std::time::Duration;

use civbb_protocol::{
    AvatarId, ClientControl, ClientDatagram, Message, PlayerId, Refusal, ServerControl, frame, negotiate,
};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot};

use crate::Clock;
use crate::instance::Event;
use crate::manager::Manager;
use crate::metrics::Meter;
use crate::validate::{self, Bucket, Reason};

/// Control messages queued for one client before it counts as too slow (`instance::CLOSE_SLOW`).
const CONTROL_QUEUE: usize = 256;
/// How long a refused client gets to receive the refusal before the connection closes.
const LINGER: Duration = Duration::from_secs(2);
/// How long a connection may exist without being in an instance: before its join and after leaving.
pub const JOIN: Duration = Duration::from_secs(5);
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
/// receive it.
async fn write(mut send: quinn::SendStream, mut out: mpsc::Receiver<ServerControl>) {
    while let Some(m) = out.recv().await {
        if send.write_all(&frame::encode(&m)).await.is_err() {
            return;
        }
    }
    let _ = send.finish();
    let _ = tokio::time::timeout(LINGER, send.stopped()).await;
}

/// Being in an instance: as which player, its queue, and the seat taken on the node.
struct Joined {
    player: PlayerId,
    events: mpsc::Sender<Event>,
    _seat: OwnedSemaphorePermit,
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
    let writer = tokio::spawn(write(send, queue));
    let mut control = Control { recv, buf: Vec::new() };
    let mut greeted = false;
    let mut joined: Option<Joined> = None;
    let acks_per_second = validate::ACKS_PER_PLAYER * manager.max_players.max(1) as f64;
    let mut poses = Bucket::new(validate::POSE_BURST, validate::POSES_PER_SECOND);
    let mut voices = Bucket::new(validate::VOICE_BURST, validate::VOICES_PER_SECOND);
    let mut acks = Bucket::new(acks_per_second, acks_per_second);
    let mut avatars = Bucket::new(validate::AVATAR_BURST, validate::AVATARS_PER_SECOND);
    let mut pings = Bucket::new(validate::PING_BURST, validate::PINGS_PER_SECOND);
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
                Ok(Some(ClientControl::Join { instance })) if greeted && joined.is_none() => {
                    let Some(events) = manager.events(instance) else {
                        let _ = out.send(ServerControl::Refused { reason: Refusal::NoInstance }).await;
                        continue;
                    };
                    let Some(seat) = manager.seat() else {
                        let _ = out.send(ServerControl::Refused { reason: Refusal::Full }).await;
                        continue;
                    };
                    let (reply, answer) = oneshot::channel();
                    let join = Event::Join { conn: conn.clone(), out: out.clone(), reply };
                    if events.send(join).await.is_err() {
                        break Some(Refusal::Closed);
                    }
                    match answer.await {
                        Ok(Ok(player)) => joined = Some(Joined { player, events, _seat: seat }),
                        Ok(Err(reason)) => {
                            let _ = out.send(ServerControl::Refused { reason }).await;
                        }
                        Err(_) => break Some(Refusal::Closed),
                    }
                }
                Ok(Some(ClientControl::Avatar { avatar: named })) if joined.is_some() => {
                    match &joined {
                        Some(Joined { player, events, .. }) if avatar.is_none() && avatars.take(1.0) => {
                            let _ = events.send(Event::Avatar { player: *player, avatar: named }).await;
                        }
                        _ => avatar = Some(named),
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
                    if let Some(Joined { player, events, .. }) = joined.take() {
                        let _ = events.send(Event::Leave { player }).await;
                    }
                }
                Ok(Some(_)) | Err(_) => break Some(Refusal::Protocol),
            },
            () = async { if let Some(j) = &joined { j.events.closed().await } }, if joined.is_some() => {
                break Some(Refusal::Closed);
            }
            () = tokio::time::sleep_until(deadline), if joined.is_none() => break Some(Refusal::Protocol),
            () = tokio::time::sleep_until(avatars.ready().into()), if avatar.is_some() => {
                if avatars.take(1.0)
                    && let (Some(avatar), Some(Joined { player, events, .. })) = (avatar.take(), &joined)
                {
                    let _ = events.send(Event::Avatar { player: *player, avatar }).await;
                }
            }
            d = conn.read_datagram(), if joined.is_some() => match d {
                Ok(bytes) => {
                    let Some(Joined { player, events, .. }) = &joined else {
                        continue;
                    };
                    let player = *player;
                    // Over the rate first, so a flood costs no strikes; then bytes and values.
                    let event = match ClientDatagram::decode(&bytes) {
                        Ok(ClientDatagram::Pose { .. }) if !poses.take(1.0) => Err(Reason::Rate),
                        Ok(ClientDatagram::Voice { .. }) if !voices.take(1.0) => Err(Reason::Rate),
                        Ok(ClientDatagram::Ack { acks: a }) if !acks.take(a.len().max(1) as f64) => Err(Reason::Rate),
                        Ok(ClientDatagram::Pose { time, update })
                            if !validate::in_range(&update) || !validate::on_time(time, clock.now()) =>
                        {
                            Err(Reason::Range)
                        }
                        Ok(ClientDatagram::Voice { time, .. }) if !validate::on_time(time, clock.now()) => {
                            Err(Reason::Range)
                        }
                        Ok(ClientDatagram::Voice { seq, time, frame }) => Ok(Event::Voice { player, seq, time, frame }),
                        Ok(ClientDatagram::Pose { time, update }) => Ok(Event::Pose { player, time, update }),
                        Ok(ClientDatagram::Ack { acks }) => Ok(Event::Acks { player, acks }),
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
    if let Some(Joined { player, events, .. }) = joined {
        let _ = events.send(Event::Leave { player }).await;
    }
    if let Some(reason) = refusal {
        let _ = out.send(ServerControl::Refused { reason }).await;
    }
    drop(out);
    let _ = writer.await;
    conn.close(CLOSE_REFUSED.into(), b"done");
}
