//! Where a player who joins an instance starts (ADR 0167), and where one who fell off the world comes back (ADR 0182): on
//! rings around the world's origin, facing the middle, on free ground and clear of the others, until worlds carry spawn
//! points (Phase 2).

use std::f32::consts::{PI, TAU};

use bevy_ecs::prelude::*;
use civbb_core::math::{length, sub};
use civbb_format::math::Vec3;
use civbb_protocol::PlayerId;

use crate::controller::{Body, HEIGHT, WorldMesh};
use crate::net::{Network, Status};
use crate::player::Player;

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

/// The place, feet and yaw, for player `you` at `scale` where others stand at `taken`: on the innermost ring with one
/// free, the search around a ring starting by the player's id, so that players who join together and don't know of each
/// other yet differ. `None` where there is none, in a world without free ground around its origin.
pub fn place(world: &WorldMesh, you: PlayerId, taken: &[Vec3], scale: f32) -> Option<(Vec3, f32)> {
    (0..RINGS).find_map(|ring| {
        let radius = INNER + APART * ring as f32;
        let places = (TAU * radius / APART) as usize;
        (0..places).find_map(|k| {
            let yaw = TAU * ((usize::from(you.0) + k) % places) as f32 / places as f32;
            let (s, c) = (yaw + PI).sin_cos();
            let pos = [radius * s, 0.0, radius * c];
            let clear = |other: &Vec3| length(sub(*other, pos)) >= CLEAR * scale.max(1.0);
            if !taken.iter().all(clear) {
                return None;
            }
            Some((ground(world, pos, scale)?, yaw))
        })
    })
}

/// The system of `PosesIn` before the headset's and the player's: whoever is [`FALL`] below the world comes back to a free
/// place, or to the origin in a world without one.
pub(crate) fn return_system(world: Res<WorldMesh>, net: Option<Res<Network>>, mut player: ResMut<Player>) {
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
    let (pos, yaw) = place(&world, you, &taken, player.scale).unwrap_or_default();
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
    };
    if !world.fits(pos, HEIGHT, scale) {
        return None;
    }
    body.step(world, [0.0; 3], false, 1.0 / 60.0);
    body.grounded.then_some(body.pos)
}
