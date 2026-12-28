//! Stations (design doc §7, ADRs 0114, 0271): seats in the world that the player uses, sits in and leaves.

use bevy_ecs::prelude::*;
use civbb_anim::defaults::Sitting;
use civbb_core::math::{Pose, length, rotate, sub, world_poses};
use civbb_format::Document;
use civbb_format::math::Vec3;

/// How far the use key reaches a seat, in metres at scale 1.
pub const REACH: f32 = 1.5;
/// How far the hip joint sits above a seat's surface, of the hips' height at rest: thigh and pelvis.
pub const PAD: f32 = 0.1;
/// Somebody in a station this near a seat on the ground, in metres, is in that seat.
const TAKEN: f32 = 0.3;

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
        let Some(world) = document.world() else {
            return Vec::new();
        };
        let poses = rest_poses(document);
        let station = |s: &civbb_format::world::Station| {
            let seat = poses[s.seat as usize];
            Station {
                seat: seat.pos,
                yaw: yaw_of(seat),
                exit: poses[s.exit as usize].pos,
                seated: s.seated,
            }
        };
        // Scales down a long chain of nodes can leave the numbers.
        let finite = |s: &Station| s.seat.iter().chain(&s.exit).chain([&s.yaw]).all(|v| v.is_finite());
        world.stations.iter().map(station).filter(finite).collect()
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
