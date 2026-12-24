//! One instance's actor: its players, joins and leaves announced to the others, poses applied as they arrive, and at
//! every tick acknowledged and relayed to the players they are due for, against each one's acknowledged state.

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use bytes::Bytes;
use civbb_protocol::pose::{self, Pose, Update};
use civbb_protocol::{AccountId, AvatarId, InstanceId, Message, PlayerId, Refusal, ServerControl, ServerDatagram};
use tokio::sync::{mpsc, oneshot};

use crate::interest::{Rate, TICK};
use crate::metrics::Metrics;
use crate::validate::{self, Bucket, Climb, Reason};
use crate::voice;

/// QUIC application close code for a client that doesn't take in its control messages.
pub const CLOSE_SLOW: u32 = 2;

/// What connection tasks tell an instance.
pub enum Event {
    /// A client asks to join; `out` is its control queue, `reply` gets its id or the refusal.
    Join {
        /// The client's connection, for datagrams and closing.
        conn: quinn::Connection,
        /// Who it is, on a node of a hub.
        account: Option<AccountId>,
        /// Its control queue.
        out: mpsc::Sender<ServerControl>,
        /// Its id, or why not.
        reply: oneshot::Sender<Result<PlayerId, Refusal>>,
    },
    /// A player's pose update, decoded and bounded.
    Pose {
        /// Whose.
        player: PlayerId,
        /// When it was sampled, in server microseconds (low 32 bits), relayed as is.
        time: u32,
        /// The update.
        update: Box<Update>,
    },
    /// A frame of a player's voice, bounded.
    Voice {
        /// Whose.
        player: PlayerId,
        /// Its count of frames, relayed as is, as are the rest.
        seq: u16,
        /// When it was recorded, in server microseconds (low 32 bits).
        time: u32,
        /// The Opus frame.
        frame: Vec<u8>,
    },
    /// The relayed updates a player applied.
    Acks {
        /// Who applied them.
        player: PlayerId,
        /// Sender and sequence number.
        acks: Vec<(PlayerId, u16)>,
    },
    /// A player names the avatar it wears.
    Avatar {
        /// Who.
        player: PlayerId,
        /// The avatar.
        avatar: AvatarId,
    },
    /// A player left or its connection ended.
    Leave {
        /// Who.
        player: PlayerId,
    },
    /// Who is here?
    List {
        /// Gets the answer.
        reply: oneshot::Sender<Vec<PlayerInfo>>,
    },
    /// Ends the instance. Its connection tasks see the queue close and tell their clients.
    Close,
}

/// A player as the admin API lists it.
#[derive(Debug, Clone)]
pub struct PlayerInfo {
    /// Its id in the instance.
    pub player: PlayerId,
    /// Its account, on a node of a hub.
    pub account: Option<AccountId>,
    /// The address it connects from.
    pub address: SocketAddr,
    /// The round trip to it.
    pub rtt: Duration,
    /// The avatar it wears, once named.
    pub avatar: Option<AvatarId>,
}

/// A player's newest pose, as the ticks relay it.
#[derive(Clone)]
struct Newest {
    pose: Arc<Pose>,
    /// When it was sampled, in server microseconds (low 32 bits).
    time: u32,
    /// How many poses the player had before it.
    index: u64,
}

/// One player's poses as another receives them.
#[derive(Default)]
struct Relay {
    poses: pose::Sender,
    /// The last pose sent, by [`Newest::index`].
    sent: Option<u64>,
    rate: Rate,
    /// The first tick that may send again.
    next: u64,
}

struct Player {
    conn: quinn::Connection,
    /// Who it is, on a node of a hub.
    account: Option<AccountId>,
    out: mpsc::Sender<ServerControl>,
    /// The player's own pose stream.
    poses: pose::Receiver,
    /// The other players' poses as this player receives them, by sender.
    relays: HashMap<PlayerId, Relay>,
    /// The avatar it wears, once named.
    avatar: Option<AvatarId>,
    /// Its newest pose, and when that was applied.
    newest: Option<Newest>,
    moved: Instant,
    /// Its newest applied update, until acknowledged.
    applied: Option<u16>,
    /// When its last voice frame came.
    spoke: Option<Instant>,
    /// Whose voices it hears ([`voice::choose`]).
    hears: Vec<PlayerId>,
    /// Jumps past the speed limit it may still make.
    teleports: Bucket,
    /// How far it climbed, for worlds without flight.
    climb: Climb,
}

impl Player {
    /// Queues a control message. A full queue means a receiver that cannot keep up with reliable traffic: its
    /// connection is closed (its task then sends the leave), never buffered without bound.
    fn tell(&self, m: ServerControl) {
        if let Err(mpsc::error::TrySendError::Full(_)) = self.out.try_send(m) {
            self.conn.close(CLOSE_SLOW.into(), b"control queue full");
        }
    }

    /// Whether it talks at `now`.
    fn talking(&self, now: Instant) -> bool {
        self.spoke.is_some_and(|at| now.duration_since(at) < voice::TALKING)
    }

    /// Where it stands, once it said so.
    fn place(&self) -> Option<[f32; 3]> {
        self.newest.as_ref().map(|n| n.pose.root_metres())
    }

    /// Sends a datagram. Datagrams past QUIC's send buffer replace older ones; the node holds nothing for a slow
    /// receiver.
    fn send(&self, m: impl Into<Bytes>) {
        let _ = self.conn.send_datagram(m.into());
    }
}

/// Metres between two places.
fn distance(from: [f32; 3], to: [f32; 3]) -> f32 {
    (0..3).map(|i| (from[i] - to[i]).powi(2)).sum::<f32>().sqrt()
}

/// Chooses whom each player hears among those talking at `now`. Who has sent no pose is nowhere: not heard, and
/// hears nobody (ADR 0178).
fn listen(players: &mut BTreeMap<PlayerId, Player>, now: Instant) {
    let talking: Vec<_> = (players.iter())
        .filter(|(_, p)| p.talking(now))
        .filter_map(|(&id, p)| Some((id, p.place()?)))
        .collect();
    for (&id, p) in players.iter_mut() {
        let Some(ears) = p.place() else {
            continue;
        };
        let others = talking.iter().filter(|(speaker, _)| *speaker != id);
        voice::choose(
            &mut p.hears,
            others.map(|&(speaker, place)| (speaker, distance(ears, place))),
        );
    }
}

/// Sends every player the acknowledgement of its newest pose and the new poses of others that are due at `tick`: all
/// at once, so that QUIC packs them into few packets. Poses leave [`voice::ROOM`] in the queue; the rest wait. Returns
/// whether poses wait for a later tick.
fn relay(players: &mut BTreeMap<PlayerId, Player>, tick: u64) -> bool {
    let now = Instant::now();
    let newest: Vec<_> = (players.iter())
        .filter_map(|(&id, p)| Some((id, p.newest.clone()?, p.talking(now))))
        .map(|(id, n, talking)| (id, n.pose.root_metres(), n, talking))
        .collect();
    // Each tick starts with another sender, so that a receiver without room for all misses each in turn.
    let (last, first) = newest.split_at(tick as usize % newest.len().max(1));
    let mut waiting = false;
    for (&receiver, p) in players.iter_mut() {
        if let Some(seq) = p.applied.take() {
            p.send(ServerDatagram::Ack { seq }.encode());
        }
        // Who has no place yet is sent every pose as if near.
        let ears = p.place();
        let mut room = p.conn.datagram_send_buffer_space().saturating_sub(voice::ROOM);
        for (sender, root, n, talking) in first.iter().chain(last) {
            if *sender == receiver {
                continue;
            }
            let relay = p.relays.entry(*sender).or_default();
            if relay.sent == Some(n.index) {
                continue;
            }
            let speaking = *talking && p.hears.contains(sender);
            let rate = relay.rate.at(ears.map_or(0.0, |e| distance(e, *root)), speaking);
            if rate != relay.rate {
                relay.rate = rate;
                relay.next = rate.slot(tick, *sender, receiver);
            }
            if tick < relay.next || room == 0 {
                waiting = true;
                continue;
            }
            relay.next = rate.slot(tick + 1, *sender, receiver);
            relay.sent = Some(n.index);
            let update = relay.poses.share(&n.pose).into();
            let pose = ServerDatagram::Pose {
                player: *sender,
                time: n.time,
                update,
            }
            .encode();
            room = room.saturating_sub(pose.len());
            p.send(pose);
        }
    }
    waiting
}

/// Runs the instance until [`Event::Close`]; `flight` is whether its world allows flying, `count` is kept at the number
/// of players.
pub async fn run(
    id: InstanceId,
    max_players: usize,
    flight: bool,
    mut events: mpsc::Receiver<Event>,
    metrics: Arc<Metrics>,
    count: Arc<AtomicUsize>,
) {
    let counters = &metrics.dropped;
    let mut players = BTreeMap::<PlayerId, Player>::new();
    let mut next = 0u16;
    let start = tokio::time::Instant::now();
    let mut ticks = tokio::time::interval_at(start, TICK);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Whether anything is there to send; an instance where nothing happens does not tick.
    let mut waiting = false;
    // When it was last chosen who hears whom.
    let mut chosen = Instant::now();
    loop {
        let event = tokio::select! {
            event = events.recv() => match event {
                Some(event) => event,
                None => return,
            },
            _ = ticks.tick(), if waiting => {
                // Ticks are counted by the clock, so coarse timers and skipped ticks don't stretch the rates.
                let tick = start.elapsed().as_nanos() / TICK.as_nanos();
                let began = Instant::now();
                waiting = relay(&mut players, tick as u64);
                metrics.tick(began.elapsed());
                continue;
            }
        };
        match event {
            Event::Join {
                conn,
                account,
                out,
                reply,
            } => {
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
                let mut player = Player {
                    conn,
                    account,
                    out,
                    poses: pose::Receiver::default(),
                    relays: HashMap::new(),
                    avatar: None,
                    newest: None,
                    moved: Instant::now(),
                    applied: None,
                    spoke: None,
                    hears: Vec::new(),
                    teleports: Bucket::new(validate::TELEPORTS, validate::TELEPORTS_PER_SECOND),
                    climb: Climb::default(),
                };
                // The join snapshot (ADR 0141): every player's avatar and newest pose, the pose as the first update
                // of the newcomer's relay, so later deltas build on it. Queued before any datagram is relayed.
                player.tell(ServerControl::Joined { instance: id, you });
                for (&other, p) in &players {
                    let pose = p.newest.as_ref().map(|n| {
                        let relay = player.relays.entry(other).or_default();
                        relay.sent = Some(n.index);
                        (n.time, Box::new(relay.poses.share(&n.pose)))
                    });
                    player.tell(ServerControl::PlayerJoined {
                        player: other,
                        avatar: p.avatar,
                        pose,
                    });
                    p.tell(ServerControl::PlayerJoined {
                        player: you,
                        avatar: None,
                        pose: None,
                    });
                }
                players.insert(you, player);
                count.store(players.len(), Relaxed);
                let _ = reply.send(Ok(you));
            }
            Event::Pose { player, time, update } => {
                let Some(sender) = players.get_mut(&player) else {
                    continue;
                };
                // Stale updates, those whose base the node no longer has, jumps past the speed limit without a
                // teleport left (ADR 0146) and climbs past walking and jumping where flight is forbidden (ADR 0147)
                // are dropped unacknowledged. The first pose and a teleport start a new climb.
                let Some(pose) = sender.poses.peek(&update) else {
                    counters.count(Reason::Stale);
                    continue;
                };
                let climb = match sender.poses.newest() {
                    None => Climb::at(&pose),
                    Some(old) if validate::too_fast(old, &pose, sender.moved.elapsed()) => {
                        if !sender.teleports.take(1.0) {
                            counters.count(Reason::Speed);
                            continue;
                        }
                        Climb::at(&pose)
                    }
                    Some(old) => match sender.climb.step(old, &pose) {
                        Some(climb) => climb,
                        None if flight => Climb::at(&pose),
                        None => {
                            counters.count(Reason::Flight);
                            continue;
                        }
                    },
                };
                sender.climb = climb;
                sender.newest = Some(Newest {
                    pose: Arc::new(sender.poses.keep(update.seq, pose).clone()),
                    time,
                    index: sender.newest.as_ref().map_or(0, |n| n.index + 1),
                });
                sender.moved = Instant::now();
                sender.applied = Some(update.seq);
                waiting = true;
            }
            // Forwarded at once: a tick would add up to 17 ms to every word.
            Event::Voice {
                player,
                seq,
                time,
                frame,
            } => {
                let now = Instant::now();
                let Some(speaker) = players.get_mut(&player) else {
                    continue;
                };
                let starts = !speaker.talking(now);
                speaker.spoke = Some(now);
                if starts || now.duration_since(chosen) >= voice::CHOOSE {
                    listen(&mut players, now);
                    chosen = now;
                }
                let voice = ServerDatagram::Voice {
                    player,
                    seq,
                    time,
                    frame,
                };
                let bytes = Bytes::from(voice.encode());
                for p in players.values().filter(|p| p.hears.contains(&player)) {
                    p.send(bytes.clone());
                }
            }
            Event::Acks { player, acks } => {
                if let Some(p) = players.get_mut(&player) {
                    for (sender, seq) in acks {
                        match p.relays.get_mut(&sender) {
                            Some(relay) if relay.poses.sent(seq) => relay.poses.ack(seq),
                            _ => counters.count(Reason::Spoofed),
                        }
                    }
                }
            }
            Event::Avatar { player, avatar } => {
                if let Some(p) = players.get_mut(&player) {
                    p.avatar = Some(avatar);
                    for (&other, p) in &players {
                        if other != player {
                            p.tell(ServerControl::Avatar { player, avatar });
                        }
                    }
                }
            }
            Event::Close => return,
            Event::List { reply } => {
                let list = players.iter().map(|(&player, p)| PlayerInfo {
                    player,
                    account: p.account,
                    address: p.conn.remote_address(),
                    rtt: p.conn.rtt(),
                    avatar: p.avatar,
                });
                let _ = reply.send(list.collect());
            }
            Event::Leave { player } => {
                if players.remove(&player).is_some() {
                    count.store(players.len(), Relaxed);
                    for p in players.values_mut() {
                        p.relays.remove(&player);
                        p.tell(ServerControl::PlayerLeft { player });
                    }
                }
            }
        }
    }
}
