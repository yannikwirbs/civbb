//! Hands as capsules in the world: an avatar's global colliders placed for others, and the ones of others that visit
//! its chains, carried from one frame to the next (ADR 0256).

use civbb_format::dynamics::{Collider, Shape};
use civbb_format::math::Vec3;

use civbb_core::math::{Pose, add, length, mul, normalize, rotate, scale, sub, transform_point};

use crate::world::Drawn;

/// A capsule in the world, from `a` to `b` with a radius; a sphere where they are one point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// One end of the core.
    pub a: Vec3,
    /// The other.
    pub b: Vec3,
    /// Radius around the core.
    pub radius: f32,
}

impl Reach {
    /// The corners of the box around it.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        (
            std::array::from_fn(|k| self.a[k].min(self.b[k]) - self.radius),
            std::array::from_fn(|k| self.a[k].max(self.b[k]) + self.radius),
        )
    }

    /// Every number of it is one.
    pub fn is_finite(&self) -> bool {
        (self.a.iter().chain(&self.b)).all(|x| x.is_finite()) && self.radius.is_finite()
    }
}

/// The spheres and capsules of `colliders` in the world, on the nodes as they are after a step: `world` their poses and
/// `drawn` as contacts have it ([`crate::contact::Participant`]). Planes are no hands.
pub fn placed<'a>(
    colliders: &'a [Collider],
    world: &'a [Pose],
    drawn: Option<Drawn<'a>>,
) -> impl Iterator<Item = Reach> + 'a {
    colliders.iter().filter_map(move |col| {
        let (radius, height) = match col.shape {
            Shape::Sphere { radius } => (radius, 0.0),
            Shape::Capsule { radius, height } => (radius, height),
            Shape::Plane => return None,
        };
        let w = world[col.node as usize];
        let shaped = drawn.and_then(|d| d.shaped(col.node));
        let centre = shaped.map_or_else(|| w.point(col.position), |m| transform_point(m, col.position));
        let axis = rotate(col.rotation, [0.0, 1.0, 0.0]);
        let up = match shaped {
            Some(m) => normalize(std::array::from_fn(|r| {
                m[r] * axis[0] + m[4 + r] * axis[1] + m[8 + r] * axis[2]
            })),
            None => rotate(mul(w.rot, col.rotation), [0.0, 1.0, 0.0]),
        };
        let size = w.scale.abs();
        let radius = radius.max(0.0) * size;
        let half = (height * 0.5 * size - radius).max(0.0);
        Some(Reach {
            a: add(centre, scale(up, -half)),
            b: add(centre, scale(up, half)),
            radius,
        })
    })
}

/// A visitor that moved further than this in one frame, metres, was put there: it sweeps through nothing.
const TELEPORT: f32 = 1.0;
/// How far beyond a chain's box a visitor still counts as near it, metres: the chain moves during a step.
const NEAR: f32 = 0.2;

/// A visitor's key, and where it was and is.
type Visit = ((u64, u32), Reach, Reach);

/// Other avatars' hands in this frame.
#[derive(Clone, Debug, Default)]
pub(crate) struct Visitors {
    now: Vec<Visit>,
    /// The last frame's, kept for its allocation too.
    before: Vec<Visit>,
}

impl Visitors {
    pub fn is_empty(&self) -> bool {
        self.now.is_empty()
    }

    /// This frame's visitors, each under a key that names it from frame to frame.
    pub fn set(&mut self, visitors: impl IntoIterator<Item = ((u64, u32), Reach)>) {
        std::mem::swap(&mut self.now, &mut self.before);
        self.now.clear();
        for (key, now) in visitors {
            if !now.is_finite() {
                continue;
            }
            let was = self.before.iter().find(|v| v.0 == key).map(|v| v.2);
            let near = |w: &Reach| length(sub(now.a, w.a)).max(length(sub(now.b, w.b))) <= TELEPORT;
            self.now.push((key, was.filter(near).unwrap_or(now), now));
        }
    }

    /// The frame was stepped: whoever stays visits from here on without moving, until [`Visitors::set`] again.
    pub fn settle(&mut self) {
        for v in &mut self.now {
            v.1 = v.2;
        }
    }

    /// Into `out`, in their order, those a fraction `t` of the way from where they were that reach the box `lo`-`hi`.
    pub fn near(&self, t: f32, (lo, hi): (Vec3, Vec3), out: &mut Vec<Reach>) {
        out.clear();
        let between = |a: Vec3, b: Vec3| add(a, scale(sub(b, a), t));
        out.extend(self.now.iter().filter_map(|(_, was, now)| {
            let v = if t < 1.0 {
                Reach {
                    a: between(was.a, now.a),
                    b: between(was.b, now.b),
                    radius: was.radius + (now.radius - was.radius) * t,
                }
            } else {
                *now
            };
            let (min, max) = v.bounds();
            (0..3)
                .all(|k| min[k] <= hi[k] + NEAR && max[k] >= lo[k] - NEAR)
                .then_some(v)
        }));
    }
}
