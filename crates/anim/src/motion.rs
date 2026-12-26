//! What a state plays: its motion's clips with weights and sample times, its length and whether it loops.
//!
//! Blend tree weights follow ADR 0009: 1D linear between neighbouring thresholds, 2D simple directional by
//! barycentric weights with the centre, freeform cartesian and directional by gradient bands (Johansen 2009,
//! §6.3; polar with α = 2), direct from parameters.

use civbb_format::animator::{BlendTree, BlendTreeKind, ChildMotion, ClipIndex, Motion};

use crate::clip::BoundClip;

/// One clip a motion plays, after blend tree weighting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaf {
    /// Clip.
    pub clip: ClipIndex,
    /// Seconds into the clip.
    pub time: f32,
    /// Weight within the motion.
    pub weight: f32,
    /// Plays its humanoid muscles mirrored (ADR 0060).
    pub mirror: bool,
}

/// Where in its cycle a state is.
#[derive(Clone, Copy, Debug)]
pub struct Phase {
    /// Normalised time, without the cycle offset.
    pub time: f32,
    /// Cycle offset; only looping clips have one (recorded, ADR 0183).
    pub offset: f32,
    /// Plays from the end to the start.
    pub reversed: bool,
    /// Plays humanoid muscles mirrored.
    pub mirror: bool,
}

/// Seconds a motion takes at speed 1: blend trees average their clips' lengths (divided by time scale) by
/// weight, but add up where a direct tree's weights sum to more than 1 (recorded, #283). Empty states and zero-length
/// clips count as 1 s (ADR 0008).
pub fn length(motion: Option<&Motion>, clips: &[BoundClip], params: &[f32]) -> f32 {
    let (mut sum, mut weight) = (0.0, 0.0);
    if let Some(m) = motion {
        weighted_length(m, clips, params, 1.0, 1.0, &mut sum, &mut weight);
    }
    if weight > 0.0 && sum > 0.0 {
        sum / weight.min(1.0)
    } else {
        1.0
    }
}

/// `scale` is the time scale of the child `m` is; a tree as a child ignores it (recorded, ADR 0183).
fn weighted_length(
    m: &Motion,
    clips: &[BoundClip],
    params: &[f32],
    w: f32,
    scale: f32,
    sum: &mut f32,
    weight: &mut f32,
) {
    match m {
        Motion::Clip { clip: c } => {
            let len = clips[*c as usize].length;
            *sum += w * if len > 0.0 { len } else { 1.0 } / scale;
            *weight += w;
        }
        Motion::BlendTree(tree) => each_weight(tree, params, |i, cw| {
            let child = &tree.children[i];
            // Unity plays time scale 0 at 0.01.
            let s = if child.time_scale == 0.0 {
                0.01
            } else {
                child.time_scale.abs()
            };
            if cw > 0.0 {
                weighted_length(&child.motion, clips, params, w * cw, s, sum, weight);
            }
        }),
    }
}

/// Whether a motion loops (any of its clips does), which repeats exit times below 1 every cycle.
pub fn loops(motion: Option<&Motion>, clips: &[BoundClip]) -> bool {
    match motion {
        Some(Motion::Clip { clip: c }) => clips[*c as usize].looping,
        Some(Motion::BlendTree(t)) => t.children.iter().any(|c| loops(Some(&c.motion), clips)),
        None => false,
    }
}

/// Appends the clips `motion` plays at `phase` with weights above 0. Blend tree children share the normalised time;
/// a clip's child shifts it by its cycle offset and turns it round with a negative time scale, a tree's child does
/// neither (recorded, ADR 0183). A child's mirror flips the phase's (Unity combines them by exclusive or).
pub fn leaves(motion: &Motion, clips: &[BoundClip], params: &[f32], phase: Phase, out: &mut Vec<Leaf>) {
    collect(motion, clips, params, phase, 1.0, out);
}

fn collect(m: &Motion, clips: &[BoundClip], params: &[f32], phase: Phase, w: f32, out: &mut Vec<Leaf>) {
    match m {
        Motion::Clip { clip: c } => out.push(Leaf {
            clip: *c,
            time: clip_time(&clips[*c as usize], phase),
            weight: w,
            mirror: phase.mirror,
        }),
        Motion::BlendTree(tree) => each_weight(tree, params, |i, cw| {
            let child = &tree.children[i];
            if cw > 0.0 {
                let mut phase = phase;
                phase.mirror ^= child.mirror;
                if matches!(child.motion, Motion::Clip { .. }) {
                    phase.offset += child.cycle_offset;
                    phase.reversed ^= child.time_scale < 0.0;
                }
                collect(&child.motion, clips, params, phase, w * cw, out);
            }
        }),
    }
}

/// Seconds into `clip`: the normalised time is wrapped for looping clips and clamped otherwise, then turned round.
fn clip_time(clip: &BoundClip, phase: Phase) -> f32 {
    let n = if clip.looping {
        let n = phase.time + phase.offset;
        n - n.floor()
    } else {
        phase.time.clamp(0.0, 1.0)
    };
    clip.length * if phase.reversed { 1.0 - n } else { n }
}

/// Child weights of a blend tree for the current parameters, in child order.
pub fn weights(tree: &BlendTree, params: &[f32]) -> Vec<f32> {
    let p = |i: u32| params[i as usize];
    let points = || tree.children.iter().map(|c| c.position).collect::<Vec<_>>();
    match tree.kind {
        BlendTreeKind::Simple1D { param } => {
            let th: Vec<f32> = tree.children.iter().map(|c| c.threshold).collect();
            simple_1d(&th, p(param))
        }
        BlendTreeKind::SimpleDirectional2D { x, y } => simple_directional(&points(), [p(x), p(y)]),
        BlendTreeKind::FreeformDirectional2D { x, y } => gradient_bands(&points(), [p(x), p(y)], true),
        BlendTreeKind::FreeformCartesian2D { x, y } => gradient_bands(&points(), [p(x), p(y)], false),
        BlendTreeKind::Direct => {
            let w: Vec<f32> = tree.children.iter().map(|c| c.direct_param.map_or(0.0, p)).collect();
            let sum: f32 = w.iter().filter(|w| **w > 0.0).sum();
            if tree.normalize && sum > 0.0 {
                w.iter().map(|w| w / sum).collect()
            } else {
                w
            }
        }
    }
}

/// Linear between the two thresholds around `v`, clamped to the end children. Thresholds need not be sorted.
pub fn simple_1d(thresholds: &[f32], v: f32) -> Vec<f32> {
    let mut w = vec![0.0; thresholds.len()];
    for (i, x) in pick_1d(thresholds.len(), |i| thresholds[i], v).into_iter().flatten() {
        w[i] = x;
    }
    w
}

/// The children [`simple_1d`] weighs, in child order, without allocating: in thresholds ordered by `total_cmp` with
/// ties in child order, the ends when `v` is outside them, else the last at or below `v` and the first above it.
fn pick_1d(n: usize, t: impl Fn(usize) -> f32, v: f32) -> [Option<(usize, f32)>; 2] {
    let key = |i: usize| (t(i), i);
    let less = |a: (f32, usize), b: (f32, usize)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).is_lt();
    let (mut first, mut last) = (0, 0);
    let (mut below, mut above): (Option<usize>, Option<usize>) = (None, None);
    for i in 0..n {
        if less(key(i), key(first)) {
            first = i;
        }
        if !less(key(i), key(last)) {
            last = i;
        }
        if t(i) <= v {
            if below.is_none_or(|b| !less(key(i), key(b))) {
                below = Some(i);
            }
        } else if above.is_none_or(|b| less(key(i), key(b))) {
            above = Some(i);
        }
    }
    if n == 0 {
        return [None, None];
    }
    if v <= t(first) || v.is_nan() {
        return [Some((first, 1.0)), None];
    }
    if v >= t(last) {
        return [Some((last, 1.0)), None];
    }
    let (Some(a), Some(b)) = (below, above) else {
        return [None, None];
    };
    let x = (v - t(a)) / (t(b) - t(a));
    let (pa, pb) = ((a, 1.0 - x), (b, x));
    if a < b {
        [Some(pa), Some(pb)]
    } else {
        [Some(pb), Some(pa)]
    }
}

/// Calls `f` with each child's index and weight, in child order; direct and 1D trees without allocating, and 1D
/// trees only for their (at most two) weighted children.
fn each_weight(tree: &BlendTree, params: &[f32], mut f: impl FnMut(usize, f32)) {
    match tree.kind {
        BlendTreeKind::Direct => {
            let w = |c: &ChildMotion| c.direct_param.map_or(0.0, |p| params[p as usize]);
            let sum: f32 = tree.children.iter().map(w).filter(|w| *w > 0.0).sum();
            let normalize = tree.normalize && sum > 0.0;
            for (i, c) in tree.children.iter().enumerate() {
                f(i, if normalize { w(c) / sum } else { w(c) });
            }
        }
        BlendTreeKind::Simple1D { param } => {
            let t = |i: usize| tree.children[i].threshold;
            for (i, w) in pick_1d(tree.children.len(), t, params[param as usize])
                .into_iter()
                .flatten()
            {
                f(i, w);
            }
        }
        _ => weights(tree, params).into_iter().enumerate().for_each(|(i, w)| f(i, w)),
    }
}

/// Barycentric weights of the nearest direction on each side of `p` and the centre child (at the origin); beyond their
/// triangle the two are normalised. The centre's part is shared by all children when there is no centre. This is
/// Unity's rule with its edge cases (recorded, ADR 0183): a direction `p` lies on counts as clockwise of it, with
/// nothing on one side everything goes to the centre, and between two opposite directions either the centre or nothing
/// plays, depending on the side.
pub fn simple_directional(points: &[[f32; 2]], p: [f32; 2]) -> Vec<f32> {
    let mut w = vec![0.0; points.len()];
    if points.len() == 1 {
        return vec![1.0];
    }
    let mut centre = None;
    // The best aligned direction clockwise of `p` and counter-clockwise of it, with its alignment.
    let mut sides: [Option<(f32, usize)>; 2] = [None, None];
    for (i, q) in points.iter().enumerate() {
        let len = (q[0] * q[0] + q[1] * q[1]).sqrt();
        if len == 0.0 {
            centre = centre.or(Some(i));
            continue;
        }
        let n = [q[0] / len, q[1] / len];
        let dot = n[0] * p[0] + n[1] * p[1];
        let side = &mut sides[usize::from(n[0] * p[1] - n[1] * p[0] <= 0.0)];
        if side.is_none_or(|(best, _)| dot > best) {
            *side = Some((dot, i));
        }
    }
    let mut rest = 1.0;
    if p != [0.0, 0.0]
        && let [Some((_, a)), Some((_, b))] = sides
    {
        let (pa, pb) = (points[a], points[b]);
        let det = pb[1] * pa[0] - pb[0] * pa[1];
        let (wa, wb) = ((pb[1] * p[0] - pb[0] * p[1]) / det, (pa[0] * p[1] - pa[1] * p[0]) / det);
        rest = 1.0 - wa - wb;
        if rest < 0.0 {
            rest = 0.0;
            // Opposite directions: both infinite, and Unity's not-a-number weights play nothing.
            if (wa + wb).is_finite() {
                (w[a], w[b]) = (wa / (wa + wb), wb / (wa + wb));
            }
        } else if rest > 1.0 {
            rest = 1.0;
        } else {
            (w[a], w[b]) = (wa, wb);
        }
    }
    match centre {
        Some(c) => w[c] = rest,
        None => {
            let share = rest / points.len() as f32;
            w.iter_mut().for_each(|w| *w += share);
        }
    }
    w
}

/// Gradient band interpolation (Johansen 2009, eq. 6.6 and 6.7), in cartesian or polar space (eq. 6.14, 6.15).
pub fn gradient_bands(points: &[[f32; 2]], p: [f32; 2], polar: bool) -> Vec<f32> {
    const ALPHA: f32 = 2.0;
    let len = |v: [f32; 2]| (v[0] * v[0] + v[1] * v[1]).sqrt();
    // Signed angle from `from` to `to`; 0 when either is the origin (an origin sample takes its partner's direction).
    let angle = |from: [f32; 2], to: [f32; 2]| {
        let cross = from[0] * to[1] - from[1] * to[0];
        let dot = from[0] * to[0] + from[1] * to[1];
        if len(from) == 0.0 || len(to) == 0.0 {
            0.0
        } else {
            cross.atan2(dot)
        }
    };
    let mut h: Vec<f32> = (0..points.len())
        .map(|i| {
            let pi = points[i];
            let mut best = 1.0f32;
            for (j, &pj) in points.iter().enumerate() {
                if j == i {
                    continue;
                }
                let (ij, ip) = if polar {
                    let mean = (len(pi) + len(pj)) / 2.0;
                    // An origin sample has no direction: it borrows its partner's, so its bands are radial.
                    let dir_i = if len(pi) == 0.0 { pj } else { pi };
                    let ij = [(len(pj) - len(pi)) / mean, angle(dir_i, pj) * ALPHA];
                    let ip = [(len(p) - len(pi)) / mean, angle(dir_i, p) * ALPHA];
                    (ij, ip)
                } else {
                    ([pj[0] - pi[0], pj[1] - pi[1]], [p[0] - pi[0], p[1] - pi[1]])
                };
                let len2 = ij[0] * ij[0] + ij[1] * ij[1];
                if len2 > 0.0 {
                    best = best.min(1.0 - (ip[0] * ij[0] + ip[1] * ij[1]) / len2);
                }
            }
            best.max(0.0)
        })
        .collect();
    let sum: f32 = h.iter().sum();
    if sum > 0.0 {
        for v in &mut h {
            *v /= sum;
        }
    }
    h
}
