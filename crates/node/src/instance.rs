//! One instance's actor: its players, joins and leaves announced to the others, poses applied as they arrive, and at
//! every tick acknowledged and relayed to the players they are due for, against each one's acknowledged state. What becomes of
//! things is decided in [`things`](crate::things), who holds whose bone in [`grabs`](crate::grabs).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use bytes::Bytes;
use civbb_protocol::grab;
use civbb_protocol::pose::{self, Pose, Update};
use civbb_protocol::thing::{Item, Request};
use civbb_protocol::{
    AccountId, AvatarId, Identity, InstanceId, Message, PlayerId, Refusal, SeatKey, ServerControl, ServerDatagram,
};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot};

use crate::blocks::{self, List};
use crate::dressing::Leaves;
use crate::grabs::{Grabs, Held};
use crate::interest::{Rate, TICK};
use crate::manager::Seats;
use crate::metrics::Metrics;
use crate::things::{Change, Stand, Table, is_host};
use crate::validate::{self, Bucket, Climb, Reason};
use crate::voice;

/// QUIC application close code for a client that doesn't take in its control messages.
pub const CLOSE_SLOW: u32 = 2;

/// Ticks from one time that players are told what became of things to the next, at least: 20 times a second. However much changes
/// (#304), a line that stalls for as long as it may, 10 s, then leaves room in its control queue.
const TELL: u64 = 3;

/// What holds in an instance.
#[derive(Debug, Clone)]
pub struct Rules {
    /// Players at most.
    pub max_players: usize,
    /// Whether its world allows flying.
    pub flight: bool,
    /// What may be spawned.
    pub items: Arc<[Item]>,
}

/// Who asks to join.
pub struct Guest {
    /// The client's secret: whoever has it is its player (ADR 0213).
    pub key: SeatKey,
    /// Who it is by its token, on a node of a hub.
    pub account: Option<AccountId>,
    /// Until when that token counts, on the node's clock.
    pub expires: u64,
    /// Whether it may come in, or only back.
    pub new: bool,
}

/// A player as one connection has it. Another connection may take the player over; what the first still says is then for
/// nobody.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Seat {
    player: PlayerId,
    /// Which of the instance's joins it was.
    join: u64,
}

/// What connection tasks tell an instance.
pub enum Event {
    /// A client asks to join; `out` is its control queue, `reply` gets its seat or the refusal.
    Join {
        /// The client's connection, for datagrams and closing.
        conn: quinn::Connection,
        /// Who asks.
        guest: Guest,
        /// Its control queue.
        out: mpsc::Sender<ServerControl>,
        /// Hears why the seat is no longer this connection's, or closes with the instance.
        over: oneshot::Sender<Refusal>,
        /// Its seat, or why not.
        reply: oneshot::Sender<Result<Seat, Refusal>>,
    },
    /// A player's pose update, decoded and bounded.
    Pose {
        /// Whose.
        seat: Seat,
        /// When it was sampled, in server microseconds (low 32 bits), relayed as is.
        time: u32,
        /// The update.
        update: Box<Update>,
    },
    /// A frame of a player's voice, bounded.
    Voice {
        /// Whose.
        seat: Seat,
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
        seat: Seat,
        /// Sender and sequence number.
        acks: Vec<(PlayerId, u16)>,
    },
    /// A player names the avatar it wears.
    Avatar {
        /// Who.
        seat: Seat,
        /// The avatar.
        avatar: AvatarId,
    },
    /// A player asks for something to be done with the things here.
    Thing {
        /// Who.
        seat: Seat,
        /// What.
        request: Request,
    },
    /// A player asks for something to be done with its hands on avatars' bones.
    Grab {
        /// Who.
        seat: Seat,
        /// What.
        request: grab::Request,
    },
    /// A player left, or has not come back in time.
    Leave {
        /// Who.
        seat: Seat,
    },
    /// The hub says who is muted for everybody (ADR 0233): these accounts and no others, here now or not.
    Mute {
        /// How often the hub has changed that: who is muted by an older count doesn't count any more.
        changes: u64,
        /// Who.
        accounts: BTreeSet<AccountId>,
    },
    /// The hub has an account removed, wherever its line is.
    Remove {
        /// Who.
        account: AccountId,
    },
    /// The hub says whom an account has blocked (ADR 0245), here now or not.
    Blocks {
        /// Who.
        account: AccountId,
        /// Whom: the newest the node knows.
        list: Arc<List>,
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
    /// Which of the instance's joins that connection made.
    join: u64,
    key: SeatKey,
    /// Who it is, on a node of a hub.
    account: Option<AccountId>,
    out: mpsc::Sender<ServerControl>,
    over: oneshot::Sender<Refusal>,
    /// Its place on the node.
    _place: OwnedSemaphorePermit,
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
    /// Nobody hears it: the hub has its account muted.
    muted: bool,
    /// Whom its account has blocked, as far as the node was told.
    blocks: Option<Arc<List>>,
    /// Who it is apart from (ADR 0245): it gets nothing of them, and they nothing of it. Nearly always empty.
    apart: BTreeSet<PlayerId>,
    /// When its last pose came, applied or not.
    heard: Instant,
    /// Jumps past the speed limit it may still make.
    teleports: Bucket,
    /// How far it climbed, for worlds without flight.
    climb: Climb,
    /// It came back or was silent for [`validate::SILENCE`], and no pose was accepted since: it may have walked any way meanwhile.
    unseen: bool,
}

impl Player {
    /// Queues a control message. A full queue means a receiver that cannot keep up with reliable traffic: its
    /// connection is closed (its task then sends the leave), never buffered without bound.
    fn tell(&self, m: ServerControl) {
        if let Err(mpsc::error::TrySendError::Full(_)) = self.out.try_send(m) {
            self.conn.close(CLOSE_SLOW.into(), b"control queue full");
        }
    }

    /// Tells what became of things, as far as it may see them.
    fn tell_change(&self, change: &Change) {
        for m in change.seen_by(&self.apart).messages() {
            self.tell(m);
        }
    }

    /// Whether it may hear of `by`'s hold on `on`'s avatar: it is apart from neither.
    fn sees(&self, by: PlayerId, on: PlayerId) -> bool {
        !self.apart.contains(&by) && !self.apart.contains(&on)
    }

    /// Tells it of those of `held` that it may see.
    fn tell_holds(&self, held: impl Iterator<Item = Held>) {
        for (by, hand, hold) in held.filter(|&(by, _, hold)| self.sees(by, hold.on)) {
            self.tell(ServerControl::Grabbed { by, hand, hold });
        }
    }

    /// Who it is to the others.
    fn who(&self) -> Identity {
        self.account.map_or_else(|| self.key.identity(), |a| Identity(a.0))
    }

    /// Whether it is `guest`'s.
    fn is(&self, guest: &Guest) -> bool {
        match guest.account {
            Some(account) => self.account == Some(account),
            None => self.key == guest.key,
        }
    }

    /// Its account and whom that has blocked.
    fn party(&self) -> blocks::Party<'_> {
        (self.account, self.blocks.as_deref())
    }

    /// Tells it that `p`, who is `other`, is here, with the avatar and the newest pose: the pose as the first update of the
    /// relay, so later deltas build on it.
    fn meet(&mut self, other: PlayerId, p: &Player) {
        let pose = p.newest.as_ref().map(|n| {
            let relay = self.relays.entry(other).or_default();
            relay.sent = Some(n.index);
            (n.time, Box::new(relay.poses.share(&n.pose)))
        });
        self.tell(ServerControl::PlayerJoined {
            player: other,
            who: p.who(),
            avatar: p.avatar,
            pose,
        });
    }

    /// Whether it talks at `now`.
    fn talking(&self, now: Instant) -> bool {
        self.spoke.is_some_and(|at| now.duration_since(at) < voice::TALKING)
    }

    /// Where it stands, once it said so.
    fn place(&self) -> Option<[f32; 3]> {
        self.newest.as_ref().map(|n| n.pose.root_metres())
    }

    /// Whether it may clear the things of all.
    fn hosts(&self) -> bool {
        is_host(self.conn.remote_address().ip())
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
        let others = (talking.iter()).filter(|(speaker, _)| *speaker != id && !p.apart.contains(speaker));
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
        // Its line was lost; it may come back (ADR 0213).
        if p.conn.close_reason().is_some() {
            continue;
        }
        if let Some(seq) = p.applied.take() {
            p.send(ServerDatagram::Ack { seq }.encode());
        }
        // Who has no place yet is sent every pose as if near.
        let ears = p.place();
        let mut room = p.conn.datagram_send_buffer_space().saturating_sub(voice::ROOM);
        for (sender, root, n, talking) in first.iter().chain(last) {
            if *sender == receiver || p.apart.contains(sender) {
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

/// The player that `seat` is, unless another connection has it now.
fn sits(players: &mut BTreeMap<PlayerId, Player>, seat: Seat) -> Option<&mut Player> {
    players.get_mut(&seat.player).filter(|p| p.join == seat.join)
}

/// Where a player stands, for what it does with things; `None` until it has sent a pose.
fn stand(players: &BTreeMap<PlayerId, Player>, id: PlayerId) -> Option<Stand> {
    Some(Stand::of(&players.get(&id)?.newest.as_ref()?.pose))
}

/// Tells a message about `by`'s hold on `on`'s avatar to every player that is apart from neither.
fn tell_hold(players: &BTreeMap<PlayerId, Player>, by: PlayerId, on: PlayerId, m: &ServerControl) {
    for p in players.values().filter(|p| p.sees(by, on)) {
        p.tell(m.clone());
    }
}

/// Tells that holds have ended.
fn tell_ended(players: &BTreeMap<PlayerId, Player>, ended: Vec<Held>) {
    for (by, hand, hold) in ended {
        let pose = false;
        tell_hold(players, by, hold.on, &ServerControl::LetGo { by, hand, pose });
    }
}

/// What player `me`, who is here, asks for with a hand on a bone, told at once (ADR 0266).
fn grab(players: &BTreeMap<PlayerId, Player>, grabs: &mut Grabs, me: PlayerId, request: grab::Request) {
    match request {
        grab::Request::Grab { hand, hold } => {
            // One's own avatar is where one is; another is in reach, as with things.
            let near = !players[&me].apart.contains(&hold.on)
                && stand(players, me)
                    .is_some_and(|s| hold.on == me || stand(players, hold.on).is_some_and(|o| s.meets(&o)));
            let before = grabs.all().find(|&(by, h, _)| (by, h) == (me, hand));
            let before = before.map(|(_, _, hold)| hold.on);
            let pose = false;
            let let_go = ServerControl::LetGo { by: me, hand, pose };
            if near && grabs.grab(me, hand, hold) {
                tell_hold(players, me, hold.on, &ServerControl::Grabbed { by: me, hand, hold });
                // Who saw the old hold and may not see the new one would take it to go on.
                if let Some(before) = before {
                    for p in players.values() {
                        if p.sees(me, before) && !p.sees(me, hold.on) {
                            p.tell(let_go.clone());
                        }
                    }
                }
            } else {
                // The client opened that hand to grab anew: what it held ends too.
                grabs.let_go(me, hand);
                match before {
                    Some(on) => tell_hold(players, me, on, &let_go),
                    None => players[&me].tell(let_go),
                }
            }
        }
        grab::Request::LetGo { hand, pose } => {
            if let Some(hold) = grabs.let_go(me, hand) {
                tell_hold(players, me, hold.on, &ServerControl::LetGo { by: me, hand, pose });
            }
        }
        grab::Request::ShakeOff { by, hand } => {
            if grabs.shake_off(me, by, hand) {
                let pose = false;
                tell_hold(players, by, me, &ServerControl::LetGo { by, hand, pose });
            }
        }
    }
}

/// Takes a player out and tells the others; `None` if it is not there.
fn remove(
    players: &mut BTreeMap<PlayerId, Player>,
    table: &mut Table,
    leaves: &mut Leaves,
    grabs: &mut Grabs,
    player: PlayerId,
) -> Option<Player> {
    // First: the table knows nothing of who has sent no pose.
    leaves.leave(player);
    // Told by `PlayerLeft` alone.
    grabs.leave(player);
    table.leave(player, |id| stand(players, id));
    let gone = players.remove(&player)?;
    let news = table.news();
    for p in players.values_mut() {
        p.relays.remove(&player);
        // First, so that no thing is ever in the hand of nobody.
        p.tell_change(&news);
        // Who it was apart from knows that it left, and its id will be somebody else's.
        if !p.apart.remove(&player) {
            p.tell(ServerControl::PlayerLeft { player });
        }
    }
    Some(gone)
}

/// `account` has blocked those in `list` and nobody else: its player, if it is here, and each player that it is apart from
/// now leave each other, and who no longer is joins (ADR 0245). A list that is not newer than the player's does nothing.
fn block(
    players: &mut BTreeMap<PlayerId, Player>,
    table: &mut Table,
    leaves: &mut Leaves,
    grabs: &mut Grabs,
    account: AccountId,
    list: Arc<List>,
) {
    let Some((&me, p)) = players.iter_mut().find(|(_, p)| p.account == Some(account)) else {
        return;
    };
    if p.blocks.as_ref().is_some_and(|b| b.changes >= list.changes) {
        return;
    }
    p.blocks = Some(list);
    // What is yet to be told goes first, so that nobody misses a change or hears an old one afterwards.
    let news = table.news();
    players.values().for_each(|p| p.tell_change(&news));
    let mine = players[&me].party();
    let turned: Vec<_> = (players.iter())
        .filter(|&(&id, _)| id != me)
        .filter_map(|(&id, p)| {
            let apart = blocks::apart(mine, p.party());
            (apart != p.apart.contains(&me)).then_some((id, apart))
        })
        .collect();
    for (other, apart) in turned {
        if apart {
            table.part(me, other);
            leaves.part(me, other);
            // Before `turn` says that they left: who sees them still does.
            tell_ended(players, grabs.part(me, other));
        }
        turn(players, table, grabs, me, other, apart);
        turn(players, table, grabs, other, me, apart);
    }
}

/// Player `me` and `other` are apart from now on, or no longer: what that means for `me`.
fn turn(
    players: &mut BTreeMap<PlayerId, Player>,
    table: &Table,
    grabs: &Grabs,
    me: PlayerId,
    other: PlayerId,
    apart: bool,
) {
    let Some(mut p) = players.remove(&me) else {
        return;
    };
    if apart {
        // First, so that no thing is ever in the hand of nobody.
        p.tell_change(&table.all().gone_with(other));
        p.tell(ServerControl::PlayerLeft { player: other });
        p.relays.remove(&other);
        p.hears.retain(|&heard| heard != other);
        p.apart.insert(other);
    } else if let Some(o) = players.get(&other) {
        p.apart.remove(&other);
        p.meet(other, o);
        p.tell_change(&table.all().of(other));
        p.tell_holds(grabs.all().filter(|&(by, _, hold)| by == other || hold.on == other));
    }
    players.insert(me, p);
}

/// Runs the instance until [`Event::Close`]; `count` is kept at the number of players, each of whom has one of the node's `seats`.
pub async fn run(
    id: InstanceId,
    rules: Rules,
    mut events: mpsc::Receiver<Event>,
    metrics: Arc<Metrics>,
    count: Arc<AtomicUsize>,
    seats: Seats,
) {
    let counters = &metrics.dropped;
    let mut table = Table::new(rules.items.len());
    let mut leaves = Leaves::default();
    let mut grabs = Grabs::default();
    let mut players = BTreeMap::<PlayerId, Player>::new();
    let (mut next, mut joins) = (0u16, 0u64);
    let start = tokio::time::Instant::now();
    let mut ticks = tokio::time::interval_at(start, TICK);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Whether anything is there to send; an instance where nothing happens does not tick.
    let mut waiting = false;
    // The first tick that may tell what became of things.
    let mut tell = 0;
    // Whom the hub has muted, and its count of the changes.
    let mut muted = (0, BTreeSet::new());
    // When it was last chosen who hears whom.
    let mut chosen = Instant::now();
    loop {
        let event = tokio::select! {
            event = events.recv() => match event {
                Some(event) => event,
                None => return,
            },
            _ = ticks.tick(), if waiting || table.has_news() => {
                // Ticks are counted by the clock, so coarse timers and skipped ticks don't stretch the rates.
                let tick = (start.elapsed().as_nanos() / TICK.as_nanos()) as u64;
                let began = Instant::now();
                waiting = relay(&mut players, tick);
                if table.has_news() && tick >= tell {
                    tell = tick + TELL;
                    let news = table.news();
                    players.values().for_each(|p| p.tell_change(&news));
                }
                metrics.tick(began.elapsed());
                continue;
            }
        };
        match event {
            Event::Join {
                conn,
                guest,
                out,
                over,
                reply,
            } => {
                // Before it finds its player: that may be in already again, with a newer token.
                if guest.account.is_some_and(|a| seats.removed.has(a, id, guest.expires)) {
                    let _ = reply.send(Err(Refusal::Token));
                    continue;
                }
                joins += 1;
                let known = players.iter().find(|(_, p)| p.is(&guest)).map(|(&id, _)| id);
                // Who comes back may have a newer list than its player: its account is its player's, with a token or without.
                let account = known.and_then(|id| players[&id].account).or(guest.account);
                let list = account.and_then(|a| seats.blocks.of(a));
                if let (Some(_), Some(account), Some(list)) = (known, account, list.clone()) {
                    block(&mut players, &mut table, &mut leaves, &mut grabs, account, list);
                }
                let known = known.and_then(|id| Some((id, players.remove(&id)?)));
                let back = known.is_some();
                let (you, mut player) = match known {
                    // Its player goes on where the others see it, with what it may still do (ADR 0213). The connection it had,
                    // silent or not, is over; what goes both ways begins anew.
                    Some((id, p)) => {
                        let _ = p.over.send(Refusal::Elsewhere);
                        let player = Player {
                            conn,
                            join: joins,
                            key: guest.key,
                            out,
                            over,
                            poses: pose::Receiver::default(),
                            relays: HashMap::new(),
                            applied: None,
                            unseen: true,
                            ..p
                        };
                        (id, player)
                    }
                    None => {
                        let place = if !guest.new {
                            Err(Refusal::Token)
                        } else if players.len() >= rules.max_players.min(usize::from(u16::MAX)) {
                            Err(Refusal::Full)
                        } else {
                            seats.take().ok_or(Refusal::Full)
                        };
                        let place = match place {
                            Ok(place) => place,
                            Err(reason) => {
                                let _ = reply.send(Err(reason));
                                continue;
                            }
                        };
                        // Ids are not reused right away, so a late datagram is never taken for a newcomer's.
                        while players.contains_key(&PlayerId(next)) {
                            next = next.wrapping_add(1);
                        }
                        let id = PlayerId(next);
                        next = next.wrapping_add(1);
                        let player = Player {
                            conn,
                            join: joins,
                            key: guest.key,
                            account: guest.account,
                            out,
                            over,
                            _place: place,
                            poses: pose::Receiver::default(),
                            relays: HashMap::new(),
                            avatar: None,
                            newest: None,
                            moved: Instant::now(),
                            applied: None,
                            heard: Instant::now(),
                            spoke: None,
                            hears: Vec::new(),
                            muted: guest.account.is_some_and(|a| muted.1.contains(&a)),
                            blocks: list,
                            apart: BTreeSet::new(),
                            teleports: Bucket::new(validate::TELEPORTS, validate::TELEPORTS_PER_SECOND),
                            climb: Climb::default(),
                            unseen: false,
                        };
                        (id, player)
                    }
                };
                let who = player.who();
                // The join snapshot (ADR 0141): every player's avatar and newest pose, but for those it is apart from. Queued
                // before any datagram is relayed.
                player.tell(ServerControl::Joined { instance: id, you });
                if player.muted {
                    player.tell(ServerControl::Muted { muted: true });
                }
                for (&other, p) in &mut players {
                    if !back && blocks::apart(player.party(), p.party()) {
                        player.apart.insert(other);
                        p.apart.insert(you);
                    }
                    if player.apart.contains(&other) {
                        continue;
                    }
                    player.meet(other, p);
                    if !back {
                        p.tell(ServerControl::PlayerJoined {
                            player: you,
                            who,
                            avatar: None,
                            pose: None,
                        });
                    }
                }
                // One message each, however many there are, so that they fit the queue beside the players.
                if !rules.items.is_empty() {
                    player.tell(ServerControl::Items {
                        host: player.hosts(),
                        items: rules.items.to_vec(),
                    });
                }
                player.tell_change(&table.all());
                // A seat that comes back knows again what it and the others let each other do.
                for &other in players.keys() {
                    if let Some(m) = leaves.between(you, other) {
                        player.tell(m);
                    }
                }
                player.tell_holds(grabs.all());
                players.insert(you, player);
                count.store(players.len(), Relaxed);
                let _ = reply.send(Ok(Seat {
                    player: you,
                    join: joins,
                }));
            }
            Event::Pose { seat, time, update } => {
                let Some(sender) = sits(&mut players, seat) else {
                    continue;
                };
                // Stale updates, those whose base the node no longer has, jumps past the speed limit without a
                // teleport left (ADR 0146) and climbs past walking and jumping where flight is forbidden (ADR 0147)
                // are dropped unacknowledged. The first pose and a teleport start a new climb. Who comes back or was silent
                // may have climbed a stair unseen: that takes a teleport, so silences allow no more than jumps do.
                let Some(pose) = sender.poses.peek(&update) else {
                    counters.count(Reason::Stale);
                    continue;
                };
                sender.unseen |= sender.heard.elapsed() >= validate::SILENCE;
                sender.heard = Instant::now();
                let climb = match sender.newest.as_ref().map(|n| &*n.pose) {
                    None => Climb::at(&pose),
                    Some(old) => {
                        let climb = sender.climb.step(old, &pose);
                        let climbed = sender.unseen && climb.is_none() && !rules.flight;
                        if climbed || validate::too_fast(old, &pose, sender.moved.elapsed()) {
                            if !sender.teleports.take(1.0) {
                                counters.count(Reason::Speed);
                                continue;
                            }
                            Climb::at(&pose)
                        } else if let Some(climb) = climb {
                            climb
                        } else if rules.flight {
                            Climb::at(&pose)
                        } else {
                            counters.count(Reason::Flight);
                            continue;
                        }
                    }
                };
                (sender.climb, sender.unseen) = (climb, false);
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
            Event::Voice { seat, seq, time, frame } => {
                let (now, player) = (Instant::now(), seat.player);
                let Some(speaker) = sits(&mut players, seat) else {
                    continue;
                };
                if speaker.muted {
                    counters.count(Reason::Muted);
                    continue;
                }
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
            Event::Acks { seat, acks } => {
                if let Some(p) = sits(&mut players, seat) {
                    for (sender, seq) in acks {
                        match p.relays.get_mut(&sender) {
                            Some(relay) if relay.poses.sent(seq) => relay.poses.ack(seq),
                            _ => counters.count(Reason::Spoofed),
                        }
                    }
                }
            }
            Event::Avatar { seat, avatar } => {
                let player = seat.player;
                // Who comes back names the one it wears.
                let Some(p) = sits(&mut players, seat) else {
                    continue;
                };
                let before = p.avatar.replace(avatar);
                if before != Some(avatar) {
                    // The bones were the old one's.
                    if before.is_some() {
                        tell_ended(&players, grabs.on(player));
                    }
                    for (&other, p) in &players {
                        if other != player && !p.apart.contains(&player) {
                            p.tell(ServerControl::Avatar { player, avatar });
                        }
                    }
                }
            }
            Event::Thing { seat, request } => {
                let Some(host) = sits(&mut players, seat).map(|p| p.hosts()) else {
                    continue;
                };
                let me = seat.player;
                // A thing that it may not see is not there for it.
                if let Some(thing) = blocks::named(&request)
                    && table.about([thing]).hidden(&players[&me].apart)
                {
                    let gone = vec![thing];
                    players[&me].tell(ServerControl::ThingsGone { things: gone });
                    continue;
                }
                match request {
                    Request::AskToDress { who } | Request::MayDress { who, .. } => {
                        let changed = who != me
                            && players.contains_key(&who)
                            && !players[&me].apart.contains(&who)
                            && match request {
                                Request::MayDress { may, .. } => leaves.let_(who, me, may),
                                _ => leaves.ask(me, who),
                            };
                        if changed {
                            players[&me].tell(leaves.state(me, who));
                            players[&who].tell(leaves.state(who, me));
                        }
                    }
                    Request::Dress { who, .. } if !leaves.may(me, who) => {
                        players[&me].tell_change(&table.truth(&request));
                    }
                    _ => {
                        if let Err(truth) = table.ask(me, host, &request, |id| stand(&players, id)) {
                            players[&me].tell_change(&truth);
                        }
                    }
                }
            }
            Event::Grab { seat, request } => {
                if sits(&mut players, seat).is_some() {
                    grab(&players, &mut grabs, seat.player, request);
                }
            }
            Event::Mute { changes, accounts } => {
                if changes <= muted.0 {
                    continue;
                }
                muted = (changes, accounts);
                for p in players.values_mut() {
                    let now = p.account.is_some_and(|a| muted.1.contains(&a));
                    if std::mem::replace(&mut p.muted, now) != now {
                        // It talks no more, so its place among those heard is free.
                        p.spoke = None;
                        p.tell(ServerControl::Muted { muted: now });
                    }
                }
            }
            Event::Blocks { account, list } => {
                block(&mut players, &mut table, &mut leaves, &mut grabs, account, list);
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
            Event::Leave { seat } => {
                if sits(&mut players, seat).is_some() {
                    remove(&mut players, &mut table, &mut leaves, &mut grabs, seat.player);
                    count.store(players.len(), Relaxed);
                }
            }
            Event::Remove { account } => {
                let there = players
                    .iter()
                    .find(|(_, p)| p.account == Some(account))
                    .map(|(&id, _)| id);
                if let Some(p) = there.and_then(|id| remove(&mut players, &mut table, &mut leaves, &mut grabs, id)) {
                    count.store(players.len(), Relaxed);
                    // Its connection says so and ends. If that is lost already, nobody comes back to the seat.
                    let _ = p.over.send(Refusal::Token);
                }
            }
        }
    }
}
