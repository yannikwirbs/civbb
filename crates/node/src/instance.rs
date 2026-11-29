//! One instance's actor: its players, joins and leaves announced to the others, poses relayed as datagrams.

use std::collections::BTreeMap;

use civbb_protocol::{InstanceId, Message, PlayerId, Refusal, ServerControl, ServerDatagram};
use tokio::sync::{mpsc, oneshot};

/// QUIC application close code for a player whose control queue overflowed.
pub const CLOSE_SLOW: u32 = 2;

/// What connection tasks tell an instance.
pub enum Event {
    /// A client asks to join; `out` is its control queue, `reply` gets its id or the refusal.
    Join {
        /// The client's connection, for datagrams and closing.
        conn: quinn::Connection,
        /// Its control queue.
        out: mpsc::Sender<ServerControl>,
        /// Its id, or why not.
        reply: oneshot::Sender<Result<PlayerId, Refusal>>,
    },
    /// A player's pose payload, decoded and bounded.
    Pose {
        /// Whose.
        player: PlayerId,
        /// The payload.
        data: Vec<u8>,
    },
    /// A player left or its connection ended.
    Leave {
        /// Who.
        player: PlayerId,
    },
}

struct Player {
    conn: quinn::Connection,
    out: mpsc::Sender<ServerControl>,
}

impl Player {
    /// Queues a control message. A full queue means a receiver that cannot keep up with reliable traffic: its
    /// connection is closed (its task then sends the leave), never buffered without bound.
    fn tell(&self, m: ServerControl) {
        if let Err(mpsc::error::TrySendError::Full(_)) = self.out.try_send(m) {
            self.conn.close(CLOSE_SLOW.into(), b"control queue full");
        }
    }
}

/// Runs the instance until every sender of `events` is gone.
pub async fn run(id: InstanceId, max_players: usize, mut events: mpsc::Receiver<Event>) {
    let mut players = BTreeMap::<PlayerId, Player>::new();
    let mut next = 0u16;
    while let Some(event) = events.recv().await {
        match event {
            Event::Join { conn, out, reply } => {
                if players.len() >= max_players.min(usize::from(u16::MAX)) {
                    let _ = reply.send(Err(Refusal::Full));
                    continue;
                }
                // Ids are not reused right away, so a late datagram is never taken for a newcomer's.
                while players.contains_key(&PlayerId(next)) {
                    next = next.wrapping_add(1);
                }
                let you = PlayerId(next);
                next = next.wrapping_add(1);
                let player = Player { conn, out };
                player.tell(ServerControl::Joined { instance: id, you });
                for (&other, p) in &players {
                    player.tell(ServerControl::PlayerJoined { player: other });
                    p.tell(ServerControl::PlayerJoined { player: you });
                }
                players.insert(you, player);
                let _ = reply.send(Ok(you));
            }
            Event::Pose { player, data } => {
                if !players.contains_key(&player) {
                    continue;
                }
                let bytes = bytes::Bytes::from(ServerDatagram::Pose { player, data }.encode());
                for (&other, p) in &players {
                    // Datagrams past QUIC's send buffer replace older ones: a slow receiver loses poses, the
                    // node holds nothing for it.
                    if other != player {
                        let _ = p.conn.send_datagram(bytes.clone());
                    }
                }
            }
            Event::Leave { player } => {
                if players.remove(&player).is_some() {
                    for p in players.values() {
                        p.tell(ServerControl::PlayerLeft { player });
                    }
                }
            }
        }
    }
}
