//! What a hand's ray means in a headset (ADR 0331): what it meets, else what it passes closely and sees, kept for a
//! moment after it is lost.

use bevy_ecs::prelude::*;
use civbb_core::math::{add, length, scale, sub, transform_point};
use civbb_format::Document;
use civbb_format::math::{Mat4, Vec3};

use crate::controller::WorldMesh;
use crate::island::{Island, within};
use crate::press::{around, object};
use crate::scripts::Scripts;

/// How far beside a ray, in radians, a thing is still meant.
const BESIDE: f32 = 8.0 * std::f32::consts::PI / 180.0;
/// Seconds a thing stays meant after the ray has lost it.
const KEPT: f32 = 0.3;
/// Sight rays one search casts at most, for the nearest first: each goes over all the world's still triangles.
const SIGHTS: usize = 4;
/// What hides may be this near to what it hides, in metres: things lie on tables.
const BEFORE: f32 = 0.02;

/// What a ray is to mean.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// What can be pressed, for a trigger.
    Press,
    /// A pickup, for a closing hand.
    Take,
}

/// What one hand has meant last, and for how many seconds its ray hasn't found it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Kept(Option<(u32, f32)>);

/// The box of each rigid mesh of the world, in its node's space.
#[derive(Resource)]
pub(crate) struct Boxes(Vec<(u32, [Vec3; 2])>);

impl Boxes {
    pub(crate) fn of(world: &Document) -> Self {
        let rigid = world.meshes.iter().filter(|m| m.skin.is_none());
        Self(rigid.map(|m| (m.node, around(m.positions.iter().copied()))).collect())
    }
}

/// The world as a ray meets it in this frame.
pub(crate) struct Aim<'a> {
    pub(crate) world: &'a WorldMesh,
    pub(crate) island: &'a Island,
    pub(crate) scripts: &'a Scripts,
    pub(crate) document: &'a Document,
    pub(crate) boxes: &'a Boxes,
    pub(crate) reach: f32,
    pub(crate) dt: f32,
}

impl Aim<'_> {
    /// The object of this kind that the mesh of `node` belongs to.
    fn object(&self, node: u32, kind: Kind) -> Option<u32> {
        match kind {
            Kind::Press => object(self.scripts, self.document, node),
            Kind::Take => self.scripts.meant(node),
        }
    }

    /// The first mesh on the ray: how far and its node. What a hand holds is not in the way.
    fn first(&self, (from, along): (Vec3, Vec3)) -> Option<(f32, u32)> {
        self.world.hit(from, along, self.reach, |n| self.scripts.in_hand(n))
    }

    /// The object the ray itself meets, and where.
    pub(crate) fn met(&self, ray: (Vec3, Vec3), kind: Kind) -> Option<(u32, Vec3)> {
        let (far, node) = self.first(ray)?;
        Some((self.object(node, kind)?, add(ray.0, scale(ray.1, far))))
    }

    /// The object a hand with this ray means, the point of it, and whether the ray itself meets it; `kept` is the
    /// hand's own.
    pub(crate) fn meant(&self, ray: (Vec3, Vec3), kind: Kind, kept: &mut Kept) -> Option<(u32, Vec3, bool)> {
        let last = std::mem::take(kept).0.map(|(o, age)| (o, age + self.dt));
        if let Some((far, node)) = self.first(ray) {
            if let Some(object) = self.object(node, kind) {
                kept.0 = Some((object, 0.0));
                return Some((object, add(ray.0, scale(ray.1, far)), true));
            }
            let other = match kind {
                Kind::Press => Kind::Take,
                Kind::Take => Kind::Press,
            };
            if self.object(node, other).is_some() {
                return None;
            }
        }
        let found = self.beside(ray, kind, None);
        let passed = |(object, point)| (object, point, false);
        if let Some((last, age)) = last
            && age <= KEPT
            && found.is_none_or(|(object, _)| object != last)
            && let Some(still) = self.beside(ray, kind, Some(last))
        {
            kept.0 = Some((last, age));
            return Some(passed(still));
        }
        kept.0 = found.map(|(object, _)| (object, 0.0));
        found.map(passed)
    }

    /// The object nearest the ray by angle that is in sight, [`BESIDE`] at most; or `only` that one, at any angle.
    fn beside(&self, (from, along): (Vec3, Vec3), kind: Kind, only: Option<u32>) -> Option<(u32, Vec3)> {
        let mut near = Vec::new();
        for &(node, bounds) in &self.boxes.0 {
            let scripts = self.scripts;
            let met = match scripts.loose(node) {
                true => scripts.solid(node),
                false => scripts.blocks(node),
            };
            if !self.island.active()[node as usize] || !met || scripts.in_hand(node) {
                continue;
            }
            let Some(object) = self.object(node, kind).filter(|&o| only.is_none_or(|x| x == o)) else {
                continue;
            };
            let place = self.island.matrix(node);
            if only.is_none() && far_off(&place, bounds, (from, along), self.reach) {
                continue;
            }
            let found = nearest(&place, bounds, (from, along), self.reach);
            if let Some((angle, point)) = found.filter(|f| only.is_some() || f.0 <= BESIDE) {
                near.push((angle, object, point, place, bounds));
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut rays = SIGHTS;
        for (_, object, point, place, bounds) in near {
            // The nearest point of a thing sunk into a wall may be the one inside it: then the side towards the hand.
            let front = facing(&place, bounds, from, point).filter(|&f| {
                let to = sub(f, from);
                length(sub(f, point)) > 1e-3
                    && length(to) <= self.reach
                    && (only.is_some() || angle(to, along) <= BESIDE)
            });
            for point in [Some(point), front].into_iter().flatten() {
                rays = rays.checked_sub(1)?;
                if self.sees(from, point, object, kind) {
                    return Some((object, point));
                }
            }
        }
        None
    }

    /// Whether nothing but the object itself is on the way to `point` of it.
    fn sees(&self, from: Vec3, point: Vec3, object: u32, kind: Kind) -> bool {
        let to = sub(point, from);
        let far = length(to);
        let hidden = self.world.hit(from, scale(to, 1.0 / far), far - BEFORE, |n| {
            self.scripts.in_hand(n) || self.object(n, kind) == Some(object)
        });
        hidden.is_none()
    }
}

/// `point` of the box, moved to its side towards `from` along each of the node's axes on which `from` is outside it.
fn facing(place: &Mat4, [lo, hi]: [Vec3; 2], from: Vec3, point: Vec3) -> Option<Vec3> {
    let (from, point) = (within(place, from)?, within(place, point)?);
    let side = std::array::from_fn(|k| match from[k] {
        x if x < lo[k] => lo[k],
        x if x > hi[k] => hi[k],
        _ => point[k],
    });
    Some(transform_point(place, side))
}

/// The angle between the unit vector `along` and `to`.
fn angle(to: Vec3, along: Vec3) -> f32 {
    let ahead = dot(to, along);
    length(sub(to, scale(along, ahead))).atan2(ahead)
}

/// The lengths of the matrix' three columns.
fn stretch(m: &Mat4) -> Vec3 {
    [0, 4, 8].map(|i| length([m[i], m[i + 1], m[i + 2]]))
}

/// Whether the sphere around the box is clearly more than [`BESIDE`] beside the ray, or out of reach.
fn far_off(place: &Mat4, [lo, hi]: [Vec3; 2], (from, along): (Vec3, Vec3), reach: f32) -> bool {
    let middle = transform_point(place, scale(add(lo, hi), 0.5));
    let stretch = stretch(place);
    // No less than the radius, however the node's parents have bent the box.
    let radius: f32 = (0..3).map(|k| 0.5 * (hi[k] - lo[k]) * stretch[k]).sum();
    let to = sub(middle, from);
    let away = length(to);
    if away <= radius {
        return false;
    }
    let off = (dot(to, along) / away).clamp(-1.0, 1.0).acos();
    away - radius > reach || off - (radius / away).asin() > BESIDE
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The point of the box `lo` to `hi` of a node at `place` that is nearest the ray up to `reach`, and the angle between
/// the ray and the way there. `None` for a hand inside the box, a point out of reach and what is not finite.
fn nearest(place: &Mat4, [lo, hi]: [Vec3; 2], (from, along): (Vec3, Vec3), reach: f32) -> Option<(f32, Vec3)> {
    // In the node's space, stretched back so that distances are the world's.
    let stretch = stretch(place);
    let stretched = |p: Vec3| std::array::from_fn::<f32, 3, _>(|k| p[k] * stretch[k]);
    let start = stretched(within(place, from)?);
    let way = sub(stretched(within(place, add(from, along))?), start);
    let (lo, hi) = (stretched(lo), stretched(hi));
    let clamped = |p: Vec3| std::array::from_fn::<f32, 3, _>(|k| p[k].max(lo[k]).min(hi[k]));
    if clamped(start) == start {
        return None;
    }
    // The distance to a box has one lowest place along a ray: where its slope stops being negative.
    let (mut near, mut far) = (0.0, reach);
    for _ in 0..24 {
        let t = 0.5 * (near + far);
        let p = add(start, scale(way, t));
        if dot(sub(p, clamped(p)), way) < 0.0 {
            near = t;
        } else {
            far = t;
        }
    }
    let q = clamped(add(start, scale(way, far)));
    let point = transform_point(place, std::array::from_fn(|k| q[k] / stretch[k]));
    let to = sub(point, from);
    let (away, angle) = (length(to), angle(to, along));
    (angle.is_finite() && away > 0.0 && away <= reach).then_some((angle, point))
}

#[cfg(test)]
mod tests {
    use civbb_core::math::Pose;

    use super::*;

    #[test]
    fn the_nearest_point_of_a_stretched_box() {
        let turn = [0.18, 0.34, -0.09, 0.92];
        let long = turn.iter().map(|x: &f32| x * x).sum::<f32>().sqrt();
        let pose = Pose {
            pos: [0.3, 1.1, 1.4],
            rot: turn.map(|x| x / long),
            scale: 1.0,
        };
        let mut place = pose.matrix();
        for (column, s) in place.as_chunks_mut::<4>().0.iter_mut().zip([0.2, 0.05, 1.0]) {
            column[..3].iter_mut().for_each(|x| *x *= s);
        }
        let bounds = [[-0.5; 3], [0.5; 3]];
        // Points of the six sides.
        const N: usize = 400;
        let mut surface = Vec::new();
        for side in 0..6 {
            let (axis, end) = (side / 2, if side % 2 == 0 { -0.5 } else { 0.5 });
            for i in 0..=N {
                for j in 0..=N {
                    let mut p = [end; 3];
                    p[(axis + 1) % 3] = i as f32 / N as f32 - 0.5;
                    p[(axis + 2) % 3] = j as f32 / N as f32 - 0.5;
                    surface.push(transform_point(&place, p));
                }
            }
        }
        let from = [0.0, 1.2, -0.3];
        let toward = |to: Vec3| {
            let along = sub(to, from);
            (from, scale(along, 1.0 / length(along)))
        };
        let corners = [[1.5, 0.5, 0.4], [-1.5, 0.2, 0.1], [0.3, -4.0, -0.4], [3.0, 0.4, 0.2]];
        for aim in corners.map(|c| transform_point(&place, c)) {
            let (from, along) = toward(aim);
            let gap = |p: Vec3| {
                let to = sub(p, from);
                length(sub(to, scale(along, dot(to, along).max(0.0))))
            };
            let (best, point) = (surface.iter())
                .map(|&p| (gap(p), p))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .expect("points");
            let to = sub(point, from);
            let angle = best.atan2(dot(to, along));
            let (found, at) = nearest(&place, bounds, (from, along), 3.0).expect("a point");
            assert!(angle > 0.01, "beside it: {aim:?}");
            assert!((gap(at) - best).abs() < 1e-3, "{aim:?}: {} {best}", gap(at));
            assert!((found - angle).abs().to_degrees() < 0.2, "{aim:?}: {found} {angle}");
            assert!(length(sub(at, point)) < 0.01, "{aim:?}: {at:?} {point:?}");
        }
        let through = toward(transform_point(&place, [0.2, 0.1, 0.0]));
        let (angle, _) = nearest(&place, bounds, through, 3.0).expect("met");
        assert!(angle < 1e-3, "{angle}");
        let inside = (pose.pos, [0.0, 0.0, 1.0]);
        assert!(nearest(&place, bounds, inside, 3.0).is_none());
    }
}
