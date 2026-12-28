//! Where a player who joins an instance starts (ADR 0167), and where one who fell off the world comes back (ADR 0182): on
//! rings around the world's spawn or else its origin (ADR 0289), facing the middle, on free ground and clear of the
//! others.

use std::f32::consts::{PI, TAU};

use bevy_ecs::prelude::*;
use civbb_core::math::{add, length, scale as times, sub};
use civbb_format::Document;
use civbb_format::math::Vec3;
use civbb_protocol::PlayerId;

use crate::controller::{Body, HEIGHT, WorldMesh};
use crate::net::{Network, Status};
use crate::player::Player;
use crate::station::{rest_poses, yaw_of};

/// A place is at least this far, in metres, from everyone else (times the player's scale above 1).
pub const CLEAR: f32 = 1.0;
/// Metres between two places on a ring and between rings.
const APART: f32 = 1.2;
/// Radius of the innermost ring in metres: ten places.
const INNER: f32 = 2.0;
/// Rings: the outermost has a radius of 11.6 m.
const RINGS: usize = 9;
/// A player this far, in metres, below the world's lowest point comes back (ADR 0182). Falling that far takes 2 s, after
/// which the node allows the next teleport (ADR 0146), and anyone else's buffer steps over the way back (ADR 0148).
pub const FALL: f32 = 20.0;

/// The world's spawn (ADR 0289): the point on the ground that the rings go around, and the yaw of who starts there.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Start(pub Option<(Vec3, f32)>);

impl Start {
    /// The spawn of the world `document`, as its node is at rest.
    pub fn of(document: &Document) -> Self {
        let spawn = document.world().and_then(|w| w.spawn);
        let pose = spawn.and_then(|n| rest_poses(document).get(n as usize).copied());
        // Scales down a long chain of nodes can leave the numbers.
        let finite = |(pos, yaw): &(Vec3, f32)| pos.iter().chain([yaw]).all(|v| v.is_finite());
        Self(pose.map(|p| (p.pos, yaw_of(p))).filter(finite))
    }

    /// A new player: standing at the spawn, if there is one.
    pub(crate) fn player(self) -> Player {
        let mut player = Player::default();
        if let Some((pos, yaw)) = self.0 {
            player.stand(pos, yaw);
        }
        player
    }
}

/// The place, feet and yaw, for player `you` at `scale` where others stand at `taken`: on the innermost ring around
/// `start` with one free, the search around a ring starting by the player's id, so that players who join together and
/// don't know of each other yet differ. With a `start`, a place with something between it and the start is none, and
/// where there is no free place it is the start itself. Without one the rings are around the origin, and `None` where
/// there is no place, in a world without free ground there.
pub fn place(
    world: &WorldMesh,
    start: Option<(Vec3, f32)>,
    you: PlayerId,
    taken: &[Vec3],
    scale: f32,
) -> Option<(Vec3, f32)> {
    let (middle, facing) = start.unwrap_or_default();
    let ringed = (0..RINGS).find_map(|ring| {
        let radius = INNER + APART * ring as f32;
        let places = (TAU * radius / APART) as usize;
        (0..places).find_map(|k| {
            let yaw = facing + TAU * ((usize::from(you.0) + k) % places) as f32 / places as f32;
            let (s, c) = (yaw + PI).sin_cos();
            let pos = add(middle, [radius * s, 0.0, radius * c]);
            let clear = |other: &Vec3| length(sub(*other, pos)) >= CLEAR * scale.max(1.0);
            if !taken.iter().all(clear) {
                return None;
            }
            let pos = ground(world, pos, scale)?;
            (start.is_none() || in_sight(world, middle, pos)).then_some((pos, yaw))
        })
    });
    ringed.or(start)
}

/// Whether nothing is between 1 m above `from` and 1 m above `to`, so that no wall parts them.
fn in_sight(world: &WorldMesh, from: Vec3, to: Vec3) -> bool {
    let (up, way) = ([0.0, 1.0, 0.0], sub(to, from));
    let far = length(way);
    world.ray(add(from, up), times(way, far.recip()), far).is_none()
}

/// The system of `PosesIn` before the headset's and the player's: whoever is [`FALL`] below the world comes back to a free
/// place ([`place`]), or to the origin in a world without one or a spawn.
pub(crate) fn return_system(
    world: Res<WorldMesh>,
    start: Res<Start>,
    net: Option<Res<Network>>,
    mut player: ResMut<Player>,
) {
    // The lowest point is at 0 at most, so nobody else needs to know it.
    if player.pos[1] > -FALL || player.pos[1] > world.lowest() - FALL {
        return;
    }
    let (mut you, mut taken) = (PlayerId(0), Vec::new());
    if let Some(net) = net {
        if let Status::Joined(id) = net.status {
            you = id;
        }
        let others = net.players.values().filter_map(|r| r.buffer.newest());
        taken.extend(others.map(|p| p.root_metres()));
    }
    let (pos, yaw) = place(&world, start.0, you, &taken, player.scale).unwrap_or_default();
    player.stand(pos, yaw);
}

/// Where a body standing up at `pos` rests, if it fits there and has ground under it.
fn ground(world: &WorldMesh, pos: Vec3, scale: f32) -> Option<Vec3> {
    let mut body = Body {
        pos,
        vertical: 0.0,
        grounded: true,
        height: HEIGHT,
        scale,
        ..Body::default()
    };
    if !world.fits(pos, HEIGHT, scale) {
        return None;
    }
    body.step(world, [0.0; 3], false, 1.0 / 60.0);
    body.grounded.then_some(body.pos)
}
