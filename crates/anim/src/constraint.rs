//! Constraints: ordered by dependency once when compiled, then evaluated in one pass over the local pose (ADR 0018).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use civbb_format::Document;
use civbb_format::constraint::{Constraint, ConstraintField, ConstraintKind, WorldUp};
use civbb_format::hierarchy::NodeIndex;
use civbb_format::math::{Quat, Transform, Vec3};

use crate::bind::on;
use civbb_core::math::{
    add, conj, cross, dot, euler_to_quat, from_to, mul, nlerp, qnormalize, quat_to_euler, rotate, scale, slerp, sub,
    unit,
};

/// An avatar's constraints in evaluation order: every constraint after those that move what it reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Constraints {
    parents: Vec<Option<NodeIndex>>,
    /// Every node's rest rotation, for the rest-relative kinds.
    rests: Vec<Quat>,
    /// The constraints, sorted.
    pub list: Vec<Constraint>,
    /// The nodes constraints read and their ancestors, parents first: the only ones placed in world space.
    placed: Vec<NodeIndex>,
    /// Per constraint, the placed nodes below its target, parents first: re-placed after it moves the target.
    below: Vec<Vec<NodeIndex>>,
    /// Per constraint in [`Document::constraints`] order, its place in `list`.
    index: Vec<usize>,
}

/// One island's constraint state: world placements reused between [`Constraints::evaluate`] calls, the values clips
/// animate and the world placements of frozen targets (ADR 0040).
#[derive(Clone, Debug, Default)]
pub struct Scratch {
    world: Vec<Place>,
    live: Vec<Live>,
    frozen: Vec<Option<Place>>,
}

/// What clips animate on one constraint, and its offsets once rebaked (ADR 0046).
#[derive(Clone, Debug, PartialEq)]
struct Live {
    weight: f32,
    active: bool,
    freeze: bool,
    sources: Vec<f32>,
    offsets: Offsets,
}

/// A constraint's offsets: its kind's offset (position, Euler degrees or scale factor; zero for the others) and its
/// sources' parent offsets.
#[derive(Clone, Debug, PartialEq)]
struct Offsets {
    kind: Vec3,
    sources: Vec<Transform>,
}

impl Offsets {
    fn of(c: &Constraint) -> Self {
        let kind = match c.kind {
            ConstraintKind::Position { offset }
            | ConstraintKind::Rotation { offset }
            | ConstraintKind::Scale { offset }
            | ConstraintKind::Aim { offset, .. }
            | ConstraintKind::LookAt { offset, .. } => offset,
            _ => [0.0; 3],
        };
        Self {
            kind,
            sources: c.sources.iter().map(|s| s.offset).collect(),
        }
    }
}

impl Constraints {
    /// Sorts a validated avatar's constraints. A constraint runs after every constraint whose target is (or is an
    /// ancestor of) a node it reads: its sources, its up node, its target. Ties and cycles keep list order.
    pub fn new(avatar: &Document) -> Self {
        let parents: Vec<Option<NodeIndex>> = avatar.hierarchy.nodes.iter().map(|n| n.parent).collect();
        let list = &avatar.constraints;
        let mut by_target: HashMap<NodeIndex, Vec<usize>> = HashMap::new();
        for (i, c) in list.iter().enumerate() {
            by_target.entry(c.target).or_default().push(i);
        }
        let mut after: Vec<Vec<usize>> = vec![Vec::new(); list.len()];
        let mut waits = vec![0usize; list.len()];
        for (b, c) in list.iter().enumerate() {
            let mut before = Vec::new();
            for (read, own) in reads(c) {
                let mut n = Some(read);
                while let Some(node) = n {
                    for &a in by_target.get(&node).into_iter().flatten() {
                        // A constraint on the same target runs after the earlier ones only.
                        if a != b && !(own && node == c.target && a > b) {
                            before.push(a);
                        }
                    }
                    n = parents[node as usize];
                }
            }
            before.sort_unstable();
            before.dedup();
            waits[b] = before.len();
            for a in before {
                after[a].push(b);
            }
        }

        let mut ready: BinaryHeap<Reverse<usize>> = (0..list.len()).filter(|&i| waits[i] == 0).map(Reverse).collect();
        let mut done = vec![false; list.len()];
        let mut order = Vec::with_capacity(list.len());
        while order.len() < list.len() {
            // A cycle leaves nothing ready: take the earliest remaining constraint.
            let i = match ready.pop() {
                Some(Reverse(i)) if !done[i] => i,
                Some(_) => continue,
                None => (0..list.len()).find(|&i| !done[i]).expect("constraints remain"),
            };
            done[i] = true;
            order.push(i);
            for &b in &after[i] {
                waits[b] = waits[b].saturating_sub(1);
                if waits[b] == 0 && !done[b] {
                    ready.push(Reverse(b));
                }
            }
        }
        let mut index = vec![0; list.len()];
        for (k, &i) in order.iter().enumerate() {
            index[i] = k;
        }
        let list: Vec<Constraint> = order.into_iter().map(|i| list[i].clone()).collect();
        let mut needed = vec![false; parents.len()];
        for (read, _) in list.iter().flat_map(reads) {
            let mut n = Some(read);
            while let Some(node) = n.filter(|&n| !needed[n as usize]) {
                needed[node as usize] = true;
                n = parents[node as usize];
            }
        }
        let placed: Vec<NodeIndex> = (0..parents.len() as NodeIndex)
            .filter(|&i| needed[i as usize])
            .collect();
        let below = list
            .iter()
            .map(|c| {
                let mut inside = vec![false; parents.len()];
                inside[c.target as usize] = true;
                let mut out = Vec::new();
                for &i in placed.iter().filter(|&&i| i > c.target) {
                    if parents[i as usize].is_some_and(|p| inside[p as usize]) {
                        inside[i as usize] = true;
                        out.push(i);
                    }
                }
                out
            })
            .collect();
        Self {
            parents,
            rests: avatar.hierarchy.nodes.iter().map(|n| n.rest.rotation).collect(),
            list,
            placed,
            below,
            index,
        }
    }

    /// Sets an animated field of constraint `i` ([`Document::constraints`] order) for one island (ADR 0040). Flags are
    /// on as [`on`] says.
    pub fn set(&self, scratch: &mut Scratch, i: u32, field: ConstraintField, value: f32) {
        self.ready(scratch);
        let Some(&k) = self.index.get(i as usize) else {
            return;
        };
        let l = &mut scratch.live[k];
        match field {
            ConstraintField::Weight => l.weight = value,
            ConstraintField::Active => l.active = on(value),
            ConstraintField::SourceWeight { source: s } => {
                if let Some(w) = l.sources.get_mut(s as usize) {
                    *w = value;
                }
            }
            ConstraintField::Freeze => l.freeze = on(value),
        }
    }

    /// Fills an island's animated values from the stored ones on first use.
    fn ready(&self, scratch: &mut Scratch) {
        if scratch.live.len() != self.list.len() {
            scratch.live = (self.list.iter())
                .map(|c| Live {
                    weight: c.weight,
                    active: c.active,
                    freeze: c.options.freeze,
                    sources: c.sources.iter().map(|s| s.weight).collect(),
                    offsets: Offsets::of(c),
                })
                .collect();
            scratch.frozen = vec![None; self.list.len()];
        }
    }

    /// Applies every constraint in order to `locals`, the animated local pose of every node.
    pub fn evaluate(&self, locals: &mut [Transform], scratch: &mut Scratch) {
        if self.list.is_empty() {
            return;
        }
        self.ready(scratch);
        let Scratch { world, live, frozen } = scratch;
        world.resize(locals.len(), Place::IDENTITY);
        let place = |world: &mut Vec<Place>, locals: &[Transform], i: NodeIndex| {
            let i = i as usize;
            let parent = self.parents[i].map_or(Place::IDENTITY, |p| world[p as usize]);
            world[i] = parent.then(&locals[i]);
        };
        for &i in &self.placed {
            place(world, locals, i);
        }
        for (k, (c, below)) in self.list.iter().zip(&self.below).enumerate() {
            let t = c.target as usize;
            let parent = self.parents[t].map_or(Place::IDENTITY, |p| world[p as usize]);
            let local = |n: NodeIndex| Place::of(&locals[n as usize]);
            let in_world = |n: NodeIndex| world[n as usize];
            // The sources' local values, written as the target's local value, for Solve In Local Space.
            let (read, space): (&dyn Fn(NodeIndex) -> Place, Place) = if c.options.local_space {
                (&local, Place::IDENTITY)
            } else {
                (&in_world, parent)
            };
            let l = &mut live[k];
            // Unfreezing: the placement is dropped and, with rebaking, the offsets that keep the target where it is
            // now replace the old ones on this island.
            if !l.freeze
                && frozen[k].take().is_some()
                && l.active
                && c.options.rebake
                && let Some(offsets) = bake(c, l, read, &space, &locals[t])
            {
                l.offsets = offsets;
            }
            let l = &live[k];
            let solved = if l.active {
                solve(c, l, read, &space, locals, &self.rests)
            } else {
                None
            };
            let new = if l.active && l.freeze {
                let held = *frozen[k].get_or_insert_with(|| parent.then(&locals[t]));
                Some(hold(c, &parent, &held, &locals[t]))
            } else {
                solved
            };
            let Some(new) = new else {
                continue;
            };
            locals[t] = new;
            world[t] = parent.then(&new);
            for &i in below {
                place(world, locals, i);
            }
        }
    }
}

/// The nodes a constraint reads in world space, each flagged when it is the constraint's own target.
fn reads(c: &Constraint) -> impl Iterator<Item = (NodeIndex, bool)> + '_ {
    let up = match c.kind {
        ConstraintKind::Aim {
            world_up: WorldUp::ObjectUp { node: n } | WorldUp::ObjectRotationUp { node: n, up: _ },
            ..
        } => Some(n),
        ConstraintKind::LookAt { world_up_node, .. } => world_up_node,
        _ => None,
    };
    let sources = c.sources.iter().map(|s| (s.node, false));
    sources.chain(up.map(|n| (n, false))).chain([(c.target, true)])
}

/// A world placement with per-axis scale, composed like Unity's `lossyScale` (no shear).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    pos: Vec3,
    rot: Quat,
    scale: Vec3,
}

impl Place {
    const IDENTITY: Self = Self {
        pos: [0.0; 3],
        rot: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
    };

    fn of(t: &Transform) -> Self {
        Self {
            pos: t.translation,
            rot: t.rotation,
            scale: t.scale,
        }
    }

    fn then(&self, l: &Transform) -> Self {
        Self {
            pos: add(self.pos, rotate(self.rot, mul3(l.translation, self.scale))),
            rot: mul(self.rot, l.rotation),
            scale: mul3(self.scale, l.scale),
        }
    }

    /// A world point in this placement's local space; axes with zero scale keep `fallback`.
    fn local_point(&self, p: Vec3, fallback: Vec3) -> Vec3 {
        div3(rotate(conj(self.rot), sub(p, self.pos)), self.scale, fallback)
    }
}

/// The constrained local transform with an island's animated values `l`, or `None` to leave the node as animated.
/// `place` gives a node's placement in `parent`'s space (world, or local for *Solve In Local Space*).
fn solve(
    c: &Constraint,
    l: &Live,
    place: &dyn Fn(NodeIndex) -> Place,
    parent: &Place,
    locals: &[Transform],
    rests: &[Quat],
) -> Option<Transform> {
    if c.sources.is_empty() {
        return None;
    }
    let cur = &locals[c.target as usize];
    let total: f32 = l.sources.iter().map(|w| w.max(0.0)).sum();
    let mut out = *cur;
    if total <= 0.0 {
        // No source weight: the at-rest values.
        match c.kind {
            ConstraintKind::Position { .. } => out.translation = pick(c.axes, c.rest.translation, cur.translation),
            ConstraintKind::Scale { .. } => out.scale = pick(c.axes, c.rest.scale, cur.scale),
            ConstraintKind::Parent { rotation_axes } => {
                out.translation = pick(c.axes, c.rest.translation, cur.translation);
                out.rotation = pick_rotation(rotation_axes, c.rest.rotation, cur.rotation);
            }
            _ => out.rotation = pick_rotation(c.axes, c.rest.rotation, cur.rotation),
        }
        return Some(out);
    }
    let w = l.weight.clamp(0.0, 1.0);
    let weighted = || {
        c.sources
            .iter()
            .zip(&l.sources)
            .map(|(s, sw)| (place(s.node), sw.max(0.0)))
    };
    let average = |points: &mut dyn Iterator<Item = (Vec3, f32)>| mean(points, total);
    let local_rotation = |q: Quat, offset: Vec3| mul(mul(conj(parent.rot), q), euler_to_quat(offset));
    // The rotation a constraint gives, weighted from rest, with unconstrained axes left as animated.
    let rotated = |q: Quat, axes: [bool; 3]| pick_rotation(axes, nlerp(c.rest.rotation, q, w), cur.rotation);
    let me = parent.then(cur).pos;
    let offset = l.offsets.kind;

    match c.kind {
        ConstraintKind::Position { .. } => {
            let p = average(&mut weighted().map(|(s, sw)| (s.pos, sw)));
            let local = add(parent.local_point(p, cur.translation), offset);
            out.translation = pick(c.axes, lerp(c.rest.translation, local, w), cur.translation);
        }
        ConstraintKind::Rotation { .. } => {
            let q = blend(&mut weighted().map(|(s, sw)| (s.rot, sw)), total);
            out.rotation = rotated(local_rotation(q, offset), c.axes);
        }
        ConstraintKind::Scale { .. } => {
            let local = mul3(
                div3(mean_scale(&mut weighted(), total), parent.scale, cur.scale),
                scaled(l, offset),
            );
            out.scale = pick(c.axes, lerp(c.rest.scale, local, w), cur.scale);
        }
        ConstraintKind::Parent { rotation_axes } => {
            let held = || {
                (c.sources.iter().zip(&l.sources).zip(&l.offsets.sources)).map(|((s, sw), o)| {
                    let p = place(s.node);
                    let pos = add(p.pos, rotate(p.rot, o.translation));
                    (pos, mul(p.rot, o.rotation), sw.max(0.0))
                })
            };
            let p = average(&mut held().map(|(pos, _, sw)| (pos, sw)));
            let q = blend(&mut held().map(|(_, q, sw)| (q, sw)), total);
            let local = parent.local_point(p, cur.translation);
            out.translation = pick(c.axes, lerp(c.rest.translation, local, w), cur.translation);
            out.rotation = rotated(local_rotation(q, [0.0; 3]), rotation_axes);
        }
        ConstraintKind::Aim { .. } | ConstraintKind::LookAt { .. } => {
            let goal = average(&mut weighted().map(|(s, sw)| (s.pos, sw)));
            let q = aimed(&c.kind, place, me, goal)?;
            let axes = if matches!(c.kind, ConstraintKind::Aim { .. }) {
                c.axes
            } else {
                [true; 3]
            };
            out.rotation = rotated(local_rotation(q, offset), axes);
        }
        ConstraintKind::RestRotation | ConstraintKind::RestRoll { .. } => {
            let s = c.sources[0].node as usize;
            let (dr, sr) = (c.rest.rotation, rests[s]);
            let mut delta = mul(conj(sr), locals[s].rotation);
            if let ConstraintKind::RestRoll { axis } = c.kind {
                // The change in the source's parent space, then in the target's rest space, then its twist.
                let in_parent = mul(mul(sr, delta), conj(sr));
                delta = mul(mul(conj(dr), in_parent), dr);
                let axis = unit(axis)?;
                let swing = from_to(axis, unit(rotate(delta, axis))?);
                delta = mul(conj(swing), delta);
            }
            out.rotation = slerp(dr, mul(dr, delta), w);
        }
        ConstraintKind::RestAim { axis } => {
            let dr = c.rest.rotation;
            let from = unit(rotate(mul(parent.rot, dr), axis))?;
            let to = unit(sub(place(c.sources[0].node).pos, me))?;
            let turn = mul(mul(conj(parent.rot), from_to(from, to)), parent.rot);
            out.rotation = slerp(dr, mul(turn, dr), w);
        }
    }
    Some(out)
}

/// Aim and look-at: the world rotation that points from `me` at `goal`, before the offset.
fn aimed(kind: &ConstraintKind, place: &dyn Fn(NodeIndex) -> Place, me: Vec3, goal: Vec3) -> Option<Quat> {
    match *kind {
        ConstraintKind::Aim {
            aim_axis,
            up_axis,
            world_up,
            ..
        } => {
            let up = match world_up {
                WorldUp::SceneUp => Some([0.0, 1.0, 0.0]),
                WorldUp::Vector { up: v } => Some(v),
                WorldUp::ObjectUp { node: n } => Some(sub(place(n).pos, me)),
                WorldUp::ObjectRotationUp { node: n, up: v } => Some(rotate(place(n).rot, v)),
                WorldUp::None => None,
            };
            aim(aim_axis, up_axis, sub(goal, me), up)
        }
        ConstraintKind::LookAt {
            roll, world_up_node, ..
        } => {
            let up = world_up_node.map_or([0.0, 1.0, 0.0], |n| sub(place(n).pos, me));
            let q = aim([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], sub(goal, me), Some(up))?;
            Some(mul(q, euler_to_quat([0.0, 0.0, -roll])))
        }
        _ => None,
    }
}

/// The offsets with which `c` gives the target its current local values `cur` (*Rebake Offsets When Unfrozen*, ADR
/// 0046); `None` without source weight or for the VRM kinds. `place` and `parent` as for [`solve`].
fn bake(
    c: &Constraint,
    l: &Live,
    place: &dyn Fn(NodeIndex) -> Place,
    parent: &Place,
    cur: &Transform,
) -> Option<Offsets> {
    let total: f32 = l.sources.iter().map(|w| w.max(0.0)).sum();
    if c.sources.is_empty() || total <= 0.0 {
        return None;
    }
    let weighted = || {
        c.sources
            .iter()
            .zip(&l.sources)
            .map(|(s, sw)| (place(s.node), sw.max(0.0)))
    };
    let goal = || mean(&mut weighted().map(|(s, sw)| (s.pos, sw)), total);
    let me = parent.then(cur);
    // The Euler offset that turns world rotation `q` into the target's local rotation.
    let turn = |q: Quat| quat_to_euler(mul(conj(mul(conj(parent.rot), q)), cur.rotation));
    let mut out = l.offsets.clone();
    match c.kind {
        ConstraintKind::Position { .. } => out.kind = sub(cur.translation, parent.local_point(goal(), cur.translation)),
        ConstraintKind::Rotation { .. } => out.kind = turn(blend(&mut weighted().map(|(s, sw)| (s.rot, sw)), total)),
        ConstraintKind::Scale { .. } => {
            // The SDK divides by the product of the weighted sources' scales, not by their blend.
            let product = (weighted().filter(|&(_, sw)| sw > 0.0)).fold([1.0; 3], |acc, (s, _)| mul3(acc, s.scale));
            out.kind = div3(mul3(cur.scale, parent.scale), product, out.kind);
        }
        ConstraintKind::Parent { .. } => {
            // One translation from the sources' mean position, turned into each source's frame.
            let shift = sub(me.pos, goal());
            for (o, s) in out.sources.iter_mut().zip(&c.sources) {
                let p = place(s.node);
                o.translation = rotate(conj(p.rot), shift);
                o.rotation = mul(conj(p.rot), me.rot);
            }
        }
        ConstraintKind::Aim { .. } | ConstraintKind::LookAt { .. } => {
            out.kind = turn(aimed(&c.kind, place, me.pos, goal())?)
        }
        _ => return None,
    }
    Some(out)
}

/// The factor a scale offset applies, as recorded from the VRChat SDK (ADR 0046): the offset to the power of the
/// number of weighted sources over their total weight, plus one per unweighted source when only one has weight. That
/// is the offset itself for one source of weight 1.
fn scaled(l: &Live, offset: Vec3) -> Vec3 {
    let n = (l.sources.iter()).filter(|&&w| w > 0.0).count();
    let total: f32 = l.sources.iter().map(|w| w.max(0.0)).sum();
    let zeros = if n == 1 { l.sources.len() - n } else { 0 };
    offset.map(|f| f.powf(n as f32 / total + zeros as f32))
}

/// The weighted mean of `points`.
fn mean(points: &mut dyn Iterator<Item = (Vec3, f32)>, total: f32) -> Vec3 {
    let sum = points.fold([0.0; 3], |acc, (p, sw)| add(acc, scale(p, sw)));
    scale(sum, 1.0 / total)
}

/// The weighted geometric mean of the placements' scales.
fn mean_scale(places: &mut dyn Iterator<Item = (Place, f32)>, total: f32) -> Vec3 {
    let log = places.fold([0.0; 3], |acc, (s, sw)| {
        add(acc, scale(s.scale.map(|x| x.max(f32::MIN_POSITIVE).ln()), sw))
    });
    scale(log, 1.0 / total).map(f32::exp)
}

/// The local transform that keeps a frozen target at `held` (a world placement) on the parts its constraint
/// constrains; the others stay as animated (ADR 0040).
fn hold(c: &Constraint, parent: &Place, held: &Place, cur: &Transform) -> Transform {
    let translation = parent.local_point(held.pos, cur.translation);
    let rotation = mul(conj(parent.rot), held.rot);
    let mut out = *cur;
    match c.kind {
        ConstraintKind::Position { .. } => out.translation = pick(c.axes, translation, cur.translation),
        ConstraintKind::Scale { .. } => {
            out.scale = pick(c.axes, div3(held.scale, parent.scale, cur.scale), cur.scale);
        }
        ConstraintKind::Parent { rotation_axes } => {
            out.translation = pick(c.axes, translation, cur.translation);
            out.rotation = pick_rotation(rotation_axes, rotation, cur.rotation);
        }
        ConstraintKind::Rotation { .. } | ConstraintKind::Aim { .. } => {
            out.rotation = pick_rotation(c.axes, rotation, cur.rotation);
        }
        ConstraintKind::LookAt { .. }
        | ConstraintKind::RestRotation
        | ConstraintKind::RestRoll { .. }
        | ConstraintKind::RestAim { .. } => out.rotation = rotation,
    }
    out
}

/// Unity's source rotation blend: from the first source with weight, nlerp towards each later one by its share of
/// the total weight.
fn blend(sources: &mut dyn Iterator<Item = (Quat, f32)>, total: f32) -> Quat {
    let mut acc: Option<Quat> = None;
    for (q, w) in sources.filter(|&(_, w)| w > 0.0) {
        acc = Some(acc.map_or(q, |a| nlerp(a, q, w / total)));
    }
    acc.unwrap_or([0.0, 0.0, 0.0, 1.0])
}

/// The world rotation turning local `axis` onto `dir` with local `up_axis` as close to `up` as possible; without
/// `up`, the shortest turn from the identity. `None` when `dir` is zero.
fn aim(axis: Vec3, up_axis: Vec3, dir: Vec3, up: Option<Vec3>) -> Option<Quat> {
    let dir = unit(dir)?;
    let axis = unit(axis)?;
    let framed = up.and_then(|u| Some(mul(frame(dir, u)?, conj(frame(axis, up_axis)?))));
    Some(framed.unwrap_or_else(|| from_to(axis, dir)))
}

/// The rotation whose X, Y and Z columns are `f`, `u` made perpendicular to `f`, and `f × u`; `None` when they are
/// parallel.
fn frame(f: Vec3, u: Vec3) -> Option<Quat> {
    let u = unit(sub(u, scale(f, dot(u, f))))?;
    let z = cross(f, u);
    let (m00, m10, m20) = (f[0], f[1], f[2]);
    let (m01, m11, m21) = (u[0], u[1], u[2]);
    let (m02, m12, m22) = (z[0], z[1], z[2]);
    let tr = m00 + m11 + m22;
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s]
    };
    Some(qnormalize(q))
}

/// `v` on constrained axes, `cur` on the others.
fn pick(axes: [bool; 3], v: Vec3, cur: Vec3) -> Vec3 {
    std::array::from_fn(|k| if axes[k] { v[k] } else { cur[k] })
}

/// `q`'s Euler angles on constrained axes, `cur`'s on the others.
fn pick_rotation(axes: [bool; 3], q: Quat, cur: Quat) -> Quat {
    if axes == [true; 3] {
        return q;
    }
    euler_to_quat(pick(axes, quat_to_euler(q), quat_to_euler(cur)))
}

fn mul3(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|k| a[k] * b[k])
}

/// `a / b` per axis; zero divisors keep `fallback`.
fn div3(a: Vec3, b: Vec3, fallback: Vec3) -> Vec3 {
    std::array::from_fn(|k| if b[k] != 0.0 { a[k] / b[k] } else { fallback[k] })
}

fn lerp(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}
