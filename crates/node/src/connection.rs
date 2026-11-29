//! One client connection: the control stream's hello, join and leave in order, its datagrams to its instance.

use std::sync::Arc;
use std::time::Duration;

use civbb_protocol::{ClientControl, ClientDatagram, Message, PlayerId, Refusal, ServerControl, frame, negotiate};
use tokio::sync::{mpsc, oneshot};

use crate::Instances;
use crate::instance::Event;

/// Control messages queued for one client before it counts as too slow (`instance::CLOSE_SLOW`).
const CONTROL_QUEUE: usize = 256;
/// How long a refused client gets to receive the refusal before the connection closes.
const LINGER: Duration = Duration::from_secs(2);
/// QUIC application close code after a refusal that ends the connection.
const CLOSE_REFUSED: u32 = 1;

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

/// Serves `conn` until it closes or breaks the protocol.
pub async fn serve(conn: quinn::Connection, instances: Arc<Instances>) {
    let Ok((send, recv)) = conn.accept_bi().await else {
        return;
    };
    let (out, queue) = mpsc::channel(CONTROL_QUEUE);
    let writer = tokio::spawn(write(send, queue));
    let mut control = Control { recv, buf: Vec::new() };
    let mut greeted = false;
    let mut joined: Option<(PlayerId, mpsc::Sender<Event>)> = None;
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
                    let Some(events) = instances.get(&instance) else {
                        let _ = out.send(ServerControl::Refused { reason: Refusal::NoInstance }).await;
                        continue;
                    };
                    let (reply, answer) = oneshot::channel();
                    let join = Event::Join { conn: conn.clone(), out: out.clone(), reply };
                    if events.send(join).await.is_err() {
                        break None;
                    }
                    match answer.await {
                        Ok(Ok(player)) => joined = Some((player, events.clone())),
                        Ok(Err(reason)) => {
                            let _ = out.send(ServerControl::Refused { reason }).await;
                        }
                        Err(_) => break None,
                    }
                }
                Ok(Some(ClientControl::Avatar { avatar })) if joined.is_some() => {
                    if let Some((player, events)) = &joined {
                        let _ = events.send(Event::Avatar { player: *player, avatar }).await;
                    }
                }
                Ok(Some(ClientControl::Leave)) if joined.is_some() => {
                    if let Some((player, events)) = joined.take() {
                        let _ = events.send(Event::Leave { player }).await;
                    }
                }
                Ok(Some(_)) | Err(_) => break Some(Refusal::Protocol),
            },
            d = conn.read_datagram(), if joined.is_some() => match d {
                Ok(bytes) => {
                    // Undecodable datagrams are dropped; #186 counts them.
                    if let (Some((player, events)), Ok(d)) = (&joined, ClientDatagram::decode(&bytes)) {
                        let player = *player;
                        let event = match d {
                            ClientDatagram::Pose { update } => Event::Pose { player, update },
                            ClientDatagram::Ack { acks } => Event::Acks { player, acks },
                        };
                        // A full instance queue drops the datagram rather than slowing the connection.
                        let _ = events.try_send(event);
                    }
                }
                Err(_) => break None,
            },
        }
    };
    if let Some((player, events)) = joined {
        let _ = events.send(Event::Leave { player }).await;
    }
    if let Some(reason) = refusal {
        let _ = out.send(ServerControl::Refused { reason }).await;
    }
    drop(out);
    let _ = writer.await;
    conn.close(CLOSE_REFUSED.into(), b"done");
}
