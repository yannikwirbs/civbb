//! The client's network side (design doc §12, ADR 0140): the [`Network`] resource, which holds the network thread's
//! [`Link`], and the system of [`civbb_core::schedule::Step::NetworkApply`] that applies what arrived and hands the
//! player's pose to the thread at 30 Hz.

pub mod buffer;
pub mod clock;
pub mod link;
pub mod pose;
pub mod remote;

use std::collections::BTreeMap;

use bevy_ecs::prelude::*;
use civbb_core::math::sub;
use civbb_core::schedule::Dt;
use civbb_format::math::Vec3;
use civbb_protocol::{AvatarId, PlayerId};

pub use buffer::Buffer;
pub use link::{Connect, Event, Line, Link};

use crate::controller::WorldMesh;
use crate::face::FaceTracking;
use crate::frame::Shows;
use crate::island::Island;
use crate::player::{Input, Player};
use crate::spawn;

/// Seconds between the player's poses: 30 Hz (design doc §12 State sync).
pub const INTERVAL: f32 = 1.0 / 30.0;

/// Where the connection is.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Connecting, saying hello and joining.
    Joining,
    /// In the instance as this player.
    Joined(PlayerId),
    /// Over, and why; the local player keeps running.
    Ended(String),
}

/// Another player in the instance, as the network brought it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Remote {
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
    /// Poses handed to the network thread.
    pub sent: u64,
    /// How far the player was moved to its place in the instance, for a camera that does not follow it; whoever moves
    /// one takes it.
    pub moved: Option<Vec3>,
    /// Everyone who was there at the join is in `players`.
    present: bool,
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
            sent: 0,
            moved: None,
            present: false,
            placed: false,
            since: 0.0,
        }
    }

    /// One line for the viewer's title.
    pub fn summary(&self) -> String {
        match &self.status {
            Status::Joining => "joining".into(),
            Status::Joined(you) => format!("player {} of {}", you.0, self.players.len() + 1),
            Status::Ended(why) => format!("disconnected: {why}"),
        }
    }

    /// The server clock now, as the network thread estimates it, in microseconds (ADR 0148).
    pub fn server_time(&self) -> i64 {
        self.link.server_time()
    }

    /// Names the avatar the local player wears; the network thread sends it once joined and on every change.
    pub fn set_avatar(&self, avatar: AvatarId) {
        self.link.set_avatar(avatar);
    }

    /// Applies every event waiting. Each frame does; while none runs somebody else must, or the queue fills up and the
    /// network thread waits for room, with everyone's voices.
    pub fn receive(&mut self) {
        while let Some(event) = self.link.poll() {
            self.apply(event);
        }
    }

    fn apply(&mut self, event: Event) {
        match event {
            Event::Joined { you } => {
                eprintln!("civbb-client: network: joined as player {}", you.0);
                self.status = Status::Joined(you);
            }
            Event::Present => self.present = true,
            Event::PlayerJoined { player, avatar } => {
                let remote = Remote {
                    avatar,
                    ..Remote::default()
                };
                self.players.insert(player, remote);
            }
            Event::Avatar { player, avatar } => {
                if let Some(remote) = self.players.get_mut(&player) {
                    remote.avatar = Some(avatar);
                }
            }
            Event::PlayerLeft(p) => {
                self.players.remove(&p);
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
            Event::Ended(why) => {
                eprintln!("civbb-client: network: {why}");
                self.status = Status::Ended(why);
                self.players.clear();
            }
        }
    }
}

/// The system of `PosesIn` between the headset's and the player's: once the player has joined, everyone there is known
/// and its island is shown, moves it to its place in the instance ([`spawn::place`]), wherever it went before.
pub(crate) fn place_system(
    mut net: ResMut<Network>,
    mut player: ResMut<Player>,
    mut input: ResMut<Input>,
    world: Res<WorldMesh>,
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
        taken.extend(spawn::place(&world, other, &taken, 1.0).map(|(pos, _)| pos));
    }
    if let Some((pos, yaw)) = spawn::place(&world, you, &taken, player.scale) {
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
    islands: Query<(&Island, &Shows)>,
) {
    net.receive();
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
