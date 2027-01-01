//! The character controller (ADR 0110): a vertical capsule moved against static world triangles with gravity,
//! jumps, walkable slopes, steps and sliding along walls; Jolt's `CharacterVirtual` takes its place with Jolt.

mod index;
mod moving;
pub use moving::Meets;

use std::cell::Cell;
use std::ops::Range;

use bevy_ecs::prelude::*;
use civbb_core::math::{Pose, add, cross, dot, length, scale, sub, transform_point, world_matrices};
use civbb_format::Document;
use civbb_format::math::Vec3;

use index::Index;
use moving::{Bounds, Moving, around};

pub(crate) use moving::collision_system;

/// The capsule's radius in metres.
pub const RADIUS: f32 = 0.25;
/// The standing capsule's height in metres, from the feet (the body's position) to the top.
pub const HEIGHT: f32 = 1.6;
/// The highest step climbed, in metres.
pub const STEP: f32 = 0.3;
/// Upward speed a jump starts with, in m/s.
pub const JUMP: f32 = 3.0;
/// Downward acceleration in m/s².
pub const GRAVITY: f32 = 9.81;
/// No jump and no rise goes higher than this, in metres at scale 1 (ADR 0299).
pub const PEAK: f32 = 0.9;
/// Cosine of the steepest walkable slope, 45°.
const WALKABLE: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Distance within which a walkable surface counts as ground.
const SKIN: f32 = 0.01;
/// Resolution passes per substep.
const PASSES: usize = 4;
/// Most substeps per move.
const MAX_SUBSTEPS: f32 = 64.0;
/// A ray meets a triangle this far over its edges, in the triangle's own coordinates, so that nothing falls through
/// between two of them.
const EDGE: f32 = 1e-4;

thread_local! {
    /// What [`WorldMesh::still_in`] found, kept so that walking allocates nothing.
    static FOUND: Cell<Vec<u32>> = const { Cell::new(Vec::new()) };
}

/// The world's triangles: those that stand still, and the meshes that scripts move (ADR 0285).
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct WorldMesh {
    /// Triangles in world space, one run after another.
    triangles: Vec<[Vec3; 3]>,
    /// The runs that stand still.
    still: Vec<Run>,
    moving: Vec<Moving>,
    /// The tree over all of `triangles`, whether they stand still or not.
    index: Index,
}

/// One run of [`WorldMesh`]'s triangles.
#[derive(Clone, Debug, PartialEq)]
struct Run {
    /// The mesh of the world's document it is, if it is one, and that mesh's node.
    mesh: Option<(usize, u32)>,
    triangles: Range<usize>,
}

impl WorldMesh {
    /// A flat ground at y 0, 1 km on a side.
    pub fn plane() -> Self {
        let (a, b, c, d) = (
            [-500.0, 0.0, -500.0],
            [-500.0, 0.0, 500.0],
            [500.0, 0.0, 500.0],
            [500.0, 0.0, -500.0],
        );
        let mut plane = Self::default();
        plane.add([[a, b, c], [a, c, d]]);
        plane
    }

    /// The triangles of `document`'s rigid meshes, placed at `origin` by its rest pose; skinned meshes are left out. One at
    /// or below a node that is off has none until a script changes that ([`WorldMesh::follow`]).
    pub fn from_document(document: &Document, origin: Pose) -> Self {
        let nodes = &document.hierarchy.nodes;
        let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
        let rest: Vec<_> = nodes.iter().map(|n| n.rest).collect();
        let world = world_matrices(&parents, origin, &rest);
        let mut on: Vec<bool> = Vec::with_capacity(nodes.len());
        for n in nodes {
            // Parents come before children.
            on.push(n.active && n.parent.is_none_or(|p| on[p as usize]));
        }
        let mut mesh = Self::default();
        for (k, m) in document.meshes.iter().enumerate().filter(|(_, m)| m.skin.is_none()) {
            let place = &world[m.node as usize];
            let triangles = on[m.node as usize].then(|| m.indices.as_chunks::<3>().0.iter());
            let triangles = triangles.into_iter().flatten();
            mesh.run(
                Some((k, m.node)),
                triangles.map(|t| t.map(|i| transform_point(place, m.positions[i as usize]))),
            );
        }
        mesh.index = Index::of(&mesh.triangles);
        mesh
    }

    /// Adds `triangles`, in world space, which stand still. The tree over all triangles is made anew.
    pub fn add(&mut self, triangles: impl IntoIterator<Item = [Vec3; 3]>) {
        self.run(None, triangles);
        self.index = Index::of(&self.triangles);
    }

    fn run(&mut self, mesh: Option<(usize, u32)>, triangles: impl IntoIterator<Item = [Vec3; 3]>) {
        let start = self.triangles.len();
        self.triangles.extend(triangles);
        let triangles = start..self.triangles.len();
        self.still.push(Run { mesh, triangles });
    }

    /// The triangles as they were added: a mesh that moves since is here where it was.
    pub fn triangles(&self) -> &[[Vec3; 3]] {
        &self.triangles
    }

    /// The run that `id`'s triangle stands still in; none if a script moves it.
    fn stands(&self, id: u32) -> Option<&Run> {
        let id = id as usize;
        // The runs stand in the order of their triangles.
        let after = self.still.partition_point(|r| r.triangles.end <= id);
        self.still.get(after).filter(|r| r.triangles.contains(&id))
    }

    /// The still triangles that reach into `query` or nearly, in the order they were added; to be handed back to
    /// [`FOUND`].
    fn still_in(&self, query: Bounds) -> Vec<u32> {
        let mut found = FOUND.take();
        found.clear();
        self.index.within(query, &mut found);
        found.retain(|&id| self.stands(id).is_some());
        found.sort_unstable();
        found
    }

    /// How far from `from` along the unit vector `along` the first triangle is, seen from either side, up to `max` metres.
    pub fn ray(&self, from: Vec3, along: Vec3, max: f32) -> Option<f32> {
        let still = self.index.first(from, along, max, |id, max| {
            let t = meets(from, along, max, self.triangles[id as usize])?;
            self.stands(id).map(|_| t)
        });
        let end = add(from, scale(along, max));
        let near = self.near(widened(around([from, end]), SKIN));
        let moved = self.solid(&[], &near).filter_map(|t| meets(from, along, max, t));
        still.map(|(t, _)| t).into_iter().chain(moved).min_by(f32::total_cmp)
    }

    /// The first triangle of a mesh of the world on the way [`WorldMesh::ray`] goes: how far it is, and its mesh's node.
    pub fn hit(&self, from: Vec3, along: Vec3, max: f32, skip: impl Fn(u32) -> bool) -> Option<(f32, u32)> {
        let node = |id| Some(self.stands(id)?.mesh?.1);
        let still = self.index.first(from, along, max, |id, max| {
            let t = meets(from, along, max, self.triangles[id as usize])?;
            node(id).filter(|&n| !skip(n)).map(|_| t)
        });
        let still = still.and_then(|(t, id)| Some((t, node(id)?)));
        let end = add(from, scale(along, max));
        let near = self.near(widened(around([from, end]), SKIN));
        let moved = near.iter().flat_map(|m| {
            let triangles = m.triangles();
            triangles.filter_map(move |t| Some((meets(from, along, max, t)?, m.node())))
        });
        // Of what is equally far the first: what stands still.
        let met = still.into_iter().chain(moved.filter(|&(_, node)| !skip(node)));
        met.min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Moves a capsule standing at `pos` by `delta` and pushes it out of the triangles; returns where it ends and what
    /// it touched. Edges up to a step above `floor`, the feet's height before the move, are stood on. The capsule is
    /// `height` high; it, its radius and the step are `size` times that and their constants.
    fn slide(&self, mut pos: Vec3, delta: Vec3, floor: f32, height: f32, size: f32) -> (Vec3, Touch) {
        let (radius, height, step_height) = (RADIUS * size, height * size, STEP * size);
        let n = (length(delta) / (radius * 0.5)).ceil().clamp(1.0, MAX_SUBSTEPS);
        let step = scale(delta, 1.0 / n);
        let mut touch = Touch::default();
        // Over the whole move, and a radius more for what it may be pushed.
        let over = around([
            pos,
            add(pos, delta),
            add(pos, [0.0, height, 0.0]),
            add(add(pos, delta), [0.0, height, 0.0]),
        ]);
        let query = widened(over, 2.0 * radius + SKIN);
        let (still, near) = (self.still_in(query), self.near(query));
        for _ in 0..n as usize {
            pos = add(pos, step);
            for _ in 0..PASSES {
                let mut pushed = false;
                for t in self.solid(&still, &near) {
                    let t = &t;
                    let (a, b) = (
                        [pos[0], pos[1] + radius, pos[2]],
                        [pos[0], pos[1] + height - radius, pos[2]],
                    );
                    let (on_axis, on_t) = closest_segment_triangle(a, b, t);
                    let away = sub(on_axis, on_t);
                    let d = length(away);
                    if d >= radius + SKIN {
                        continue;
                    }
                    let normal = if d > 1e-6 {
                        scale(away, 1.0 / d)
                    } else {
                        // The axis crosses the triangle: out along the face, to the side the capsule's middle is on.
                        let n = face_normal(t);
                        let mid = scale(add(a, b), 0.5);
                        if dot(n, sub(mid, t[0])) < 0.0 {
                            scale(n, -1.0)
                        } else {
                            n
                        }
                    };
                    let depth = radius - d;
                    // Touching an edge or corner, not a face: a low one below the feet's sphere is a step's edge,
                    // stood on like ground whatever the faces meeting there are.
                    let edge = dot(face_normal(t), normal).abs() < 0.999;
                    let step = edge && normal[1] > 0.05 && on_t[1] <= floor + step_height;
                    if normal[1] >= WALKABLE || step {
                        touch.ground = true;
                        if depth > 0.0 {
                            // Straight up until the sphere rests on the edge or the face.
                            pos[1] += if edge {
                                let h = (on_axis[0] - on_t[0]).hypot(on_axis[2] - on_t[2]);
                                on_t[1] + (radius * radius - h * h).max(0.0).sqrt() - on_axis[1]
                            } else {
                                depth / normal[1]
                            };
                            pushed = true;
                        }
                    } else if depth > 0.0 {
                        touch.blocked |= normal[1] > -WALKABLE;
                        touch.ceiling |= normal[1] < 0.0;
                        pos = add(pos, scale(normal, depth));
                        pushed = true;
                    }
                }
                if !pushed {
                    break;
                }
            }
        }
        FOUND.set(still);
        (pos, touch)
    }

    /// Where a body `height` high at `pos` stands after growing from `from` to `to` times its size: pushed off the walls it
    /// then touches; `None` where there is no room for it, as under a low ceiling.
    pub fn grown(&self, pos: Vec3, height: f32, from: f32, to: f32) -> Option<Vec3> {
        let (grown, _) = self.slide(pos, [0.0; 3], pos[1], height, to);
        // Twice what the radius grew is enough for a corner, and too little to end up on the other side of anything.
        let near = length(sub(grown, pos)) <= 2.0 * RADIUS * (to - from);
        (near && self.fits(grown, height, to)).then_some(grown)
    }

    /// The height of the lowest triangle, where it was or where it has moved to, or of the origin if that is lower.
    pub fn lowest(&self) -> f32 {
        let added = self
            .triangles
            .iter()
            .flatten()
            .fold(0.0, |y: f32, corner| y.min(corner[1]));
        added.min(self.lowest_moving())
    }

    /// Whether a capsule `height` high standing at `pos`, `size` times its height and [`RADIUS`], overlaps no
    /// triangle by more than the ground skin: where a body may stand up to that height.
    pub fn fits(&self, pos: Vec3, height: f32, size: f32) -> bool {
        let radius = RADIUS * size;
        let (a, b) = (
            [pos[0], pos[1] + radius, pos[2]],
            [pos[0], pos[1] + height * size - radius, pos[2]],
        );
        let query = widened(around([a, b]), radius);
        let (still, near) = (self.still_in(query), self.near(query));
        let fits = self.solid(&still, &near).all(|t| {
            let (on_axis, on_t) = closest_segment_triangle(a, b, &t);
            length(sub(on_axis, on_t)) >= radius - SKIN
        });
        FOUND.set(still);
        fits
    }
}

/// How far from `from` along the unit vector `along` it meets the triangle, up to `max` metres.
fn meets(from: Vec3, along: Vec3, max: f32, [a, b, c]: [Vec3; 3]) -> Option<f32> {
    // Moller and Trumbore's: where the ray meets the plane, in the triangle's own coordinates.
    let (ab, ac, to) = (sub(b, a), sub(c, a), sub(from, a));
    let p = cross(along, ac);
    let det = dot(ab, p);
    if det.abs() < 1e-9 {
        return None;
    }
    let (u, q) = (dot(to, p) / det, cross(to, ab));
    let (v, t) = (dot(along, q) / det, dot(ac, q) / det);
    (u >= -EDGE && v >= -EDGE && u + v <= 1.0 + EDGE && t >= 0.0 && t <= max).then_some(t)
}

/// `bounds` grown by `by` on every side.
fn widened([lo, hi]: Bounds, by: f32) -> Bounds {
    [lo.map(|v| v - by), hi.map(|v| v + by)]
}

/// What a move touched.
#[derive(Clone, Copy, Debug, Default)]
struct Touch {
    /// Walkable ground within the skin.
    ground: bool,
    /// Something not walkable, a wall or a steep slope, in the way.
    blocked: bool,
    /// Something above.
    ceiling: bool,
}

/// A character: where it stands, its vertical speed, whether it is on the ground, its height and its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// The feet: the capsule's bottom.
    pub pos: Vec3,
    /// Upward speed in m/s.
    pub vertical: f32,
    /// Standing on walkable ground.
    pub grounded: bool,
    /// The capsule's height in metres before `scale`: [`HEIGHT`] standing, lower crouching or prone; at least
    /// twice [`RADIUS`].
    pub height: f32,
    /// The capsule and the step are this many times `height`, [`RADIUS`] and [`STEP`]; the jump reaches this many
    /// times its height (ADR 0114).
    pub scale: f32,
    /// The upward speed a jump starts with, in m/s at scale 1.
    pub jump: f32,
    /// A factor on [`GRAVITY`].
    pub gravity: f32,
}

impl Default for Body {
    /// Standing at the origin, at scale 1.
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            vertical: 0.0,
            grounded: true,
            height: HEIGHT,
            scale: 1.0,
            jump: JUMP,
            gravity: 1.0,
        }
    }
}

impl Body {
    /// Moves by `walk` (m/s, horizontal) over `dt` seconds, jumping first if asked and on the ground, then falling
    /// and landing under gravity.
    pub fn step(&mut self, world: &WorldMesh, walk: Vec3, jump: bool, dt: f32) {
        let was_grounded = self.grounded;
        if self.grounded && jump {
            self.vertical = self.jump * self.scale.sqrt();
        } else if self.grounded {
            self.vertical = 0.0;
        }
        // Never faster upwards than what ends [`PEAK`] metres higher: with no gravity not at all.
        let rise = (2.0 * GRAVITY * self.gravity * PEAK * self.scale).sqrt();
        self.vertical = self.vertical.min(rise) - GRAVITY * self.gravity * dt;
        let across = [walk[0] * dt, 0.0, walk[2] * dt];
        let (mut pos, touch) = world.slide(self.pos, across, self.pos[1], self.height, self.scale);
        if was_grounded && touch.blocked {
            // Step up: lifted, across, set down; kept if it gets further and lands on walkable ground.
            let (up, _) = world.slide(
                self.pos,
                [0.0, STEP * self.scale, 0.0],
                self.pos[1],
                self.height,
                self.scale,
            );
            let (over, _) = world.slide(up, across, self.pos[1], self.height, self.scale);
            let (down, landed) = world.slide(
                over,
                [0.0, self.pos[1] - up[1] - SKIN, 0.0],
                self.pos[1],
                self.height,
                self.scale,
            );
            let further = |p: Vec3| (p[0] - self.pos[0]).hypot(p[2] - self.pos[2]);
            if landed.ground && further(down) > further(pos) + 1e-4 {
                pos = down;
            }
        }
        let (mut pos, touch) = world.slide(
            pos,
            [0.0, self.vertical * dt, 0.0],
            self.pos[1],
            self.height,
            self.scale,
        );
        if touch.ceiling && self.vertical > 0.0 {
            self.vertical = 0.0;
        }
        self.grounded = touch.ground && self.vertical <= 0.0;
        if was_grounded && !jump && !self.grounded {
            // Down stairs and ramps: snapped to ground up to a step below, else falling.
            let (down, landed) = world.slide(
                pos,
                [0.0, -STEP * self.scale, 0.0],
                self.pos[1],
                self.height,
                self.scale,
            );
            if landed.ground {
                (pos, self.grounded) = (down, true);
            }
        }
        if self.grounded {
            self.vertical = 0.0;
        }
        self.pos = pos;
    }
}

impl Body {
    /// Moves by `velocity` (m/s, any direction) over `dt` seconds without gravity, steps or ground snapping, sliding
    /// along the world; a flying body is never grounded (ADR 0119).
    pub fn fly(&mut self, world: &WorldMesh, velocity: Vec3, dt: f32) {
        let (pos, _) = world.slide(self.pos, scale(velocity, dt), self.pos[1], self.height, self.scale);
        (self.pos, self.vertical, self.grounded) = (pos, 0.0, false);
    }
}

fn face_normal(t: &[Vec3; 3]) -> Vec3 {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let l = length(n);
    if l > 0.0 { scale(n, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

/// The closest points of segment `a`-`b` and triangle `t`: on the segment, then on the triangle.
fn closest_segment_triangle(a: Vec3, b: Vec3, t: &[Vec3; 3]) -> (Vec3, Vec3) {
    // The segment crossing the triangle's plane inside it touches it there.
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let (da, db) = (dot(n, sub(a, t[0])), dot(n, sub(b, t[0])));
    if da * db < 0.0 {
        let p = add(a, scale(sub(b, a), da / (da - db)));
        if length(sub(closest_point_triangle(p, t), p)) < 1e-5 {
            return (p, p);
        }
    }
    let mut best = (a, closest_point_triangle(a, t));
    let mut consider = |pair: (Vec3, Vec3)| {
        if length(sub(pair.0, pair.1)) < length(sub(best.0, best.1)) {
            best = pair;
        }
    };
    consider((b, closest_point_triangle(b, t)));
    for k in 0..3 {
        consider(closest_segment_segment(a, b, t[k], t[(k + 1) % 3]));
    }
    best
}

/// The point of triangle `t` closest to `p` (Ericson, Real-Time Collision Detection 5.1.5).
fn closest_point_triangle(p: Vec3, t: &[Vec3; 3]) -> Vec3 {
    let [a, b, c] = *t;
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return add(b, scale(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
}

/// The closest points of segments `p1`-`q1` and `p2`-`q2` (Ericson 5.1.9).
fn closest_segment_segment(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> (Vec3, Vec3) {
    let (d1, d2, r) = (sub(q1, p1), sub(q2, p2), sub(p1, p2));
    let (a, e, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    const EPS: f32 = 1e-12;
    let (s, t) = if a <= EPS && e <= EPS {
        (0.0, 0.0)
    } else if a <= EPS {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = dot(d1, r);
        if e <= EPS {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = dot(d1, d2);
            let denom = a * e - b * b;
            let s = if denom > EPS {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let t = (b * s + f) / e;
            if t < 0.0 {
                ((-c / a).clamp(0.0, 1.0), 0.0)
            } else if t > 1.0 {
                (((b - c) / a).clamp(0.0, 1.0), 1.0)
            } else {
                (s, t)
            }
        }
    };
    (add(p1, scale(d1, s)), add(p2, scale(d2, t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_points() {
        let t = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        // Above the inside, beyond an edge, beyond a corner.
        assert!(length(sub(closest_point_triangle([0.2, 1.0, 0.2], &t), [0.2, 0.0, 0.2])) < 1e-6);
        assert!(length(sub(closest_point_triangle([0.5, 1.0, -1.0], &t), [0.5, 0.0, 0.0])) < 1e-6);
        assert!(length(sub(closest_point_triangle([2.0, 1.0, -1.0], &t), [1.0, 0.0, 0.0])) < 1e-6);
        // A vertical segment through the triangle touches it; one beside it is closest at an edge.
        let (s, p) = closest_segment_triangle([0.2, -1.0, 0.2], [0.2, 1.0, 0.2], &t);
        assert!(length(sub(s, p)) < 1e-6 && (p[1]).abs() < 1e-6);
        let (s, p) = closest_segment_triangle([0.5, -1.0, -0.5], [0.5, 1.0, -0.5], &t);
        assert!((length(sub(s, p)) - 0.5).abs() < 1e-5, "{s:?} {p:?}");
    }

    #[test]
    fn a_ray_finds_the_first_triangle_from_either_side() {
        let world = step_world(0.3);
        let down = [0.0, -1.0, 0.0];
        for (from, hit) in [
            ([0.0, 2.0, 0.0], Some(2.0)),
            ([0.0, 2.0, 2.0], Some(1.7)),
            ([0.0, 0.1, 2.0], Some(0.1)),
            ([0.0, 11.0, 0.0], None),
            ([0.0, -1.0, 0.0], None),
        ] {
            let got = world.ray(from, down, 10.0);
            assert_eq!(
                got.map(|t| (t * 1e4).round()),
                hit.map(|t: f32| (t * 1e4).round()),
                "{from:?}"
            );
        }
        assert_eq!(world.ray([0.0, -2.0, 0.0], [0.0, 1.0, 0.0], 10.0), Some(2.0));
        let ahead = world.ray([0.1, 0.1, 0.0], [0.0, 0.0, 1.0], 10.0);
        assert!((ahead.expect("the step's front") - 1.0).abs() < 1e-5);
    }

    /// The plane and a step `height` high from z 1 on.
    fn step_world(height: f32) -> WorldMesh {
        let mut w = WorldMesh::plane();
        let (y, x) = (height, 1.0);
        w.add([
            [[-x, y, 1.0], [-x, y, 3.0], [x, y, 3.0]],
            [[-x, y, 1.0], [x, y, 3.0], [x, y, 1.0]],
            [[-x, 0.0, 1.0], [-x, y, 1.0], [x, y, 1.0]],
            [[-x, 0.0, 1.0], [x, y, 1.0], [x, 0.0, 1.0]],
        ]);
        w
    }

    #[test]
    fn steps_above_the_feet_sphere_are_stepped_up_and_higher_ones_block() {
        for (height, climbed) in [(0.28, true), (0.35, false)] {
            let world = step_world(height);
            let mut body = Body::default();
            for _ in 0..60 {
                body.step(&world, [0.0, 0.0, 2.0], false, 1.0 / 60.0);
                assert!(body.grounded, "{height}: {body:?}");
            }
            let on_top = (body.pos[1] - height).abs() < 1e-4 && body.pos[2] > 1.9;
            let blocked = body.pos[1].abs() < 1e-4 && (body.pos[2] - (1.0 - RADIUS)).abs() < 1e-3;
            assert!(if climbed { on_top } else { blocked }, "{height}: {body:?}");
        }
    }

    #[test]
    fn stands_on_the_plane_and_lands_after_a_jump() {
        let world = WorldMesh::plane();
        let mut body = Body::default();
        body.step(&world, [0.0; 3], false, 1.0 / 60.0);
        assert!(body.grounded && body.pos[1].abs() < 1e-5, "{body:?}");
        body.step(&world, [0.0; 3], true, 1.0 / 60.0);
        assert!(!body.grounded && body.pos[1] > 0.0);
        for _ in 0..60 {
            body.step(&world, [0.0; 3], false, 1.0 / 60.0);
        }
        assert!(body.grounded && body.pos[1].abs() < 1e-5, "{body:?}");
    }
}
