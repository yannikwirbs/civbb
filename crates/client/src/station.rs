//! Stations (design doc §7, ADRs 0114, 0271, 0307): seats in the world that the player uses, sits in and leaves,
//! where their nodes are.

use std::f32::consts::{PI, TAU};

use bevy_ecs::prelude::*;
use civbb_anim::defaults::Sitting;
use civbb_core::math::{Pose, add, length, mul, rotate, sub, world_poses};
use civbb_core::schedule::Dt;
use civbb_format::Document;
use civbb_format::math::{Quat, Transform, Vec3};
use civbb_protocol::PlayerId;

use crate::extract::Camera;
use crate::frame::Shows;
use crate::island::Island;
use crate::net::remote::RemotePlayer;
use crate::net::{Network, Status};
use crate::player::{self, Player};
use crate::scripts::Scripts;
use crate::tracking::Trackers;
use crate::vr::{self, Vr};

/// How far the use key reaches a seat, in metres, at scale 1 and below; it grows with a bigger avatar (ADR 0307).
pub const REACH: f32 = 1.5;
/// How far the hip joint sits above a seat's surface, of the hips' height at rest: thigh and pelvis.
pub const PAD: f32 = 0.1;
/// Somebody in a station this near a seat on the ground, in metres, is in that seat.
const TAKEN: f32 = 0.3;
/// For this many seconds after sitting down, the player with the higher number of two in one seat gets up (ADR 0307).
const CLASH: f32 = 2.0;
/// A seat this far, in metres, from where it was at sitting down has moved: others are shown late, so who passes
/// through it is not in it.
const MOVED: f32 = 0.05;

/// A seat: where it is and faces, where the player gets off, and whether the avatar sits.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Station {
    /// A point on the seat's surface in the world; where the avatar doesn't sit, its origin goes there.
    pub seat: Vec3,
    /// Facing in radians about +Y; 0 faces +Z.
    pub yaw: f32,
    /// Where the player stands after leaving.
    pub exit: Vec3,
    /// The avatar sits (`Seated`, the default sit pose); else it keeps its locomotion pose.
    pub seated: bool,
}

/// The nodes of a [`Station`] of the world, and whether its seat is on.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Nodes {
    seat: u32,
    exit: u32,
    on: bool,
}

impl Nodes {
    /// Neither the seat's node nor one above it is switched off.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// The station at these nodes as `local` has them; `yaw` stays where the seat's +Z is nearly upright.
    fn station(
        self,
        seated: bool,
        yaw: Option<f32>,
        local: impl Fn(u32) -> Option<(Transform, bool, Option<u32>)>,
    ) -> (Station, Nodes) {
        let (seat, rot, on) = placed(self.seat, &local);
        let ahead = rotate(rot, [0.0, 0.0, 1.0]);
        let level = ahead[0].hypot(ahead[2]) >= 1e-3;
        let station = Station {
            seat,
            yaw: yaw.filter(|_| !level).unwrap_or_else(|| ahead[0].atan2(ahead[2])),
            exit: placed(self.exit, &local).0,
            seated,
        };
        (station, Nodes { on, ..self })
    }
}

/// Where `node` is, how it is turned, and whether it and all above it are on. `local` says of a node its transform,
/// its own switch and its parent. Exact below uneven scales, where a [`Pose`] is not.
fn placed(node: u32, local: impl Fn(u32) -> Option<(Transform, bool, Option<u32>)>) -> (Vec3, Quat, bool) {
    let (mut pos, mut rot, mut on, mut next) = ([0.0; 3], Pose::IDENTITY.rot, true, Some(node));
    while let Some((t, own, parent)) = next.and_then(&local) {
        let scaled = [t.scale[0] * pos[0], t.scale[1] * pos[1], t.scale[2] * pos[2]];
        pos = add(t.translation, rotate(t.rotation, scaled));
        (rot, on, next) = (mul(t.rotation, rot), on && own, parent);
    }
    (pos, rot, on)
}

/// The poses of `document`'s nodes at rest.
pub(crate) fn rest_poses(document: &Document) -> Vec<Pose> {
    let nodes = &document.hierarchy.nodes;
    let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
    let locals: Vec<_> = nodes.iter().map(|n| n.rest).collect();
    world_poses(&parents, Pose::IDENTITY, &locals)
}

/// Where the +Z of `pose` points on the ground: radians about +Y.
pub(crate) fn yaw_of(pose: Pose) -> f32 {
    let ahead = rotate(pose.rot, [0.0, 0.0, 1.0]);
    ahead[0].atan2(ahead[2])
}

impl Station {
    /// The stations of the world `document`, as its nodes are at rest.
    pub fn all(document: &Document) -> Vec<Station> {
        Self::with_nodes(document).into_iter().map(|(s, _)| s).collect()
    }

    /// [`Station::all`], each with its nodes.
    pub(crate) fn with_nodes(document: &Document) -> Vec<(Station, Nodes)> {
        let Some(world) = document.world() else {
            return Vec::new();
        };
        let local = |n: u32| {
            let node = document.hierarchy.nodes.get(n as usize)?;
            Some((node.rest, node.active, node.parent))
        };
        let station = |s: &civbb_format::world::Station| {
            let nodes = Nodes {
                seat: s.seat,
                exit: s.exit,
                on: true,
            };
            nodes.station(s.seated, None, local)
        };
        let stations = world.stations.iter().map(station);
        stations.filter(|(s, _)| s.finite()).collect()
    }

    /// Scales down a long chain of nodes can leave the numbers.
    fn finite(&self) -> bool {
        self.seat
            .iter()
            .chain(&self.exit)
            .chain([&self.yaw])
            .all(|v| v.is_finite())
    }

    /// Where the origin of an avatar at `scale` goes: below the seat by as much as brings its hips just above it.
    pub fn origin(&self, sitting: Option<Sitting>, scale: f32) -> Vec3 {
        let [x, y, z] = self.seat;
        let down = sitting
            .filter(|_| self.seated)
            .map_or(0.0, |s| s.hips - PAD * s.rest_hips);
        [x, y - down * scale, z]
    }

    /// Whether somebody in a station, whose origin is at `pos`, is in this one. Only on the ground: how high the
    /// origin is depends on their avatar.
    pub fn taken_by(&self, pos: Vec3) -> bool {
        length(sub([pos[0], 0.0, pos[2]], [self.seat[0], 0.0, self.seat[2]])) <= TAKEN
    }
}

/// The station whose seat is nearest to `pos` and within `reach`, if any.
pub fn nearest<'a>(stations: impl IntoIterator<Item = &'a Station>, pos: Vec3, reach: f32) -> Option<Station> {
    stations
        .into_iter()
        .map(|s| (length(sub(s.seat, pos)), s))
        .filter(|(d, _)| *d <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, s)| *s)
}

/// The system of [`civbb_core::schedule::Step::CommandApply`] in a world with scripts: puts each station where its
/// nodes are, and who sits in it with it, in the frame that the nodes are drawn there.
pub(crate) fn follow_system(
    scripts: Res<Scripts>,
    mut stations: Query<(&mut Station, &mut Nodes)>,
    mut islands: Query<(&mut Island, Option<&Shows>)>,
    player: Option<ResMut<Player>>,
    camera: Option<ResMut<Camera>>,
    (vr, trackers): (Option<Res<Vr>>, Option<Res<Trackers>>),
) {
    let Ok((world, _)) = islands.get(scripts.island()) else {
        return;
    };
    let mut player = player;
    // What the player sits in before and after, once one of the stations was it.
    let mut ridden = None;
    for (mut station, mut nodes) in &mut stations {
        let (new, mut at) = nodes.station(station.seated, Some(station.yaw), |n| world.put(n));
        // A seat in the own hand is as good as switched off: who sat on it would be carried along by their own hand.
        at.on &= !scripts.in_hand(at.seat);
        if !new.finite() || (new, at) == (*station, *nodes) {
            continue;
        }
        if ridden.is_none() && player.as_ref().is_some_and(|p| p.station == Some(*station)) {
            ridden = Some((*station, new, at.on));
        }
        (*station, *nodes) = (new, at);
    }
    let (Some(player), Some((old, new, on))) = (player.as_mut(), ridden) else {
        return;
    };
    let mut island = player.island.and_then(|e| islands.get_mut(e).ok());
    player.station = Some(new);
    // The short way round, so that the view's yaw does not gather whole turns.
    player.yaw += (new.yaw - old.yaw + PI).rem_euclid(TAU) - PI;
    let sitting = island.as_ref().and_then(|(i, _)| i.model().sitting());
    player.pos = new.origin(sitting, player.scale);
    if !on {
        let yaw = player.yaw + player.aside;
        player.stand(new.exit, yaw);
    }
    let mut camera = camera;
    let shows = island.as_ref().and_then(|(_, shows)| *shows);
    if let (Some(camera), Some(vr), Some(trackers)) = (camera.as_mut(), vr, trackers) {
        vr::set_stage(camera, player, &vr, &trackers, shows);
    }
    if let Some((island, shows)) = island.as_mut() {
        let viewpoint = shows.and_then(|s| s.0.avatar.avatar().map(|a| a.viewpoint));
        player::place(player, island, camera.as_deref_mut(), viewpoint.unwrap_or([0.0; 3]));
    }
}

/// Whether the player, `you`, in `station` for `seconds`, whose seat was at `then` when they sat down, gets up for one
/// of `others`: their number, whether they are in a station, and where their origin is.
fn yields(
    station: &Station,
    then: Vec3,
    seconds: f32,
    you: PlayerId,
    others: impl IntoIterator<Item = (PlayerId, bool, Vec3)>,
) -> bool {
    seconds <= CLASH
        && length(sub(station.seat, then)) <= MOVED
        && (others.into_iter()).any(|(player, seated, pos)| player < you && seated && station.taken_by(pos))
}

/// The system of [`civbb_core::schedule::Step::PosesIn`] that lets one of two who sat down in one seat at once get up
/// (ADR 0307): the one with the higher number, which both see the same without a word from the node.
pub(crate) fn clash_system(
    dt: Res<Dt>,
    network: Option<Res<Network>>,
    mut player: ResMut<Player>,
    others: Query<(&Island, &RemotePlayer)>,
    // Where the seat was at sitting down, and the seconds since.
    mut since: Local<Option<(Vec3, f32)>>,
) {
    let Some(station) = player.station else {
        *since = None;
        return;
    };
    let (then, seconds) = since.get_or_insert((station.seat, 0.0));
    *seconds += dt.0;
    let Some(Status::Joined(you)) = network.as_deref().map(|n| &n.status) else {
        return;
    };
    let others = (others.iter()).map(|(island, other)| (other.player, island.in_station(), island.origin.pos));
    if yields(&station, *then, *seconds, *you, others) {
        let yaw = player.yaw + player.aside;
        player.stand(station.exit, yaw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worlds_stations_are_where_its_nodes_put_them() {
        use civbb_format::Role;
        use civbb_format::hierarchy::{Hierarchy, Node};
        use civbb_format::math::Transform;
        use civbb_format::world::{Station as Declared, World};

        let node = |parent, translation, degrees| Node {
            name: "node".into(),
            parent,
            rest: Transform {
                translation,
                rotation: civbb_core::math::euler_to_quat([0.0, degrees, 0.0]),
                scale: [1.0; 3],
            },
            active: true,
        };
        let document = Document {
            hierarchy: Hierarchy {
                nodes: vec![
                    node(None, [0.0; 3], 0.0),
                    // Moved, and turned a quarter to the left: its +X is the world's -Z, its +Z the world's +X.
                    node(Some(0), [2.0, 1.0, 3.0], 90.0),
                    node(Some(1), [1.0, 0.5, 0.0], 0.0),
                    node(Some(1), [0.0, -1.0, 2.0], 0.0),
                ],
            },
            role: Role::World(World {
                stations: vec![Declared {
                    seat: 2,
                    exit: 3,
                    seated: true,
                }],
                ..World::default()
            }),
            ..Document::default()
        };
        let [station] = Station::all(&document)[..] else {
            panic!("one station");
        };
        let close = |a: Vec3, b: Vec3| length(sub(a, b)) < 1e-5;
        assert!(close(station.seat, [2.0, 1.5, 2.0]), "{station:?}");
        assert!(close(station.exit, [4.0, 0.0, 3.0]), "{station:?}");
        assert!((station.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5, "{station:?}");
        assert!(station.seated);
        assert!(Station::all(&Document::default()).is_empty());
    }

    #[test]
    fn a_seat_below_an_unevenly_scaled_node_is_where_it_is_drawn() {
        let transform = |translation, degrees, scale| Transform {
            translation,
            rotation: civbb_core::math::euler_to_quat(degrees),
            scale,
        };
        let parents = [None, Some(0), Some(1)];
        let locals = [
            transform([1.0, 2.0, 3.0], [0.0, 30.0, 0.0], [1.0; 3]),
            transform([0.5, 0.0, 0.0], [20.0, 40.0, 10.0], [2.0, 0.1, 1.0]),
            transform([0.3, 4.0, 0.7], [0.0, 50.0, 0.0], [1.0; 3]),
        ];
        let local = |n: u32| Some((locals[n as usize], n != 1, parents[n as usize]));
        let (pos, _, on) = placed(2, local);
        let drawn = civbb_core::math::world_matrices(&parents, Pose::IDENTITY, &locals);
        let want = civbb_core::math::transform_point(&drawn[2], [0.0; 3]);
        assert!(length(sub(pos, want)) < 1e-5, "{pos:?} {want:?}");
        assert!(!on && placed(0, local).2, "off below what is off");
    }

    #[test]
    fn the_higher_number_of_two_who_sat_down_at_once_yields() {
        let station = Station {
            seat: [1.0, 0.5, 2.0],
            yaw: 0.0,
            exit: [0.0; 3],
            seated: true,
        };
        let (you, seat) = (PlayerId(5), station.seat);
        let beside = [1.5, 0.0, 2.0];
        let there = [1.0, 0.0, 2.0];
        let gets_up = |then, seconds, other| yields(&station, then, seconds, you, [other]);
        assert!(gets_up(seat, 0.1, (PlayerId(2), true, there)));
        assert!(!gets_up(seat, 0.1, (PlayerId(7), true, there)), "a higher number");
        assert!(!gets_up(seat, 0.1, (PlayerId(2), false, there)), "stands there");
        assert!(!gets_up(seat, 0.1, (PlayerId(2), true, beside)), "beside it");
        assert!(!gets_up(seat, CLASH + 0.1, (PlayerId(2), true, there)), "sat long ago");
        assert!(
            !gets_up([1.0, 0.5, 1.9], 0.1, (PlayerId(2), true, there)),
            "the seat moved"
        );
    }

    #[test]
    fn the_nearest_seat_within_reach() {
        let at = |x| Station {
            seat: [x, 0.0, 0.0],
            yaw: 0.0,
            exit: [x, 0.0, 1.0],
            seated: true,
        };
        let stations = [at(1.0), at(-0.5), at(3.0)];
        assert_eq!(nearest(&stations, [0.0; 3], REACH), Some(at(-0.5)));
        assert_eq!(nearest(&stations, [5.0, 0.0, 0.0], REACH), None);
    }
}
