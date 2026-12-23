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
use civbb_core::schedule::Dt;
use civbb_protocol::{AvatarId, PlayerId};

pub use buffer::Buffer;
pub use link::{Connect, Event, Line, Link};

use crate::frame::Shows;
use crate::island::Island;
use crate::player::{Input, Player};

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

    fn apply(&mut self, event: Event) {
        match event {
            Event::Joined { you } => {
                eprintln!("civbb-client: network: joined as player {}", you.0);
                self.status = Status::Joined(you);
            }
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

/// The system of `NetworkApply`: applies every event waiting, then, once joined and every [`INTERVAL`], hands the
/// player island's pose to the network thread. Never waits: a full queue drops the pose.
pub(crate) fn network_system(
    dt: Res<Dt>,
    mut net: ResMut<Network>,
    (player, input): (Res<Player>, Res<Input>),
    islands: Query<(&Island, &Shows)>,
) {
    while let Some(event) = net.link.poll() {
        net.apply(event);
    }
    if !matches!(net.status, Status::Joined(_)) {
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
    if net.link.send(pose::of(island, &player, &input, own)) {
        net.sent += 1;
    }
}
