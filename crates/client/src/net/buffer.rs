//! The jitter buffer (design doc §12 Timing, ADR 0148): one remote player's poses played a delay behind the server
//! clock, interpolated between the two around the playback time and extrapolated briefly past the newest, the delay
//! adapting to how late poses arrive.

use std::collections::VecDeque;

use civbb_protocol::pose::{Eyes, Goal, Platform, Point, Pose, ROOT_STEP, rotation};

/// Shortest playback delay in microseconds: the design doc's target of about 100 ms.
pub const MIN_DELAY: i64 = 100_000;
/// Longest playback delay in microseconds.
pub const MAX_DELAY: i64 = 1_000_000;
/// Added to the measured need, in microseconds.
const MARGIN: i64 = 10_000;
/// Needs the target is taken from: about two seconds at 30 Hz.
const NEEDS: usize = 64;
/// Needs measured before the delay slews instead of jumping to its target: one second at 30 Hz.
const WARMUP: usize = 30;
/// The share of needs the target covers; the rest is extrapolated.
const QUANTILE: f64 = 0.95;
/// How fast the delay grows towards a higher target, in seconds per second: playback at 80 % speed.
const GROW: f64 = 0.2;
/// How fast the delay shrinks towards a lower target: playback at 105 % speed.
const SHRINK: f64 = 0.05;
/// How far past its newest pose a player is extrapolated, in microseconds; it holds after that.
const EXTRAPOLATE: i64 = 100_000;
/// How long after its newest pose a player that holds stands still, in microseconds: its line is dead, not late, and it would walk on
/// the spot until it is back (ADR 0213).
const STILL: i64 = 1_000_000;
/// Poses kept at most: a sender at the node's rate limit over the longest delay, and then some.
const POSES: usize = 64;
/// Root speed in m/s past which two poses are a teleport, stepped rather than interpolated (the node's limit).
const JUMP_SPEED: f32 = 50.0;
/// Distance in metres a root may move on top of [`JUMP_SPEED`] before it counts as a teleport.
const JUMP_SLACK: f32 = 2.0;

/// One remote player's poses by the server time they were sampled at, and the playback delay.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Buffer {
    /// Poses by time, oldest first; the oldest kept is the one before the playback time.
    poses: VecDeque<(i64, Box<Pose>)>,
    /// For each pose that arrived after another: its arrival minus the previous pose's time, the delay that would
    /// have had it in time to interpolate towards it.
    needs: VecDeque<i64>,
    /// The playback delay in microseconds, and when it was last played.
    delay: f64,
    played: Option<i64>,
}

/// Where playback stands: between poses `a` and `b` at `t` (0 at `a`, 1 at `b`, above 1 extrapolated).
#[derive(Debug, Clone, Copy)]
pub struct Playback<'a> {
    /// The pose before.
    pub a: &'a Pose,
    /// The pose after, or the newest when extrapolating; `a` when holding.
    pub b: &'a Pose,
    /// Where between them.
    pub t: f32,
    /// No pose has come for so long that the player is shown standing still.
    pub still: bool,
}

impl Buffer {
    /// Takes a pose sampled at server time `time` that arrived at `arrival`; one not newer than the newest is
    /// dropped.
    pub fn push(&mut self, time: i64, arrival: i64, pose: Box<Pose>) {
        if let Some(&(newest, _)) = self.poses.back() {
            if time <= newest {
                return;
            }
            if self.needs.len() == NEEDS {
                self.needs.pop_front();
            }
            self.needs.push_back(arrival - newest);
        }
        if self.poses.len() == POSES {
            self.poses.pop_front();
        }
        self.poses.push_back((time, pose));
    }

    /// The newest pose, once one arrived.
    pub fn newest(&self) -> Option<&Pose> {
        self.poses.back().map(|(_, p)| &**p)
    }

    /// The playback delay in microseconds.
    pub fn delay(&self) -> i64 {
        self.delay as i64
    }

    /// The delay the buffer moves towards: the [`QUANTILE`] of the needs plus a margin, within [`MIN_DELAY`] and
    /// [`MAX_DELAY`].
    pub fn target(&self) -> i64 {
        let mut sorted = [0i64; NEEDS];
        let n = self.needs.len();
        for (s, &need) in sorted.iter_mut().zip(&self.needs) {
            *s = need;
        }
        sorted[..n].sort_unstable();
        let need = if n == 0 {
            0
        } else {
            sorted[((n - 1) as f64 * QUANTILE).round() as usize]
        };
        (need + MARGIN).clamp(MIN_DELAY, MAX_DELAY)
    }

    /// Moves the delay towards its target for server time `now` and returns what to show then, once a pose arrived.
    pub fn play(&mut self, now: i64) -> Option<Playback<'_>> {
        let target = self.target() as f64;
        match self.played {
            Some(last) if self.needs.len() >= WARMUP => {
                let dt = (now - last).max(0) as f64;
                self.delay = if target > self.delay {
                    (self.delay + GROW * dt).min(target)
                } else {
                    (self.delay - SHRINK * dt).max(target)
                };
            }
            _ => self.delay = target,
        }
        self.played = Some(now);
        let at = now - self.delay as i64;
        while self.poses.len() > 2 && self.poses[2].0 <= at {
            self.poses.pop_front();
        }
        let p = &self.poses;
        let still = p.back().is_some_and(|(newest, _)| at - newest > STILL);
        let hold = |i: usize| Playback {
            a: &p[i].1,
            b: &p[i].1,
            t: 0.0,
            still,
        };
        let between = |i: usize, at: i64| {
            let ((ta, a), (tb, b)) = (&p[i], &p[i + 1]);
            let t = (at - ta) as f32 / (tb - ta) as f32;
            let jump = JUMP_SPEED * (tb - ta) as f32 / 1e6 + JUMP_SLACK;
            // A teleport steps at the later pose's time.
            let t = if distance(a, b) > jump { t.floor().min(1.0) } else { t };
            Playback { a, b, t, still }
        };
        Some(match p.len() {
            0 => return None,
            _ if p[0].0 > at => hold(0),
            1 => hold(0),
            2 if p[1].0 <= at => between(0, at.min(p[1].0 + EXTRAPOLATE)),
            _ if p[1].0 <= at => between(1, at),
            _ => between(0, at),
        })
    }
}

/// The distance between the roots of `a` and `b` in metres.
fn distance(a: &Pose, b: &Pose) -> f32 {
    let d = (0..3)
        .map(|i| (f64::from(b.root[i]) - f64::from(a.root[i])).powi(2))
        .sum::<f64>();
    d.sqrt() as f32 * ROOT_STEP
}

impl Playback<'_> {
    /// Writes the pose at `t` into `out`, all but its parameters (which [`super::remote::blend`] interpolates by
    /// type): positions, rotations, angles, weights and speeds blend, choices and flags step at `b`'s time, an
    /// optional field present on one side only steps. Who stands still has no speed and says nothing.
    pub fn lerp(&self, out: &mut Pose) {
        let (a, b, t) = (self.a, self.b, self.t);
        let later = t >= 1.0;
        let mix = |x: f32, y: f32| x + (y - x) * t;
        let point = |x: Point, y: Point| {
            Point(std::array::from_fn(|k| {
                mix(x.0[k].into(), y.0[k].into()).round() as i16
            }))
        };
        let goal = |x: Option<Goal>, y: Option<Goal>| match (x, y) {
            (Some(x), Some(y)) => Some(Goal {
                pos: point(x.pos, y.pos),
                rot: rotation::encode(nlerp(rotation::decode(x.rot), rotation::decode(y.rot), t)),
            }),
            _ if later => y,
            _ => x,
        };
        let td = f64::from(t);
        out.root = std::array::from_fn(|i| {
            let (x, y) = (f64::from(a.root[i]), f64::from(b.root[i]));
            (x + (y - x) * td).round() as i32
        });
        let turn = f32::from(b.heading.wrapping_sub(a.heading) as i16);
        out.heading = a.heading.wrapping_add((turn * t).round() as i32 as u16);
        out.goals = std::array::from_fn(|i| goal(a.goals[i], b.goals[i]));
        out.bends = std::array::from_fn(|i| match (a.bends[i], b.bends[i]) {
            (Some(x), Some(y)) => Some(point(x, y)),
            (x, y) => {
                if later {
                    y
                } else {
                    x
                }
            }
        });
        out.look = mix(a.look.into(), b.look.into()).round() as i16;
        out.aside = mix(a.aside.into(), b.aside.into()).round() as i16;
        out.fingers = std::array::from_fn(|i| match (a.fingers[i], b.fingers[i]) {
            (Some(x), Some(y)) => Some(std::array::from_fn(|k| {
                mix(x[k].into(), y[k].into()).round().clamp(-127.0, 127.0) as i8
            })),
            (x, y) => {
                if later {
                    y
                } else {
                    x
                }
            }
        });
        out.eyes = match (a.eyes, b.eyes) {
            (Some(x), Some(y)) => Some(Eyes {
                look: std::array::from_fn(|k| {
                    mix(x.look[k].into(), y.look[k].into()).round().clamp(-127.0, 127.0) as i8
                }),
                closed: mix(x.closed.into(), y.closed.into()).round() as u8,
            }),
            (_, y) if later => y,
            (x, _) => x,
        };
        let (pa, pb) = (&a.platform, &b.platform);
        let (choice, unit) = (if later { pb } else { pa }, |x: u8, y: u8| {
            mix(x.into(), y.into()).round() as u8
        });
        out.platform = Platform {
            gesture_weights: std::array::from_fn(|i| unit(pa.gesture_weights[i], pb.gesture_weights[i])),
            velocity: std::array::from_fn(|i| mix(pa.velocity[i].into(), pb.velocity[i].into()).round() as i16),
            angular_y: mix(pa.angular_y.into(), pb.angular_y.into()).round() as i16,
            upright: unit(pa.upright, pb.upright),
            eye_height: mix(pa.eye_height.into(), pb.eye_height.into()).round() as u16,
            voice: unit(pa.voice, pb.voice),
            ..*choice
        };
        if self.still {
            let p = &mut out.platform;
            (p.velocity, p.angular_y, p.voice) = ([0; 3], 0, 0);
        }
    }
}

/// The normalised linear blend of unit quaternions `a` and `b` at `t`, along the shorter arc.
fn nlerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let sign = if a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>() < 0.0 {
        -1.0
    } else {
        1.0
    };
    let q: [f32; 4] = std::array::from_fn(|i| a[i] + (b[i] * sign - a[i]) * t);
    let n = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    if n > 1e-6 { q.map(|c| c / n) } else { a }
}
