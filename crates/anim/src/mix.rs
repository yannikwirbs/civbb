//! Layer pose mixing: weighted sources, Write Defaults fill, override and additive layers, masks (ADRs 0008 to 0010, 0185).

use civbb_format::animator::{LayerBlending, State, StateIndex, Unwritten};
use civbb_format::math::Quat;

use crate::bind::{Slot, Target};
use crate::controller::Controller;
use crate::machine::{From, LayerRun, Playing};
use crate::motion::{self, Leaf, Phase};
use civbb_core::math::{conj, mul, qnormalize, rotate};

const IDENTITY: Quat = [0.0, 0.0, 0.0, 1.0];

/// What a layer finds in its group: the pose of the layers below it and the group's last one.
pub(crate) struct Under<'a> {
    pub(crate) pose: &'a [f32],
    /// Slots the layers below wrote; the others of `pose` are at their defaults.
    pub(crate) written: &'a [bool],
    pub(crate) last: &'a [f32],
    /// A layer below wrote every slot that can be held.
    pub(crate) held: bool,
}

/// What a layer wrote last: a state with Write Defaults off and no motion plays it, and an interrupted cross-fade goes
/// on from it.
#[derive(Clone)]
pub(crate) struct Memory {
    val: Vec<f32>,
    slots: Vec<Slot>,
}

impl Memory {
    pub(crate) fn new(defaults: &[f32]) -> Self {
        Self {
            val: defaults.to_vec(),
            slots: Vec::with_capacity(defaults.len()),
        }
    }

    /// The layer's last values, for an interruption snapshot.
    pub(crate) fn snapshot(&self) -> Vec<(Slot, f32)> {
        self.slots.iter().map(|&s| (s, self.val[s as usize])).collect()
    }
}

/// Scratch buffers for evaluating one layer at a time.
#[derive(Clone)]
pub(crate) struct Mixer {
    /// Weighted sum of (value - default) per slot; additive layers: of (value - reference pose's value). For a
    /// material the heaviest source's value.
    acc: Vec<f32>,
    /// Weight of the sources that animate the slot; of a material the heaviest one's.
    weight: Vec<f32>,
    /// Weight of Write Defaults off sources that animate the slot; the rest of their weight holds the input.
    held: Vec<f32>,
    /// Layer values (override) or deltas (additive) of the written slots.
    val: Vec<f32>,
    mark: Vec<bool>,
    written: Vec<Slot>,
    sample: Vec<f32>,
    base: Vec<f32>,
    leaves: Vec<Leaf>,
    /// Weight of the sources that pass the layers below through.
    passing: f32,
}

/// What a source does to slots it does not animate (recorded, ADR 0185).
#[derive(Clone, Copy, PartialEq)]
enum Fill {
    /// Write Defaults on: the default.
    Rest,
    /// Write Defaults off: what the layers below wrote, else the group's last value.
    Hold,
    /// Write Defaults on, no motion: what the layers below give.
    Below,
    /// Write Defaults off, no motion: what the layer wrote last.
    Frozen,
}

impl Fill {
    fn of(s: &State) -> Self {
        match (s.unwritten, s.motion.is_some()) {
            (Unwritten::Rest, true) => Fill::Rest,
            (Unwritten::Hold, true) => Fill::Hold,
            (Unwritten::Rest, false) => Fill::Below,
            (Unwritten::Hold, false) => Fill::Frozen,
        }
    }
}

impl Mixer {
    pub(crate) fn new(slots: usize) -> Self {
        Self {
            acc: vec![0.0; slots],
            weight: vec![0.0; slots],
            held: vec![0.0; slots],
            val: vec![0.0; slots],
            mark: vec![false; slots],
            written: Vec::with_capacity(slots),
            sample: vec![0.0; slots],
            base: vec![0.0; slots],
            leaves: Vec::new(),
            passing: 0.0,
        }
    }

    /// Evaluates layer `li` over `under` into `val`, for every slot a source with weight above 0 animates and, when a
    /// Write Defaults off motion plays, every other slot too; returns whether it holds those. What a source gives the
    /// slots it does not animate is its [`Fill`]; clip weight short of 1 goes to the default.
    pub(crate) fn layer(
        &mut self,
        c: &Controller,
        li: usize,
        run: &LayerRun,
        params: &[f32],
        under: &Under,
        memory: Option<&Memory>,
    ) -> bool {
        for &s in &self.written {
            self.acc[s as usize] = 0.0;
            self.weight[s as usize] = 0.0;
            self.held[s as usize] = 0.0;
            self.mark[s as usize] = false;
        }
        self.written.clear();
        let additive = c.animator.layers[li].blending == LayerBlending::Additive;
        let defaults = c.rest(c.animator.layers[li].group as usize);
        let states = &c.animator.layers[li].state_machine.states;
        let progress = run.active.map_or(0.0, |a| a.progress.clamp(0.0, 1.0));
        let source = |f: &'_ From, left: StateIndex| match f {
            From::State(p) => (Src::State(*p), Fill::of(&states[p.state as usize])),
            // A snapshot keeps the Write Defaults of the state it was taken in.
            From::Snapshot(_) => (Src::Snapshot, Fill::of(&states[left as usize])),
        };
        let mut from = &run.from;
        let to = run
            .active
            .map(|a| (Src::State(a.to), Fill::of(&states[a.to.state as usize])));
        let mut sources = [
            Some((1.0 - progress, source(from, run.current))),
            to.map(|t| (progress, t)),
        ];
        // The first layer of a group has nothing below: a motionless Write Defaults on state leaves the other source
        // alone, whatever its weight, also in the update in which the transition ends.
        if c.first_in_group[li] {
            let below = |s: &Option<(f32, (Src, Fill))>| matches!(s, Some((_, (Src::State(_), Fill::Below))));
            match (below(&sources[0]), &sources[1], &run.past) {
                (true, Some((_, t)), _) => sources = [None, Some((1.0, *t))],
                (true, None, Some((past, left))) => {
                    from = past;
                    sources[0] = Some((1.0, source(past, *left)));
                }
                (false, ..) if below(&sources[1]) => sources = [Some((1.0, source(from, run.current))), None],
                _ => {}
            }
        }
        // Weight of the sources that hold and of those that pass the layers below through; `off` counts the clips' own
        // weights, which the slots they animate feed back.
        let (mut off, mut holding, mut passing, mut rest) = (0.0, 0.0, 0.0, 0.0);
        let mut frozen = false;
        for (ws, (src, fill)) in sources.into_iter().flatten() {
            if ws <= 0.0 {
                continue;
            }
            let hold = if fill == Fill::Hold && !additive { ws } else { 0.0 };
            holding += hold;
            match fill {
                Fill::Rest => rest += ws,
                Fill::Below => passing += ws,
                Fill::Hold | Fill::Frozen => {}
            }
            match src {
                Src::Snapshot => {
                    let From::Snapshot(snap) = from else { unreachable!() };
                    off += hold;
                    for &(s, v) in snap {
                        self.give(c, s, ws, v, reference(c, defaults, s as usize, additive));
                        self.held[s as usize] += hold;
                    }
                }
                Src::State(_) if fill == Fill::Frozen => {
                    frozen = true;
                    let m = memory.expect("a layer with such a state has a memory");
                    for &s in &m.slots {
                        self.give(
                            c,
                            s,
                            ws,
                            m.val[s as usize],
                            reference(c, defaults, s as usize, additive),
                        );
                    }
                }
                Src::State(p) => {
                    let state = &states[p.state as usize];
                    self.leaves.clear();
                    if let Some(m) = &state.motion {
                        motion::leaves(m, &c.bound.clips, params, phase(state, &p, params), &mut self.leaves);
                    }
                    let total: f32 = self.leaves.iter().map(|l| l.weight).sum();
                    off += hold * if self.leaves.is_empty() { 1.0 } else { total };
                    for k in 0..self.leaves.len() {
                        let leaf = self.leaves[k];
                        self.leaf(c, defaults, leaf, ws * leaf.weight, hold * leaf.weight, additive);
                    }
                }
            }
        }
        self.passing = passing;
        let passing = if additive { 0.0 } else { passing };
        // A source with muscles writes the whole human pose, and so does a frozen one, whatever it wrote (ADR 0262).
        let muscle = |s: &Slot| matches!(c.bound.bindings.targets[*s as usize], Target::Muscle(_));
        if !c.poses[li].is_empty() && (frozen || self.written.iter().any(muscle)) {
            for &s in &c.poses[li] {
                self.add(s, 0.0);
            }
        }
        // Holding what a layer below holds already changes nothing, unless a state with Write Defaults on or a frozen
        // one mixes in, or the layer has to remember it.
        let animated = self.written.len();
        let mixed = rest > 0.0 || holding + passing < 1.0;
        if holding > 0.0 && (!under.held || mixed || c.freezes[li]) {
            for s in 0..defaults.len() {
                if !self.mark[s] && !c.human[s] {
                    self.written.push(s as Slot);
                }
            }
        }
        // What holding gives slot `s`.
        let hold = |s: usize| match () {
            () if c.human[s] => defaults[s],
            () if under.written[s] => under.pose[s],
            () => under.last[s],
        };
        for i in 0..self.written.len() {
            let s = self.written[i] as usize;
            if c.rot[s] > 1 {
                continue;
            }
            let n = if c.rot[s] == 1 { 4 } else { 1 };
            if i >= animated {
                // Nothing animates it: exact when it is only held.
                if holding == 1.0 {
                    (s..s + n).for_each(|k| self.val[k] = hold(k));
                    continue;
                }
                off = holding;
            }
            let keep = off - self.held[s];
            if c.material[s] {
                self.val[s] = if self.weight[s] >= keep { self.acc[s] } else { hold(s) };
                continue;
            }
            // The default fills up what is missing to a weight of 1, but takes nothing off above it, as the clips of a
            // direct tree add up (recorded, ADR 0205).
            let above = (self.weight[s] + keep + passing - 1.0).max(0.0);
            if n == 4 {
                let d = quat(defaults, s);
                let kept = align(std::array::from_fn(|k| hold(s + k)), d);
                let below = align(quat(under.pose, s), d);
                let q: [f32; 4] = std::array::from_fn(|k| {
                    if additive {
                        IDENTITY[k] + self.acc[s + k]
                    } else {
                        d[k] + self.acc[s + k] + keep * (kept[k] - d[k]) + passing * (below[k] - d[k]) + above * d[k]
                    }
                });
                self.val[s..s + 4].copy_from_slice(&qnormalize(q));
            } else {
                let d = defaults[s];
                self.val[s] = if additive {
                    self.acc[s]
                } else {
                    d + self.acc[s] + keep * (hold(s) - d) + passing * (under.pose[s] - d) + above * d
                };
            }
        }
        self.written[animated..]
            .iter()
            .for_each(|&s| self.mark[s as usize] = true);
        holding > 0.0
    }

    /// Keeps the evaluated layer for the states that freeze it.
    pub(crate) fn remember(&self, m: &mut Memory) {
        m.slots.clone_from(&self.written);
        for &s in &self.written {
            m.val[s as usize] = self.val[s as usize];
        }
    }

    /// Adds one clip at weight `w`: its values relative to the default, or to its reference pose (additive).
    /// `hold` is its weight if its state has Write Defaults off.
    fn leaf(&mut self, c: &Controller, defaults: &[f32], leaf: Leaf, w: f32, hold: f32, additive: bool) {
        let clip = &c.bound.clips[leaf.clip as usize];
        clip.sample(leaf.time, &mut self.sample);
        if additive {
            clip.sample(clip.reference, &mut self.base);
        }
        let mut i = 0;
        while i < clip.slots.len() {
            let s = clip.slots[i];
            let su = s as usize;
            if c.rot[su] == 1 {
                let q = quat(&self.sample, su);
                let d = if additive {
                    align(mul(conj(quat(&self.base, su)), q), IDENTITY)
                } else {
                    align(q, quat(defaults, su))
                };
                let reference = if additive { IDENTITY } else { quat(defaults, su) };
                for k in 0..4 {
                    self.add(s + k as Slot, w * (d[k] - reference[k]));
                }
                self.weight[su] += w;
                self.held[su] += hold;
                i += 4;
            } else if additive && c.bound.bindings.targets[su] == Target::Body(0) {
                // How far the body moves along its own axes in the reference pose (recorded, ADR 0205).
                let by = std::array::from_fn(|k| self.sample[su + k] - self.base[su + k]);
                let by = rotate(conj(quat(&self.base, su + 3)), by);
                for (k, v) in by.into_iter().enumerate() {
                    self.add(s + k as Slot, w * v);
                }
                i += 3;
            } else {
                // A mirrored muscle goes to its counterpart, signed (ADR 0060); other slots stay.
                let (to, sign) = if leaf.mirror { c.mirror[su] } else { (s, 1.0) };
                let reference = if additive {
                    sign * self.base[su]
                } else {
                    defaults[to as usize]
                };
                self.give(c, to, w, sign * self.sample[su], reference);
                self.held[to as usize] += hold;
                i += 1;
            }
        }
    }

    fn add(&mut self, s: Slot, v: f32) {
        self.write(s);
        self.acc[s as usize] += v;
    }

    /// Adds a source's `value` for a slot, relative to `reference`, at weight `w`; of materials the first of the
    /// heaviest counts alone.
    fn give(&mut self, c: &Controller, s: Slot, w: f32, value: f32, reference: f32) {
        let su = s as usize;
        if !c.material[su] {
            self.add(s, w * (value - reference));
            self.weight[su] += w;
            return;
        }
        self.write(s);
        if w > self.weight[su] {
            (self.weight[su], self.acc[su]) = (w, value);
        }
    }

    fn write(&mut self, s: Slot) {
        if !self.mark[s as usize] {
            self.mark[s as usize] = true;
            self.written.push(s);
        }
    }

    /// Puts the evaluated layer on `pose` at `weight`, within its mask; marks written slots.
    pub(crate) fn apply(&self, c: &Controller, li: usize, weight: f32, pose: &mut [f32], written: &mut [bool]) {
        let additive = c.animator.layers[li].blending == LayerBlending::Additive;
        let mask = c.masks[li].as_deref();
        for &s in &self.written {
            let su = s as usize;
            // A rotation goes with its first slot; masks list nodes, so its slots pass together.
            if c.rot[su] > 1 || mask.is_some_and(|m| !m[su]) {
                continue;
            }
            // A motionless Write Defaults on state takes its share off the layer's say over materials.
            let weight = if c.material[su] {
                weight * (1.0 - self.passing)
            } else {
                weight
            };
            put(c, additive, su, weight, &self.val, pose, written);
        }
    }
}

/// Stacks a group's written slots over the groups below at `weight`; entries stay their group's own. An additive group
/// adds its values as they are, relative to no reference pose (recorded, ADR 0197).
pub(crate) fn stack(
    c: &Controller,
    additive: bool,
    weight: f32,
    from: &[f32],
    by: &[bool],
    pose: &mut [f32],
    written: &mut [bool],
) {
    for s in (0..from.len()).filter(|&s| by[s] && c.rot[s] <= 1) {
        put(c, additive, s, weight, from, pose, written);
    }
}

/// Puts slot `s` of `from`, a rotation with all four of its slots, over `pose` at `weight`, or adds it.
fn put(c: &Controller, additive: bool, s: usize, weight: f32, from: &[f32], pose: &mut [f32], written: &mut [bool]) {
    let n = if c.rot[s] == 1 { 4 } else { 1 };
    written[s..s + n].fill(true);
    if c.material[s] {
        // Up to half its weight Unity shows neither material but the renderer's own, and the group counts as not writing
        // it (recorded, ADR 0205).
        written[s] = weight > 0.5;
        pose[s] = if written[s] {
            from[s]
        } else {
            c.bound.bindings.defaults[s]
        };
    } else if additive {
        match c.bound.bindings.targets[s] {
            _ if n == 4 => {
                let [x, y, z, w] = align(quat(from, s), IDENTITY);
                let turn = qnormalize([weight * x, weight * y, weight * z, w]);
                let sum = qnormalize(mul(quat(pose, s), turn));
                pose[s..s + 4].copy_from_slice(&sum);
            }
            // The body moves along its own axes below; its three slots go together.
            Target::Body(0) => {
                let by = rotate(quat(pose, s + 3), std::array::from_fn(|k| weight * from[s + k]));
                for k in 0..3 {
                    pose[s + k] += by[k];
                }
            }
            Target::Body(_) => {}
            _ => pose[s] += weight * from[s],
        }
    } else if weight == 1.0 {
        pose[s..s + n].copy_from_slice(&from[s..s + n]);
    } else if n == 4 {
        let cur = quat(pose, s);
        pose[s..s + 4].copy_from_slice(&qnormalize(lerp(cur, align(quat(from, s), cur), weight)));
    } else {
        pose[s] += weight * (from[s] - pose[s]);
    }
}

/// What the weighted sums of a slot are relative to.
fn reference(c: &Controller, defaults: &[f32], s: usize, additive: bool) -> f32 {
    match (additive, c.rot[s]) {
        (false, _) => defaults[s],
        (true, 0) => 0.0,
        (true, k) => IDENTITY[k as usize - 1],
    }
}

#[derive(Clone, Copy)]
enum Src {
    State(Playing),
    Snapshot,
}

/// Where a playing state samples its motion. A negative speed turns the motion round, a negative speed parameter
/// turns time round; the state's cycle offset is kept in 0 to 1 (recorded, ADR 0183).
fn phase(state: &State, p: &Playing, params: &[f32]) -> Phase {
    Phase {
        time: p.time,
        offset: (state.cycle_offset_param)
            .map_or(state.cycle_offset, |o| params[o as usize])
            .clamp(0.0, 1.0),
        reversed: state.speed < 0.0,
        mirror: state.mirror_param.map_or(state.mirror, |i| params[i as usize] != 0.0),
    }
}

fn quat(buf: &[f32], s: usize) -> Quat {
    [buf[s], buf[s + 1], buf[s + 2], buf[s + 3]]
}

/// `q` or `-q`, whichever is in `reference`'s hemisphere, so weighted sums do not cancel.
fn align(q: Quat, reference: Quat) -> Quat {
    let dot: f32 = q.iter().zip(reference).map(|(a, b)| a * b).sum();
    if dot < 0.0 { q.map(|c| -c) } else { q }
}

fn lerp(a: Quat, b: Quat, t: f32) -> Quat {
    std::array::from_fn(|k| a[k] + t * (b[k] - a[k]))
}
