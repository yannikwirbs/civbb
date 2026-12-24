//! Layer pose mixing: weighted sources, Write Defaults fill, override and additive layers, masks (ADR 0008-0010).

use civbb_format::animator::{LayerBlending, State};
use civbb_format::math::Quat;

use crate::bind::Slot;
use crate::controller::{Controller, writes_defaults};
use crate::machine::{From, LayerRun, Playing};
use crate::motion::{self, Leaf, Phase};
use civbb_core::math::{conj, mul, qnormalize};

const IDENTITY: Quat = [0.0, 0.0, 0.0, 1.0];

/// An override layer that plays a Write Defaults off motion.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Held {
    pub(crate) layer: usize,
    pub(crate) weight: f32,
    /// How much of what it plays has Write Defaults off; below 1 during a cross-fade with a state that has it on.
    pub(crate) share: f32,
}

/// Scratch buffers for evaluating one layer at a time.
pub(crate) struct Mixer {
    /// Weighted sum of (value - default) per slot; additive layers: of (value - first-frame value).
    acc: Vec<f32>,
    /// Weight of Write Defaults off sources that animate the slot; the rest of their weight holds the input.
    held: Vec<f32>,
    /// Layer values (override) or deltas (additive) of the written slots.
    val: Vec<f32>,
    mark: Vec<bool>,
    written: Vec<Slot>,
    sample: Vec<f32>,
    base: Vec<f32>,
    leaves: Vec<Leaf>,
}

impl Mixer {
    pub(crate) fn new(slots: usize) -> Self {
        Self {
            acc: vec![0.0; slots],
            held: vec![0.0; slots],
            val: vec![0.0; slots],
            mark: vec![false; slots],
            written: Vec::new(),
            sample: vec![0.0; slots],
            base: vec![0.0; slots],
            leaves: Vec::new(),
        }
    }

    /// Evaluates layer `li` over the incoming pose `inp` into `val`, for every slot a source with weight above 0
    /// animates. A source not animating a written slot contributes the default (Write Defaults on) or the
    /// incoming value (off); weight short of 1 goes to the default.
    pub(crate) fn layer(&mut self, c: &Controller, li: usize, run: &LayerRun, params: &[f32], inp: &[f32]) {
        for &s in &self.written {
            self.acc[s as usize] = 0.0;
            self.held[s as usize] = 0.0;
            self.mark[s as usize] = false;
        }
        self.written.clear();
        let additive = c.animator.layers[li].blending == LayerBlending::Additive;
        let defaults = &c.bound.bindings.defaults;
        let states = &c.animator.layers[li].state_machine.states;
        let progress = run.active.map_or(0.0, |a| a.progress.clamp(0.0, 1.0));
        // Total weight of Write Defaults off sources.
        let mut off = 0.0;
        let mut sources: [Option<(f32, Src)>; 2] = [None, None];
        sources[0] = Some((
            1.0 - progress,
            match &run.from {
                From::State(p) => Src::State(*p),
                From::Snapshot(_) => Src::Snapshot,
            },
        ));
        if let Some(a) = &run.active {
            sources[1] = Some((progress, Src::State(a.to)));
        }
        for (ws, src) in sources.into_iter().flatten() {
            if ws <= 0.0 {
                continue;
            }
            let wd = match src {
                // A snapshot keeps the Write Defaults of the state it was taken in.
                Src::Snapshot => writes_defaults(&states[run.current as usize]),
                Src::State(p) => writes_defaults(&states[p.state as usize]),
            };
            let hold = if wd || additive { 0.0 } else { ws };
            match src {
                Src::Snapshot => {
                    let From::Snapshot(snap) = &run.from else {
                        unreachable!()
                    };
                    off += hold;
                    for &(s, v) in snap {
                        let su = s as usize;
                        let reference = match (additive, c.rot[su]) {
                            (false, _) => defaults[su],
                            (true, 0) => 0.0,
                            (true, k) => IDENTITY[k as usize - 1],
                        };
                        self.add(s, ws * (v - reference));
                        self.held[su] += hold;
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
                        self.leaf(c, leaf, ws * leaf.weight, hold * leaf.weight, additive);
                    }
                }
            }
        }
        self.written.sort_unstable();
        let mut i = 0;
        while i < self.written.len() {
            let s = self.written[i] as usize;
            let keep = off - self.held[s];
            if c.rot[s] == 1 {
                let d = quat(defaults, s);
                let input = align(quat(inp, s), d);
                let q: [f32; 4] = std::array::from_fn(|k| {
                    if additive {
                        IDENTITY[k] + self.acc[s + k]
                    } else {
                        d[k] + self.acc[s + k] + keep * (input[k] - d[k])
                    }
                });
                self.val[s..s + 4].copy_from_slice(&qnormalize(q));
                i += 4;
            } else {
                self.val[s] = if additive {
                    self.acc[s]
                } else {
                    defaults[s] + self.acc[s] + keep * (inp[s] - defaults[s])
                };
                i += 1;
            }
        }
    }

    /// Adds one clip at weight `w`: its values relative to the default, or to its first frame (additive).
    /// `hold` is its weight if its state has Write Defaults off.
    fn leaf(&mut self, c: &Controller, leaf: Leaf, w: f32, hold: f32, additive: bool) {
        let clip = &c.bound.clips[leaf.clip as usize];
        let defaults = &c.bound.bindings.defaults;
        clip.sample(leaf.time, &mut self.sample);
        if additive {
            clip.sample(0.0, &mut self.base);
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
                self.held[su] += hold;
                i += 4;
            } else {
                // A mirrored muscle goes to its counterpart, signed (ADR 0060); other slots stay.
                let (to, sign) = if leaf.mirror { c.mirror[su] } else { (s, 1.0) };
                let reference = if additive {
                    sign * self.base[su]
                } else {
                    defaults[to as usize]
                };
                self.add(to, w * (sign * self.sample[su] - reference));
                self.held[to as usize] += hold;
                i += 1;
            }
        }
    }

    fn add(&mut self, s: Slot, v: f32) {
        let su = s as usize;
        if !self.mark[su] {
            self.mark[su] = true;
            self.written.push(s);
        }
        self.acc[su] += v;
    }

    /// The layer's values, for an interruption snapshot.
    pub(crate) fn snapshot(&self) -> Vec<(Slot, f32)> {
        self.written.iter().map(|&s| (s, self.val[s as usize])).collect()
    }

    /// Gives the evaluated additive layer's slots that no lower layer wrote what Unity adds to: the default, or the last
    /// frame's value as far as the lower layers of its controller in `held` keep it, each within its mask: the lowest
    /// by its weight, then those in a cross-fade by their share (recorded, ADR 0184).
    pub(crate) fn start(&self, c: &Controller, li: usize, held: &[Held], pose: &mut [f32], written: &[bool]) {
        let defaults = &c.bound.bindings.defaults;
        let group = |l: usize| c.animator.layers[l].group;
        let allows = |l: usize, s: usize| c.masks[l].as_deref().is_none_or(|m| m[s]);
        let mut i = 0;
        while i < self.written.len() {
            let s = self.written[i] as usize;
            let n = if c.rot[s] == 1 { 4 } else { 1 };
            i += n;
            if written[s] || !allows(li, s) {
                continue;
            }
            let mut kept: Option<f32> = None;
            for h in (held.iter()).filter(|h| group(h.layer) == group(li) && allows(h.layer, s)) {
                let below = kept.unwrap_or(0.0);
                kept = if h.share < 1.0 {
                    Some(below + h.weight * (h.share - below))
                } else {
                    kept.or(Some(h.weight))
                };
            }
            let lost = 1.0 - kept.unwrap_or(0.0);
            if n == 4 {
                let last = quat(pose, s);
                let q = qnormalize(lerp(last, align(quat(defaults, s), last), lost));
                pose[s..s + 4].copy_from_slice(&q);
            } else {
                pose[s] += lost * (defaults[s] - pose[s]);
            }
        }
    }

    /// Blends the evaluated layer over `pose` at `weight`, within its mask; marks written slots.
    pub(crate) fn apply(&self, c: &Controller, li: usize, weight: f32, pose: &mut [f32], written: &mut [bool]) {
        let additive = c.animator.layers[li].blending == LayerBlending::Additive;
        let mask = c.masks[li].as_deref();
        let mut i = 0;
        while i < self.written.len() {
            let su = self.written[i] as usize;
            let rot = c.rot[su] == 1;
            let n = if rot { 4 } else { 1 };
            i += n;
            if mask.is_some_and(|m| !m[su]) {
                continue;
            }
            written[su..su + n].fill(true);
            if rot {
                let cur = quat(pose, su);
                let q = if additive {
                    let d = qnormalize(lerp(IDENTITY, quat(&self.val, su), weight));
                    mul(cur, d)
                } else {
                    lerp(cur, align(quat(&self.val, su), cur), weight)
                };
                pose[su..su + 4].copy_from_slice(&qnormalize(q));
            } else if additive {
                pose[su] += weight * self.val[su];
            } else {
                pose[su] += weight * (self.val[su] - pose[su]);
            }
        }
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
