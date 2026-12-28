//! Steps an avatar's chains against the animated pose and writes the simulated rotations back into the local pose:
//! the VRChat SDK's PhysBone model as fitted to its recordings (ADR 0049), plus grab and pose.

use civbb_format::dynamics::{MultiChild, Shape};
use civbb_format::math::{Quat, Transform, Vec3};

use crate::rig::{ChainRig, LimitKind, NO_PARENT, Rig};
use crate::visitors::{Reach, Visitors};
use crate::world::{Place, Shape as NodeShape, World, shape_into};
use civbb_core::math::{
    IDENTITY, Pose, add, conj, cross, dot, from_to, length, mul, nlerp, normalize, qnormalize, rotate, scale, sub,
    unit, world_poses_into,
};

/// The fixed simulation step, seconds. Frame time accumulates; leftover time is simulated for the output only.
pub const STEP: f32 = 1.0 / 60.0;
/// Longer frames (hitches) are simulated as this long.
pub const MAX_FRAME: f32 = 0.1;
/// Simplified integration keeps this fraction of `spring` as velocity.
const SPRING_KEEP: f32 = 0.99;
const DOWN: Vec3 = [0.0, -1.0, 0.0];
/// The fraction of a step's velocity a collider push takes away (the SDK's value, ADR 0070).
const COLLISION_FRICTION: f32 = 0.25;
/// A bone within this angle of its rest direction snaps onto it: the SDK's `dot > 0.999999f` (0.0816 degrees,
/// recorded; ADR 0069), as the squared sine, which f32 resolves at this size.
const REST_SNAP: f32 = 2.0266e-6;
/// A bone whose rest was shorter than this, metres, was scaled away: its direction is lost, and it starts at rest again.
const GONE: f32 = 1e-6;

/// What a chain reports to the animator under its parameter prefix (`_IsGrabbed`, `_IsPosed`, `_Angle`,
/// `_Stretch`, `_Squish`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChainParams {
    /// A player holds the chain.
    pub is_grabbed: bool,
    /// The chain was posed and not grabbed since.
    pub is_posed: bool,
    /// Angle of the chain's last bone from its rest direction, 0 to 1 for 0 to 180 degrees.
    pub angle: f32,
    /// How close the most stretched bone is to its max stretch, 0 to 1.
    pub stretch: f32,
    /// How close the most squished bone is to its max squish, 0 to 1.
    pub squish: f32,
}

/// A collider placed in the world for this step.
#[derive(Clone, Copy, Debug)]
enum Placed {
    /// A segment from `a` to `b` (a point for spheres) with a radius.
    Capsule { a: Vec3, b: Vec3, radius: f32 },
    /// A plane through `point` with unit `normal`.
    Plane { point: Vec3, normal: Vec3 },
}

/// Per-particle simulation state.
#[derive(Clone, Debug, Default)]
struct Particles {
    pos: Vec<Vec3>,
    /// Position before the last step (advanced integration's velocity).
    prev: Vec<Vec3>,
    /// Displacement of the last step before the length constraint (simplified integration's velocity).
    vel: Vec<Vec3>,
    /// Offset from the parent after the last step, before immobile moved anything.
    off: Vec<Vec3>,
    /// Offset from the parent as last shown: after the last full step, or the output between steps if later.
    shown: Vec<Vec3>,
    /// Animated (or posed) offset from the parent at the last step, world space.
    rest: Vec<Vec3>,
}

impl Particles {
    fn new(n: usize) -> Self {
        let v = vec![[0.0; 3]; n];
        Self {
            pos: v.clone(),
            prev: v.clone(),
            vel: v.clone(),
            off: v.clone(),
            shown: v.clone(),
            rest: v,
        }
    }

    fn copy_range(&mut self, from: &Self, r: std::ops::Range<usize>) {
        for (a, b) in [
            (&mut self.pos, &from.pos),
            (&mut self.prev, &from.prev),
            (&mut self.vel, &from.vel),
            (&mut self.off, &from.off),
            (&mut self.shown, &from.shown),
            (&mut self.rest, &from.rest),
        ] {
            a[r.clone()].copy_from_slice(&b[r.clone()]);
        }
    }
}

/// One avatar's simulation state, for the [`Rig`] it was made for.
#[derive(Clone, Debug)]
pub struct State {
    /// After the last full step.
    p: Particles,
    /// At the frame's time: the last full step plus a partial one for the leftover time.
    out: Particles,
    /// Per particle: rotation of its bone from the animated to the simulated direction (scratch).
    turn: Vec<Quat>,
    /// Per chain: the grabbed particle and where it is held.
    grab: Vec<Option<(u32, Vec3)>>,
    /// Per chain: posed rest vectors per particle, in the chain frame's space.
    posed: Vec<Option<Vec<Vec3>>>,
    /// Per chain: the frame's placement at the last full step.
    frame: Vec<Option<Place>>,
    /// The animated world pose at the last full step, as interpolated for it; empty before the first frame.
    last: Vec<Pose>,
    /// The animated world pose at the last frame (colliders interpolate from it); empty before the first.
    previous: Vec<Pose>,
    /// Seconds since the last full step.
    time: f32,
    /// Other avatars' hands in this frame.
    visitors: Visitors,
    /// Buffers each step refills, kept so stepping does not allocate (#135).
    scratch: Scratch,
}

/// [`State::step`]'s per-frame buffers.
#[derive(Clone, Debug, Default)]
struct Scratch {
    /// The animated world pose at the frame's time.
    world: Vec<Pose>,
    /// What the poses lack below mirrored or uneven scales, taken as constant over the frame; empty without any.
    shapes: Vec<Option<NodeShape>>,
    /// The animated pose at a step's time.
    between: Vec<Pose>,
    /// The pose colliders are placed from at a step's time.
    colliders: Vec<Pose>,
    placed: Vec<(Placed, bool)>,
    /// A grabbed particle's free ancestors.
    path: Vec<usize>,
    /// The visitors near the chain at hand.
    near: Vec<Reach>,
}

impl State {
    /// A state that starts at the animated pose on the first [`State::step`].
    pub fn new(rig: &Rig) -> Self {
        let chains = rig.chains.len();
        Self {
            p: Particles::new(rig.len()),
            out: Particles::new(rig.len()),
            turn: vec![IDENTITY; rig.len()],
            grab: vec![None; chains],
            posed: vec![None; chains],
            frame: vec![None; chains],
            last: Vec::new(),
            previous: Vec::new(),
            time: 0.0,
            visitors: Visitors::default(),
            scratch: Scratch::default(),
        }
    }

    /// Simulates `dt` seconds. `locals` is the animated local pose of every node (constraints and IK applied) and is
    /// overwritten with the simulated rotations, and translations where bones stretch; `origin` places the avatar
    /// root's parent in the world.
    pub fn step(&mut self, rig: &Rig, origin: Pose, locals: &mut [Transform], dt: f32) {
        if rig.chains.is_empty() {
            return;
        }
        let mut s = std::mem::take(&mut self.scratch);
        world_poses_into(&rig.parents, origin, locals, &mut s.world);
        shape_into(&rig.parents, origin, locals, &mut s.world, &mut s.shapes);
        let shapes = &s.shapes[..];
        if self.last.is_empty() {
            for c in 0..rig.chains.len() {
                self.start(
                    rig,
                    c,
                    origin,
                    World {
                        poses: &s.world,
                        shapes,
                    },
                );
            }
            self.last.clone_from(&s.world);
        }
        if self.previous.is_empty() {
            self.previous.clone_from(&s.world);
        }
        let dt = dt.clamp(0.0, MAX_FRAME);
        // Whole steps come off the accumulated time in single precision, as the SDK counts them: at 90 Hz every
        // third frame ends a hair short of a step and takes none. Step `j` runs against the animated pose
        // interpolated from the last step's to this frame's by `j / executions` (executions = accumulated time in
        // steps); colliders interpolate from the last frame's placement instead (all recorded, ADR 0074).
        let total = self.time + dt;
        let mut left = total;
        let mut steps = 0u32;
        while left >= STEP {
            left -= STEP;
            steps += 1;
        }
        s.between.clone_from(&s.world);
        s.colliders.clone_from(&s.world);
        for j in 1..=steps {
            let t = (j as f32 * STEP / total).min(1.0);
            blend(&mut s.between, &self.last, &s.world, t);
            if !rig.colliders.is_empty() {
                blend(&mut s.colliders, &self.previous, &s.world, t);
            }
            place(
                rig,
                World {
                    poses: &s.colliders,
                    shapes,
                },
                &mut s.placed,
            );
            for c in 0..rig.chains.len() {
                let world = World {
                    poses: &s.between,
                    shapes,
                };
                let frame = frame_of(rig, c, origin, world);
                let last = self.frame[c].replace(frame);
                near(&self.visitors, rig, c, world, &self.p, t, &mut s.near);
                let ctx = Ctx {
                    world,
                    placed: &s.placed,
                    frame,
                    last,
                    posed: self.posed[c].as_deref(),
                    grab: self.grab[c],
                    r: 1.0,
                    visitors: &s.near,
                };
                advance(rig, c, &ctx, &mut self.p, &mut self.turn, &mut s.path);
            }
        }
        self.time = left;
        // The output between steps, for the leftover time; not kept (ADR 0074).
        let r = self.time / STEP;
        let world = World {
            poses: &s.world,
            shapes,
        };
        place(rig, world, &mut s.placed);
        for c in 0..rig.chains.len() {
            let ch = &rig.chains[c];
            let range = ch.first as usize..(ch.first + ch.count) as usize;
            self.out.copy_range(&self.p, range.clone());
            if r > 1e-4 {
                near(&self.visitors, rig, c, world, &self.out, 1.0, &mut s.near);
                let ctx = Ctx {
                    world,
                    placed: &s.placed,
                    frame: frame_of(rig, c, origin, world),
                    last: self.frame[c],
                    posed: self.posed[c].as_deref(),
                    grab: self.grab[c],
                    r,
                    visitors: &s.near,
                };
                advance(rig, c, &ctx, &mut self.out, &mut self.turn, &mut s.path);
            }
            // The next step's falloff reads the bones as shown (recorded, ADR 0074).
            self.p.shown[range.clone()].copy_from_slice(&self.out.shown[range]);
        }
        self.previous.clone_from(&s.world);
        for c in 0..rig.chains.len() {
            self.write(rig, c, origin, (&mut s.world, &mut s.shapes), locals);
        }
        if steps > 0 {
            std::mem::swap(&mut self.last, &mut s.between);
        }
        self.visitors.settle();
        self.scratch = s;
    }

    /// What other avatars' hands do in the next step, each under a key that names it from frame to frame (ADR 0256): a
    /// hand sweeps from where its key last was, unless it jumped. They push the chains that let others' hands.
    pub fn visit(&mut self, hands: impl IntoIterator<Item = ((u64, u32), Reach)>) {
        self.visitors.set(hands);
    }

    /// The box around the chains that others' hands push, their radii included, as last shown; `None` without any.
    /// `world` is the avatar's nodes after that step.
    pub fn extent(&self, rig: &Rig, world: &[Pose]) -> Option<(Vec3, Vec3)> {
        let world = World {
            poses: world,
            shapes: &[],
        };
        let boxes = rig.chains.iter().filter(|ch| ch.others);
        boxes
            .map(|ch| around(rig, ch, world, &self.out.pos))
            .reduce(|(a, b), (c, d)| {
                (
                    std::array::from_fn(|k| a[k].min(c[k])),
                    std::array::from_fn(|k| b[k].max(d[k])),
                )
            })
    }

    /// Puts chain `c` at the animated pose, at rest.
    fn start(&mut self, rig: &Rig, c: usize, origin: Pose, world: World) {
        let ch = &rig.chains[c];
        for k in ch.first as usize..(ch.first + ch.count) as usize {
            let a = anim(rig, world, k);
            let off = match rig.parent[k] {
                NO_PARENT => [0.0; 3],
                p => sub(a, anim(rig, world, p as usize)),
            };
            for ps in [&mut self.p, &mut self.out] {
                ps.pos[k] = a;
                ps.prev[k] = a;
                ps.vel[k] = [0.0; 3];
                ps.off[k] = off;
                ps.shown[k] = off;
                ps.rest[k] = off;
            }
        }
        self.frame[c] = Some(frame_of(rig, c, origin, world));
    }

    /// Turns each chain node so its rest directions point at its simulated children, parents first.
    fn write(
        &self,
        rig: &Rig,
        c: usize,
        origin: Pose,
        (world, shapes): (&mut [Pose], &mut [Option<NodeShape>]),
        locals: &mut [Transform],
    ) {
        let ch = &rig.chains[c];
        let first = ch.first as usize;
        let range = first..first + ch.count as usize;
        let pos = &self.out.pos;
        for k in range.clone() {
            let Some(n) = rig.node[k] else { continue };
            let parent = match rig.parents[n as usize] {
                Some(p) => World { poses: world, shapes }.place(p),
                None => Place {
                    pose: origin,
                    shape: None,
                },
            };
            let n = n as usize;
            // Below a mirrored or uneven scale a turn in the world is another one in the parent's space, so the node's
            // own rotation is turned there. A parent scaled flat keeps its children's.
            let bent = shapes.get(n).is_some_and(Option::is_some);
            let base = parent.pose.then(&locals[n]);
            // There the drawn length changes as the bone turns, so directions come from the solver's own positions.
            let at = if bent { pos[k] } else { base.pos };
            let (own, size) = (locals[n].rotation, locals[n].scale);
            let turned = if bent { own } else { base.rot };
            let take = match (k == first, ch.multi_child) {
                (true, MultiChild::Ignore) => 0,
                (true, MultiChild::First) => 1,
                _ => usize::MAX,
            };
            let aim = || (range.clone().filter(|&q| rig.parent[q] == k as u32 && !rig.fixed[q])).take(take);
            let mut sum = [0.0; 4];
            let mut aimed = false;
            for q in aim() {
                let mut rest_dir = match rig.node[q] {
                    Some(m) => locals[m as usize].translation,
                    None => rig.endpoint[q],
                };
                let mut goal = sub(pos[q], at);
                if bent {
                    let Some(local) = parent.local(goal) else { continue };
                    goal = local;
                    rest_dir = std::array::from_fn(|i| rest_dir[i] * size[i]);
                }
                aimed = true;
                let rest_dir = normalize(rotate(turned, rest_dir));
                let swing = from_to(rest_dir, normalize(goal));
                let sign = if sum.iter().zip(swing).map(|(a, b)| a * b).sum::<f32>() < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                sum = std::array::from_fn(|i| sum[i] + sign * swing[i]);
            }
            let rot = if !aimed {
                turned
            } else {
                qnormalize(mul(qnormalize(sum), turned))
            };
            // Grabbed bones may stretch or squish: scale the child's offset to the simulated length.
            for q in aim() {
                if let Some(m) = rig.node[q] {
                    let t = &mut locals[m as usize].translation;
                    let rest = if bent {
                        length(sub(world[m as usize].pos, world[n].pos))
                    } else {
                        length(*t) * base.scale
                    };
                    let now = length(sub(pos[q], at));
                    if rest > 1e-9 && (now / rest - 1.0).abs() > 1e-4 {
                        *t = scale(*t, now / rest);
                    }
                }
            }
            if bent {
                locals[n].rotation = rot;
                let place = parent.then(&locals[n]);
                (world[n], shapes[n]) = (place.pose, place.shape);
            } else {
                world[n] = Pose { rot, ..base };
                locals[n].rotation = mul(conj(parent.pose.rot), rot);
            }
        }
    }

    /// Holds chain `chain`'s particle `particle` (counted from the chain root, 0) at world position `target`,
    /// moving it there each step until [`State::release`]. Refused (false) if the chain disallows grabbing or the
    /// particle is pinned. Grabbing clears a pose.
    pub fn grab(&mut self, rig: &Rig, chain: usize, particle: u32, target: Vec3) -> bool {
        let ch = &rig.chains[chain];
        if !ch.allow_grab || particle >= ch.count || rig.pinned[(ch.first + particle) as usize] {
            return false;
        }
        self.grab[chain] = Some((ch.first + particle, target));
        self.posed[chain] = None;
        true
    }

    /// Lets go of chain `chain`. With `pose` (and posing allowed) its current shape becomes its rest shape, relative
    /// to the chain's frame, until it is grabbed again or [`State::unpose`]d.
    pub fn release(&mut self, rig: &Rig, chain: usize, pose: bool) {
        self.grab[chain] = None;
        let ch = &rig.chains[chain];
        let Some(frame) = self.frame[chain] else { return };
        if pose && ch.allow_posing {
            let range = ch.first as usize..(ch.first + ch.count) as usize;
            let pos = &self.p.pos;
            // No pose while the frame is scaled flat.
            self.posed[chain] = range
                .map(|k| match rig.parent[k] {
                    NO_PARENT => Some([0.0; 3]),
                    p => frame.local(sub(pos[k], pos[p as usize])),
                })
                .collect();
        }
    }

    /// Returns chain `chain` to its animated rest shape.
    pub fn unpose(&mut self, chain: usize) {
        self.posed[chain] = None;
    }

    /// What chain `chain` reports to the animator.
    pub fn params(&self, rig: &Rig, chain: usize) -> ChainParams {
        let ch = &rig.chains[chain];
        let range = ch.first as usize..(ch.first + ch.count) as usize;
        let (pos, rest) = (&self.out.pos, &self.out.rest);
        let mut out = ChainParams {
            is_grabbed: self.grab[chain].is_some(),
            is_posed: self.posed[chain].is_some(),
            ..ChainParams::default()
        };
        for k in range.clone().filter(|&k| !rig.pinned[k]) {
            let rest = length(rest[k]);
            let now = length(sub(pos[k], pos[rig.parent[k] as usize]));
            if rest <= 1e-9 {
                continue;
            }
            let ratio = now / rest;
            if rig.max_stretch[k] > 0.0 {
                out.stretch = out.stretch.max(((ratio - 1.0) / rig.max_stretch[k]).clamp(0.0, 1.0));
            }
            if rig.max_squish[k] > 0.0 {
                out.squish = out.squish.max(((1.0 - ratio) / rig.max_squish[k]).clamp(0.0, 1.0));
            }
        }
        // Before the first step both are zero and the angle stays 0.
        if let Some(k) = range.last().filter(|&k| !rig.pinned[k])
            && let (Some(now), Some(rest)) = (unit(sub(pos[k], pos[rig.parent[k] as usize])), unit(rest[k]))
        {
            out.angle = dot(rest, now).clamp(-1.0, 1.0).acos().to_degrees() / 180.0;
        }
        out
    }
}

/// What one step of one chain reads.
struct Ctx<'a> {
    /// The animated world pose at the step's time.
    world: World<'a>,
    placed: &'a [(Placed, bool)],
    /// The chain frame now and at the last full step.
    frame: Place,
    last: Option<Place>,
    posed: Option<&'a [Vec3]>,
    grab: Option<(u32, Vec3)>,
    /// The step's length as a fraction of [`STEP`] (below 1 for the partial output step).
    r: f32,
    /// Others' hands near the chain.
    visitors: &'a [Reach],
}

/// The node whose motion `immobile` cancels, placed: the chain root's parent, or the avatar origin.
fn frame_of(rig: &Rig, c: usize, origin: Pose, world: World) -> Place {
    let origin = Place {
        pose: origin,
        shape: None,
    };
    rig.chains[c].frame.map_or(origin, |f| world.place(f))
}

/// A chain's particle radius in the world: it scales with its node (an endpoint's with its leaf), as recorded (#90).
fn world_radius(rig: &Rig, world: World, k: usize) -> f32 {
    let parent = || rig.node[rig.parent[k] as usize];
    let sized = rig.node[k].or_else(parent).expect("tips hang off nodes");
    rig.radius[k] * world.poses[sized as usize].scale.abs()
}

/// The box around a chain's particles at `pos`, grown by the largest radius.
fn around(rig: &Rig, ch: &ChainRig, world: World, pos: &[Vec3]) -> (Vec3, Vec3) {
    let range = ch.first as usize..(ch.first + ch.count) as usize;
    let (mut lo, mut hi, mut radius) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3], 0.0f32);
    for k in range {
        lo = std::array::from_fn(|i| lo[i].min(pos[k][i]));
        hi = std::array::from_fn(|i| hi[i].max(pos[k][i]));
        radius = radius.max(world_radius(rig, world, k));
    }
    (lo.map(|x| x - radius), hi.map(|x| x + radius))
}

/// The visitors that may touch chain `c` in a step, into `out`; empty for a chain that takes none.
fn near(visitors: &Visitors, rig: &Rig, c: usize, world: World, ps: &Particles, t: f32, out: &mut Vec<Reach>) {
    let ch = &rig.chains[c];
    if ch.others && !visitors.is_empty() {
        visitors.near(t, around(rig, ch, world, &ps.pos), out);
    } else {
        out.clear();
    }
}

/// Every pose of `out` a fraction `t` of the way from `a` to `b`.
fn blend(out: &mut [Pose], a: &[Pose], b: &[Pose], t: f32) {
    for (o, (a, b)) in out.iter_mut().zip(a.iter().zip(b)) {
        *o = Pose {
            pos: add(a.pos, scale(sub(b.pos, a.pos), t)),
            rot: nlerp(a.rot, b.rot, t),
            scale: a.scale + (b.scale - a.scale) * t,
        };
    }
}

/// Particle `k`'s animated position.
fn anim(rig: &Rig, world: World, k: usize) -> Vec3 {
    match rig.node[k] {
        Some(n) => world.poses[n as usize].pos,
        None => {
            let leaf = rig.node[rig.parent[k] as usize].expect("tips hang off nodes");
            world.place(leaf).point(rig.endpoint[k])
        }
    }
}

/// Every collider placed in the world, into `out`.
fn place(rig: &Rig, world: World, out: &mut Vec<(Placed, bool)>) {
    out.clear();
    out.extend(rig.colliders.iter().map(|col| {
        let w = world.place(col.node);
        let center = w.point(col.position);
        let up = match w.shape {
            None => rotate(mul(w.pose.rot, col.rotation), [0.0, 1.0, 0.0]),
            Some(_) => normalize(w.vector(rotate(col.rotation, [0.0, 1.0, 0.0]))),
        };
        let size = w.pose.scale.abs();
        let shape = match col.shape {
            Shape::Sphere { radius } => Placed::Capsule {
                a: center,
                b: center,
                radius: radius.max(0.0) * size,
            },
            Shape::Capsule { radius, height } => {
                let radius = radius.max(0.0) * size;
                let half = (height * 0.5 * size - radius).max(0.0);
                Placed::Capsule {
                    a: add(center, scale(up, -half)),
                    b: add(center, scale(up, half)),
                    radius,
                }
            }
            Shape::Plane => Placed::Plane {
                point: center,
                normal: up,
            },
        };
        (shape, col.inside)
    }));
}

/// One step of chain `c`, parents first (ADR 0049).
fn advance(rig: &Rig, c: usize, ctx: &Ctx, ps: &mut Particles, turn: &mut [Quat], path: &mut Vec<usize>) {
    let ch = &rig.chains[c];
    let first = ch.first as usize;
    let range = first..first + ch.count as usize;
    let world = ctx.world;
    let (frame, r) = (ctx.frame, ctx.r);
    // Each particle's animated (or posed) offset from its parent.
    let base = |k: usize| -> Vec3 {
        match (ctx.posed, rig.parent[k]) {
            (_, NO_PARENT) => [0.0; 3],
            (Some(posed), _) => frame.vector(posed[k - first]),
            (None, p) => sub(anim(rig, world, k), anim(rig, world, p as usize)),
        }
    };
    // Immobile carries particles along with the frame's motion since the last step, so it adds no velocity;
    // out of a frame that was scaled flat nothing can be carried.
    if let Some(last) = ctx.last {
        for k in range.clone() {
            let im = rig.immobile[k];
            if im > 0.0 && !rig.pinned[k] {
                for x in [&mut ps.pos[k], &mut ps.prev[k]] {
                    let moved = if ch.immobile_world {
                        add(*x, sub(frame.pose.pos, last.pose.pos))
                    } else {
                        last.local(sub(*x, last.pose.pos)).map_or(*x, |l| frame.point(l))
                    };
                    *x = add(*x, scale(sub(moved, *x), im));
                }
            }
        }
    }
    for k in range.clone() {
        if rig.pinned[k] {
            let a = anim(rig, world, k);
            ps.pos[k] = a;
            ps.prev[k] = a;
            ps.vel[k] = [0.0; 3];
            turn[k] = IDENTITY;
            continue;
        }
        let p = rig.parent[k] as usize;
        let parent = ps.pos[p];
        let b = base(k);
        let len = length(b);
        // The rest offset follows the parent bone's simulated rotation.
        let off = rotate(turn[p], b);
        if rig.fixed[k] {
            ps.pos[k] = add(parent, off);
            ps.prev[k] = ps.pos[k];
            ps.vel[k] = [0.0; 3];
            ps.rest[k] = b;
            turn[k] = turn[p];
            continue;
        }
        let dir = normalize(off);
        if len > GONE && dot(ps.rest[k], ps.rest[k]) < GONE * GONE {
            ps.pos[k] = add(parent, off);
            ps.prev[k] = ps.pos[k];
            ps.vel[k] = [0.0; 3];
            (ps.off[k], ps.shown[k]) = (off, off);
        }
        let mut g = rig.gravity[k];
        if g != 0.0 && rig.gravity_falloff[k] > 0.0 {
            // The bone's offset as last shown, carried with its parent bone's turn since, against its animated rest
            // (ADR 0068; between fixed steps the output is shown, ADR 0074).
            let last = match rig.parent[p] {
                NO_PARENT => ps.shown[k],
                pp => rotate(
                    from_to(dir_or(ps.shown[p]), dir_or(sub(parent, ps.pos[pp as usize]))),
                    ps.shown[k],
                ),
            };
            let at_rest = dot(normalize(last), normalize(b)).max(0.0);
            g *= 1.0 - rig.gravity_falloff[k] * at_rest;
        }
        let rest_dir = if g != 0.0 && !ch.version_1_0 {
            // Version 1.1: gravity bends the rest direction towards down.
            unit(add(scale(dir, 1.0 - g.abs()), scale(DOWN, g))).unwrap_or(dir)
        } else {
            dir
        };
        let target = add(parent, scale(rest_dir, len));
        let pos = ps.pos[k];
        let pull = rig.pull[k];
        // Version 1.0's gravity is a force of `gravity` bone lengths per step (ADR 0068).
        let force = if ch.version_1_0 { g * len } else { 0.0 };
        let mut x = if ch.advanced {
            let mut x = add(pos, scale(sub(pos, ps.prev[k]), rig.spring[k]));
            x = add(x, scale(sub(target, x), pull));
            let mut stiffness = rig.stiffness[k];
            if ch.version_1_0 {
                // Version 1.0: straight down, then stiffness as `k / (1 + k)`.
                x = add(x, scale(DOWN, force));
                stiffness /= 1.0 + stiffness;
            }
            // Stiffness keeps the bone's last offset from its parent.
            let stiff = add(parent, ps.off[k]);
            add(x, scale(sub(stiff, x), stiffness))
        } else {
            // Version 1.0 (simplified): across the bone's last offset only, and damped like the pull.
            let d = dir_or(ps.off[k]);
            let across = scale(sub(DOWN, scale(d, dot(DOWN, d))), force);
            let keep = rig.spring[k] * SPRING_KEEP;
            add(
                pos,
                add(
                    scale(ps.vel[k], keep),
                    scale(add(scale(sub(target, pos), pull), across), 1.0 - keep),
                ),
            )
        };
        let mut vel = sub(x, pos);
        // Colliders push the bone (the segment from its parent) out, then the bone keeps its length; true if they
        // moved it.
        let radius = world_radius(rig, world, k);
        let push = |x: &mut Vec3| {
            let mut hit = false;
            let listed = ch.colliders.iter().map(|&ci| ctx.placed[ci as usize]);
            let visiting = ctx
                .visitors
                .iter()
                .map(|&Reach { a, b, radius }| (Placed::Capsule { a, b, radius }, false));
            for (shape, inside) in listed.chain(visiting) {
                let pushed = collide(shape, inside, radius, parent, *x);
                if pushed != *x {
                    hit = true;
                    *x = add(parent, scale(normalize(sub(pushed, parent)), len));
                }
            }
            hit
        };
        if r < 1.0 {
            // Between fixed steps the SDK takes this (full) step and its collisions, then blends from the bone's last
            // full-step end (in bone lengths from the parent, not normalised) towards the result by
            // `r / (1 - pull (1 - r))` and normalises; limits apply after (fitted to its stored state, ADR 0074).
            let t = r / (1.0 - pull * (1.0 - r));
            let mut full = add(parent, scale(dir_or(sub(x, parent)), len));
            push(&mut full);
            let d = add(
                scale(sub(pos, parent), (1.0 - t) / len),
                scale(dir_or(sub(full, parent)), t),
            );
            x = add(parent, scale(dir_or(d), len));
        }
        if ch.limit != LimitKind::None {
            let reach = sub(x, parent);
            let (axis, across) = limit_axes(rig, world, turn[p], ch.limit_rotation, k, p);
            let d = limit(ch.limit, axis, across, rig.limit_a[k], rig.limit_b[k], normalize(reach));
            x = add(parent, scale(d, length(reach)));
        }
        x = add(parent, scale(normalize(sub(x, parent)), len));
        // A bone that ends this close to its (turned) rest direction snaps onto it; the velocity keeps its value.
        let now = normalize(sub(x, parent));
        if dot(now, dir) > 0.0 && dot(cross(now, dir), cross(now, dir)) < REST_SNAP {
            x = add(parent, scale(dir, len));
        }
        // A push slows the step's velocity by the collision friction (recorded, ADR 0070).
        if r >= 1.0 && push(&mut x) {
            vel = scale(vel, 1.0 - COLLISION_FRICTION);
        }
        ps.prev[k] = pos;
        ps.pos[k] = x;
        ps.vel[k] = vel;
        ps.rest[k] = b;
        // The bone's turn composes on its parent's, as the nodes' rotations do (twist included; ADR 0071).
        turn[k] = qnormalize(mul(from_to(dir_or(off), normalize(sub(x, parent))), turn[p]));
    }
    if let Some((g, target)) = ctx.grab {
        // The path from the first free ancestor down to the grabbed particle points straight at the hand.
        path.clear();
        let mut k = g as usize;
        while !rig.pinned[k] && !rig.fixed[k] {
            path.push(k);
            k = rig.parent[k] as usize;
        }
        for &k in path.iter().rev() {
            let p = rig.parent[k] as usize;
            let len = length(base(k));
            let to = sub(target, ps.pos[p]);
            let reach = if k == g as usize {
                // Not `clamp`, which panics if a bone's length is no number.
                (length(to).max(len * (1.0 - rig.max_squish[k]))).min(len * (1.0 + rig.max_stretch[k]))
            } else {
                len
            };
            ps.pos[k] = add(ps.pos[p], scale(normalize(to), reach));
            ps.prev[k] = ps.pos[k];
            ps.vel[k] = [0.0; 3];
        }
    }
    for k in range {
        if rig.parent[k] != NO_PARENT {
            ps.off[k] = sub(ps.pos[k], ps.pos[rig.parent[k] as usize]);
            ps.shown[k] = ps.off[k];
        }
    }
}

fn dir_or(v: Vec3) -> Vec3 {
    unit(v).unwrap_or([0.0, 1.0, 0.0])
}

/// Particle `k`'s limit frame (its Y and X): the parent node's animated rotation turned with the parent bone
/// (`turn`), swung in the parent's space so Y lies along the child's local direction, then by the limit rotation.
/// Below a mirrored scale it is the mirror image of that.
fn limit_axes(rig: &Rig, world: World, turn: Quat, limit_rotation: Quat, k: usize, p: usize) -> (Vec3, Vec3) {
    let node = rig.node[p].expect("limits apply below nodes");
    let at = world.place(node);
    let rot = at.pose.rot;
    let offset = |n| sub(world.poses[n as usize].pos, at.pose.pos);
    if at.shape.is_some() {
        let local = rig.node[k].map_or(Some(rig.endpoint[k]), |n| at.local(offset(n)));
        let frame = mul(
            from_to([0.0, 1.0, 0.0], dir_or(local.unwrap_or_default())),
            limit_rotation,
        );
        let axis = |v| normalize(rotate(turn, at.vector(rotate(frame, v))));
        return (axis([0.0, 1.0, 0.0]), axis([1.0, 0.0, 0.0]));
    }
    let local = match rig.node[k] {
        Some(n) => rotate(conj(rot), offset(n)),
        None => rig.endpoint[k],
    };
    let frame = mul(
        mul(mul(turn, rot), from_to([0.0, 1.0, 0.0], dir_or(local))),
        limit_rotation,
    );
    (rotate(frame, [0.0, 1.0, 0.0]), rotate(frame, [1.0, 0.0, 0.0]))
}

/// Direction `d` brought within a limit around `axis` (the limit frame's Y); `across` is the frame's X, which the
/// hinge and pitch turn about (yaw turns about the third axis). Angles in radians.
fn limit(kind: LimitKind, axis: Vec3, across: Vec3, a: f32, b: f32, d: Vec3) -> Vec3 {
    let mut x = sub(across, scale(axis, dot(across, axis)));
    if length(x) < 1e-6 {
        x = cross(
            axis,
            if axis[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            },
        );
    }
    let x = normalize(x);
    let z = cross(axis, x);
    let (along, px, pz) = (dot(d, axis), dot(d, x), dot(d, z));
    match kind {
        LimitKind::Hinge => {
            // Turning about X keeps the direction in the plane of the axis and Z.
            let angle = pz.atan2(along).clamp(-a, a);
            add(scale(axis, angle.cos()), scale(z, angle.sin()))
        }
        LimitKind::Polar => {
            // Yaw (about Z, travel along X) as a latitude, pitch (about X, travel along Z) as a longitude, each
            // clamped on its own.
            let yaw = px.clamp(-1.0, 1.0).asin().clamp(-b, b);
            let pitch = pz.atan2(along).clamp(-a, a);
            add(
                scale(add(scale(axis, pitch.cos()), scale(z, pitch.sin())), yaw.cos()),
                scale(x, yaw.sin()),
            )
        }
        _ => {
            let theta = along.clamp(-1.0, 1.0).acos();
            if theta <= a {
                return d;
            }
            let side = unit(add(scale(x, px), scale(z, pz))).unwrap_or(x);
            add(scale(axis, a.cos()), scale(side, a.sin()))
        }
    }
}

/// Bone end `x` (parent at `a`, bone radius `r`) pushed so the bone leaves a collider, or stays inside one: by the
/// depth at the bone's closest point, along that point's normal.
fn collide(shape: Placed, inside: bool, r: f32, a: Vec3, x: Vec3) -> Vec3 {
    match shape {
        Placed::Capsule { a: p, b: q, radius } => {
            if inside {
                // The bone point farthest from the core is an end: the tip. A bone fatter than the capsule has
                // negative room: the SDK puts the tip on the far side of the core (recorded, #90).
                let (c, _) = closest_on(p, q, x);
                let d = sub(x, c);
                let l = length(d);
                let room = radius - r;
                return if l > room { add(c, scale(dir_or(d), room)) } else { x };
            }
            let (on_bone, on_core) = closest_between(a, x, p, q);
            let d = sub(on_bone, on_core);
            let l = length(d);
            // Contact at the bone's start (its parent's end) does not push it (recorded, ADR 0070).
            if l >= radius + r || on_bone == a {
                return x;
            }
            add(x, scale(dir_or(d), radius + r - l))
        }
        Placed::Plane { point, normal } => {
            let (sa, sx) = (dot(sub(a, point), normal), dot(sub(x, point), normal));
            if inside {
                let m = sa.max(sx);
                if m > -r { sub(x, scale(normal, m + r)) } else { x }
            } else {
                let m = sa.min(sx);
                if m < r { add(x, scale(normal, r - m)) } else { x }
            }
        }
    }
}

/// The point of segment `p`-`q` closest to `x`, and its parameter.
fn closest_on(p: Vec3, q: Vec3, x: Vec3) -> (Vec3, f32) {
    let pq = sub(q, p);
    let n = dot(pq, pq);
    let t = if n > 1e-12 {
        (dot(sub(x, p), pq) / n).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (add(p, scale(pq, t)), t)
}

/// The closest points of segments `p1`-`q1` and `p2`-`q2` (Ericson, Real-Time Collision Detection 5.1.9).
fn closest_between(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> (Vec3, Vec3) {
    let (d1, d2, r) = (sub(q1, p1), sub(q2, p2), sub(p1, p2));
    let (a, e, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    if e <= 1e-12 {
        return (closest_on(p1, q1, p2).0, p2);
    }
    if a <= 1e-12 {
        return (p1, closest_on(p2, q2, p1).0);
    }
    let (c, b) = (dot(d1, r), dot(d1, d2));
    let den = a * e - b * b;
    let mut s = if den > 1e-12 {
        ((b * f - c * e) / den).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut t = (b * s + f) / e;
    if t < 0.0 {
        t = 0.0;
        s = (-c / a).clamp(0.0, 1.0);
    } else if t > 1.0 {
        t = 1.0;
        s = ((b - c) / a).clamp(0.0, 1.0);
    }
    (add(p1, scale(d1, s)), add(p2, scale(d2, t)))
}
