//! The client's network side (design doc §12, ADR 0140): the [`Network`] resource, which holds the network thread's
//! [`Link`], and the system of [`civbb_core::schedule::Step::NetworkApply`] that applies what arrived and hands the
//! player's pose to the thread at 30 Hz.

pub mod buffer;
pub mod clock;
pub mod fetch;
pub mod grabs;
pub mod link;
pub mod names;
pub mod pose;
pub mod remote;
pub mod shared;
pub mod things;
pub mod ticket;

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use bevy_ecs::prelude::*;
use civbb_core::math::sub;
use civbb_core::schedule::Dt;
use civbb_format::math::Vec3;
use civbb_protocol::thing::Request;
use civbb_protocol::{AvatarId, Identity, PlayerId};

pub use buffer::Buffer;
pub use link::{Connect, Denied, Event, Line, Link, Place, Renew};

use crate::controller::WorldMesh;
use crate::face::FaceTracking;
use crate::frame::Shows;
use crate::hearing::Hearing;
use crate::island::Island;
use crate::player::{Input, Player};
use crate::spawn::{self, Start};
use grabs::Grabs;
use shared::{Answer, Shared};
use things::{Dressing, Things};

/// Seconds between the player's poses: 30 Hz (design doc §12 State sync).
pub const INTERVAL: f32 = 1.0 / 30.0;

/// How long the others still stand where they were once the connection is lost. A first attempt or two fall into it.
const HOLD: Duration = Duration::from_secs(5);

/// Where the connection is.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Connecting, saying hello and joining.
    Joining,
    /// In the instance as this player.
    Joined(PlayerId),
    /// Lost, and why, or not made yet: the network thread tries again (ADR 0190).
    Lost(String),
    /// Over for good, and why; the local player keeps running.
    Ended(String),
}

/// Another player in the instance, as the network brought it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Remote {
    /// Who it is, whatever its number.
    pub who: Identity,
    /// The avatar it wears, once named.
    pub avatar: Option<AvatarId>,
    /// Its poses, played a delay behind the server clock.
    pub buffer: Buffer,
}

/// The connection to a node and what it brought: the players in the instance, their avatars and newest poses.
#[derive(Resource)]
pub struct Network {
    link: Link,
    /// Where the connection is.
    pub status: Status,
    /// The other players in the instance.
    pub players: BTreeMap<PlayerId, Remote>,
    /// The toy box (ADR 0217).
    pub things: Things,
    /// Whose hand holds which bone (ADR 0266).
    pub grabs: Grabs,
    /// What the world's scripts share (ADR 0298).
    pub shared: Shared,
    /// Nobody hears this player: the instance's owner or a moderator has it muted (ADR 0233).
    pub muted: bool,
    /// Poses handed to the network thread.
    pub sent: u64,
    /// How far the player was moved to its place in the instance, for a camera that does not follow it; whoever moves
    /// one takes it.
    pub moved: Option<Vec3>,
    /// Everyone who was there at the join is in `players`.
    present: bool,
    /// How long the others of a lost connection are kept.
    pub hold: Duration,
    /// When the connection was lost, until everyone who is there now is known.
    lost: Option<Instant>,
    /// Those of `players` known from before, whom the node has not named since.
    held: BTreeSet<PlayerId>,
    /// Those named since a system last looked, and who they are.
    named: Vec<(PlayerId, Identity)>,
    /// The [`Link::numbering`] that `players` go by, and whether it changed since a system last looked.
    numbering: u32,
    renumbered: bool,
    /// The player was given its place; no pose is sent before.
    placed: bool,
    /// Seconds since the last pose was due.
    since: f32,
}

impl Network {
    /// The resource for a started `link`.
    pub fn new(link: Link) -> Self {
        Network {
            link,
            status: Status::Joining,
            players: BTreeMap::new(),
            things: Things::default(),
            grabs: Grabs::default(),
            shared: Shared::default(),
            muted: false,
            sent: 0,
            moved: None,
            present: false,
            hold: HOLD,
            lost: None,
            held: BTreeSet::new(),
            named: Vec::new(),
            numbering: 0,
            renumbered: false,
            placed: false,
            since: 0.0,
        }
    }

    /// One line for the viewer's title.
    pub fn summary(&self) -> String {
        match &self.status {
            Status::Joining => "joining".into(),
            Status::Joined(you) => format!("player {} of {}", you.0, self.players.len() + 1),
            Status::Lost(why) => format!("reconnecting ({why})"),
            Status::Ended(why) => format!("disconnected: {why}"),
        }
    }

    /// The server clock now, as the network thread estimates it, in microseconds (ADR 0148).
    pub fn server_time(&self) -> i64 {
        self.link.server_time()
    }

    /// Whether everyone who was there at the last join is in [`Network::players`].
    pub(crate) fn complete(&self) -> bool {
        self.present
    }

    /// The [`Link::numbering`] that `players` go by.
    pub(crate) fn numbering(&self) -> u32 {
        self.numbering
    }

    /// Names the avatar the local player wears; the network thread sends it once joined and on every change.
    pub fn set_avatar(&self, avatar: AvatarId) {
        self.link.set_avatar(avatar);
    }

    /// Asks the node to do something with things (ADR 0217); what comes of it is in [`Network::things`]. `false` when it can't be
    /// sent now.
    pub fn ask(&self, request: Request) -> bool {
        matches!(self.status, Status::Joined(_)) && self.link.ask(request)
    }

    /// As [`Network::ask`], for what a hand does with bones (ADR 0266).
    pub fn grab(&self, request: civbb_protocol::grab::Request) -> bool {
        matches!(self.status, Status::Joined(_)) && self.link.grab(request)
    }

    /// Names the world's script module by its hash, now and after every join; the answer is [`Shared::answer`].
    pub fn share(&self, module: [u8; 32]) {
        self.link.set_module(module);
    }

    /// As [`Network::ask`], for the world's scripts; `false` also while the node doesn't share them.
    pub fn script(&self, request: civbb_protocol::script::Request) -> bool {
        matches!(self.status, Status::Joined(_))
            && self.shared.answer().is_some_and(|answer| answer.shared)
            && self.link.script(request)
    }

    /// Whether `player` is this one or another in the instance: about nobody else a node can say anything.
    fn knows(&self, player: PlayerId) -> bool {
        self.things.you == Some(player) || self.players.contains_key(&player)
    }

    /// Applies every event waiting. Each frame does; while none runs somebody else must, or the queue fills up and the
    /// network thread waits for room, with everyone's voices.
    pub fn receive(&mut self) {
        while let Some(event) = self.link.poll() {
            self.apply(event);
        }
        if self.lost.is_some_and(|at| at.elapsed() > self.hold) {
            self.let_go();
        }
    }

    /// Forgets the players whom the node has not named since the connection was lost.
    fn let_go(&mut self) {
        for player in std::mem::take(&mut self.held) {
            self.players.remove(&player);
            self.grabs.leave(player);
        }
    }

    fn apply(&mut self, event: Event) {
        match event {
            Event::Joined { you } => {
                eprintln!("civbb-client: network: joined as player {}", you.0);
                self.status = Status::Joined(you);
                (self.present, self.muted) = (false, false);
                self.things.join(you);
                self.grabs = Grabs::default();
                self.shared.join();
                let numbering = self.link.numbering();
                if std::mem::replace(&mut self.numbering, numbering) != numbering {
                    self.renumbered = true;
                    self.named.clear();
                    // Those shown may be in the hands of who has the holder's number now.
                    self.things.settled = true;
                    self.let_go();
                }
            }
            Event::Present => {
                (self.present, self.lost) = (true, None);
                self.things.settled = true;
                self.let_go();
            }
            Event::PlayerJoined { player, who, avatar } => {
                self.held.remove(&player);
                self.named.push((player, who));
                let remote = self.players.entry(player).or_default();
                // Whoever is known from before goes on from where it stands.
                if remote.who != who {
                    *remote = Remote::default();
                }
                (remote.who, remote.avatar) = (who, avatar);
            }
            Event::Avatar { player, avatar } => {
                if let Some(remote) = self.players.get_mut(&player) {
                    remote.avatar = Some(avatar);
                }
            }
            Event::PlayerLeft(p) => {
                self.players.remove(&p);
                self.things.dressing.remove(&p);
                self.grabs.leave(p);
                self.shared.leave(p);
            }
            Event::Pose {
                player,
                time,
                arrival,
                pose,
            } => {
                if let Some(remote) = self.players.get_mut(&player) {
                    remote.buffer.push(time, arrival, pose);
                }
            }
            Event::Items { host, items } => self.things.offer(host, items),
            Event::Things(things) => self.things.put(things),
            Event::ThingsGone(gone) => gone.iter().for_each(|id| _ = self.things.all.remove(id)),
            Event::Dressing { who, asks, lets, may } => {
                // Only about players who are here, so a node can't grow the map past them.
                let now = Dressing { asks, lets, may };
                if now == Dressing::default() || !self.players.contains_key(&who) {
                    self.things.dressing.remove(&who);
                } else {
                    self.things.dressing.insert(who, now);
                }
            }
            Event::Grabbed { by, hand, hold } => {
                if self.knows(by) && self.knows(hold.on) {
                    self.grabs.grabbed(by, hand, hold);
                }
            }
            Event::LetGo { by, hand, pose } => {
                if self.knows(by) {
                    self.grabs.let_go(by, hand, pose);
                }
            }
            Event::World { shared, master } => self.shared.world(Answer { shared, master }),
            Event::Owners(owners) => self.shared.owned(owners),
            Event::States(states) => self.shared.stated(states),
            Event::Called { of, name } => self.shared.called(of, name),
            Event::Muted(muted) => {
                let now = if muted {
                    "nobody hears you"
                } else {
                    "you may be heard again"
                };
                eprintln!("civbb-client: network: a moderator decided: {now}");
                self.muted = muted;
            }
            Event::Lost(why) => {
                let status = Status::Lost(why);
                if self.status != status {
                    self.status = status;
                    eprintln!("civbb-client: network: {}", self.summary());
                }
                self.lost.get_or_insert_with(Instant::now);
                self.held = self.players.keys().copied().collect();
            }
            Event::Ended(why) => {
                eprintln!("civbb-client: network: {why}");
                self.status = Status::Ended(why);
                self.players.clear();
                self.grabs = Grabs::default();
                self.shared = Shared::default();
                self.things = Things {
                    lists: self.things.lists.wrapping_add(1),
                    settled: true,
                    ..Things::default()
                };
            }
        }
    }
}

/// The system of `PosesIn` between the headset's and the player's: once the player has joined, everyone there is known
/// and its island is shown, moves it to its place in the instance ([`spawn::place`]), wherever it went before. Whoever comes back
/// after a lost connection stays where it is.
pub(crate) fn place_system(
    mut net: ResMut<Network>,
    mut player: ResMut<Player>,
    mut input: ResMut<Input>,
    world: Res<WorldMesh>,
    start: Res<Start>,
) {
    let Status::Joined(you) = net.status else {
        return;
    };
    if net.placed || !net.present || player.island.is_none() {
        return;
    }
    // The first pose goes out this frame, so whoever joins next knows the place.
    (net.placed, net.since) = (true, INTERVAL);
    let mut taken: Vec<Vec3> = (net.players.values())
        .filter_map(|r| r.buffer.newest())
        .map(|p| p.root_metres())
        .collect();
    // Those before this player who still load their avatar have no pose yet: the places they will get.
    let waiting = net.players.iter().filter(|(_, r)| r.buffer.newest().is_none());
    for (&other, _) in waiting.take_while(|(p, _)| **p < you) {
        taken.extend(spawn::place(&world, start.0, other, &taken, 1.0).map(|(pos, _)| pos));
    }
    if let Some((pos, yaw)) = spawn::place(&world, start.0, you, &taken, player.scale) {
        net.moved = Some(sub(pos, player.pos));
        player.stand(pos, yaw);
        // The headset's first step carries the body under a head somewhere in the room; the place is there already.
        input.step = [0.0; 3];
    }
}

/// The system of `NetworkApply`: applies every event waiting, then, once in its place and every [`INTERVAL`], hands the
/// player island's pose to the network thread. Never waits: a full queue drops the pose.
pub(crate) fn network_system(
    dt: Res<Dt>,
    mut net: ResMut<Network>,
    (player, input, face): (Res<Player>, Res<Input>, Option<Res<FaceTracking>>),
    hearing: Option<ResMut<Hearing>>,
    islands: Query<(&Island, &Shows)>,
) {
    net.receive();
    let renumbered = std::mem::take(&mut net.renumbered);
    if let Some(mut hearing) = hearing {
        if renumbered {
            hearing.renumber();
        }
        (net.named.drain(..)).for_each(|(player, who)| hearing.meet(player, who));
    }
    if !net.placed || !matches!(net.status, Status::Joined(_)) {
        return;
    }
    net.since += dt.0;
    if net.since < INTERVAL {
        return;
    }
    // At most one pose per frame; a long frame does not make a burst.
    net.since = (net.since - INTERVAL).min(INTERVAL);
    let Some((island, shows)) = player.island.and_then(|e| islands.get(e).ok()) else {
        return;
    };
    let own = shows.0.avatar.avatar().map_or(0.0, |a| a.viewpoint[1]);
    let eyes = face.and_then(|f| f.eyes);
    if net.link.send(pose::of(island, &player, &input, eyes, own)) {
        net.sent += 1;
    }
}
