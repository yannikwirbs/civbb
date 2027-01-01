//! The avatar pose on the wire (ADR 0139): quantised IK targets, platform values and synced parameter bytes, sent
//! as updates holding only the fields changed since a state the receiver acknowledged.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::wire::{Error, Reader, put_blob, put_u16, put_varint};

/// Longest synced parameter block: the format's default cap of 1,024 synced bits.
pub const MAX_PARAMS: usize = 128;
/// Finger muscles per hand (Unity's order, ADR 0129).
pub const FINGERS: usize = 20;
/// States a sender or receiver keeps for delta bases: about two seconds at 30 Hz.
pub const HISTORY: usize = 64;

/// Metres per step of an avatar-space position: about half a millimetre, ±16 m.
pub const POSITION_STEP: f32 = 1.0 / 2048.0;
/// Metres per step of a world-space root position: about a millimetre, ±2,097 km.
pub const ROOT_STEP: f32 = 1.0 / 1024.0;
/// Metres per second per step of a velocity: ±128 m/s.
pub const VELOCITY_STEP: f32 = 1.0 / 256.0;
/// Units per step of the angular velocity about up: ±512.
pub const ANGULAR_STEP: f32 = 1.0 / 64.0;
/// Degrees per step of a gaze angle: ±63.5.
pub const GAZE_STEP: f32 = 0.5;

/// A position in avatar space (the island origin's frame), in [`POSITION_STEP`]s.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Point(pub [i16; 3]);

impl Point {
    /// The nearest point to `metres`, clamped to the range.
    pub fn from_metres(metres: [f32; 3]) -> Point {
        Point(metres.map(|m| quantise(m, POSITION_STEP)))
    }

    /// The position in metres.
    pub fn metres(self) -> [f32; 3] {
        self.0.map(|q| f32::from(q) * POSITION_STEP)
    }
}

/// A bone goal: position and a smallest-three rotation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Goal {
    /// Position.
    pub pos: Point,
    /// Rotation, see [`rotation`].
    pub rot: u32,
}

/// Where the user's own eyes look and how far their lids are closed (ADR 0177).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Eyes {
    /// To the left and up from the head's own direction, in [`GAZE_STEP`]s; -128 is not used.
    pub look: [i8; 2],
    /// 0 (open, or not known) to 1 in 255 steps.
    pub closed: u8,
}

/// The platform values other clients need from the owner (ADR 0096 names), quantised.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Platform {
    /// `GestureLeft`, `GestureRight`: 0 to 7.
    pub gestures: [u8; 2],
    /// `GestureLeftWeight`, `GestureRightWeight`: 0 to 1 in 255 steps.
    pub gesture_weights: [u8; 2],
    /// `VelocityX`, `VelocityY`, `VelocityZ` in [`VELOCITY_STEP`]s.
    pub velocity: [i16; 3],
    /// `AngularY` in [`ANGULAR_STEP`]s.
    pub angular_y: i16,
    /// `Upright`: 0 to 1 in 255 steps.
    pub upright: u8,
    /// `EyeHeight` in millimetres.
    pub eye_height: u16,
    /// `TrackingType`.
    pub tracking: u8,
    /// `Viseme`.
    pub viseme: u8,
    /// `Voice`: 0 to 1 in 255 steps.
    pub voice: u8,
    /// Bits of [`Platform::GROUNDED`] and the other flags.
    pub flags: u8,
}

impl Platform {
    /// `Grounded`.
    pub const GROUNDED: u8 = 1;
    /// `Seated`.
    pub const SEATED: u8 = 2;
    /// `Afk`.
    pub const AFK: u8 = 4;
    /// `VrMode`.
    pub const VR: u8 = 8;
    /// `MuteSelf`.
    pub const MUTE_SELF: u8 = 16;
    /// `InStation`.
    pub const IN_STATION: u8 = 32;
    /// `ScaleModified`.
    pub const SCALE_MODIFIED: u8 = 64;

    fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.gestures);
        out.extend_from_slice(&self.gesture_weights);
        for v in self.velocity {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.angular_y.to_le_bytes());
        out.push(self.upright);
        put_u16(out, self.eye_height);
        out.extend_from_slice(&[self.tracking, self.viseme, self.voice, self.flags]);
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        let b = r.bytes(19, "platform")?;
        let i16_at = |i: usize| i16::from_le_bytes([b[i], b[i + 1]]);
        Ok(Platform {
            gestures: [b[0], b[1]],
            gesture_weights: [b[2], b[3]],
            velocity: [i16_at(4), i16_at(6), i16_at(8)],
            angular_y: i16_at(10),
            upright: b[12],
            eye_height: u16::from_le_bytes([b[13], b[14]]),
            tracking: b[15],
            viseme: b[16],
            voice: b[17],
            flags: b[18],
        })
    }
}

/// One player's pose, quantised: the state updates carry and deltas compare.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pose {
    /// The island origin in world space, in [`ROOT_STEP`]s.
    pub root: [i32; 3],
    /// The origin's turn about up, `2π / 65536` per step.
    pub heading: u16,
    /// Head, left hand, right hand, hips, chest, left foot, right foot (`civbb_anim::ik::Targets`' goals).
    pub goals: [Option<Goal>; 7],
    /// Left elbow, right elbow, left knee, right knee: the points the limbs bend towards.
    pub bends: [Option<Point>; 4],
    /// Desktop view pitch, `π / 32768` radians per step.
    pub look: i16,
    /// The head's turn to the left for a view turned from a held body (ADR 0333), `π / 32768` radians per step,
    /// within a quarter turn.
    pub aside: i16,
    /// Tracked finger muscles per hand, -1 to 1 in 127 steps each side.
    pub fingers: [Option<[i8; FINGERS]>; 2],
    /// The user's own eyes; `None` while they are not tracked.
    pub eyes: Option<Eyes>,
    /// Platform values.
    pub platform: Platform,
    /// The avatar's synced entries' codes (ADR 0098), packed by the client in the package's synced order.
    pub params: Vec<u8>,
}

// Field bits of `Update::changed`, in wire order.
const ROOT: u32 = 0;
const HEADING: u32 = 1;
const GOALS: u32 = 2;
const BENDS: u32 = 9;
const FINGER: u32 = 13;
const EYES: u32 = 15;
const LOOK: u32 = 16;
const PLATFORM: u32 = 17;
const PARAMS: u32 = 18;
const ASIDE: u32 = 19;
/// Every field.
pub const ALL: u32 = (1 << 20) - 1;
// Bits of `present` for the optional fields: goals, then bends, then fingers, then eyes.
const OPTIONAL: u32 = 14;

/// A pose on the wire: the fields changed against the state `back` updates earlier, or every field when `back` is 0.
///
/// Fields not in `changed` hold their defaults; [`Update::apply`] takes them from the base.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    /// The sender's sequence number, wrapping.
    pub seq: u16,
    /// How many updates before `seq` the base is; 0 for a full state.
    pub back: u8,
    /// Bits of the fields this update carries.
    pub changed: u32,
    /// The carried fields; the others at their defaults.
    pub pose: Pose,
}

impl Update {
    /// `pose` as update `seq` against `base` (its sequence number and state), or as a full state without one.
    pub fn new(seq: u16, pose: &Pose, base: Option<(u16, &Pose)>) -> Update {
        let Some((base_seq, base)) = base else {
            return Update {
                seq,
                back: 0,
                changed: ALL,
                pose: pose.clone(),
            };
        };
        let back = seq.wrapping_sub(base_seq);
        assert!(
            (1..=255).contains(&back),
            "base {base_seq} is not within 255 updates before {seq}"
        );
        let mut changed = 0;
        let mut out = Pose::default();
        let mut take = |bit: u32, differs: bool, copy: &mut dyn FnMut(&mut Pose)| {
            if differs {
                changed |= 1 << bit;
                copy(&mut out);
            }
        };
        take(ROOT, pose.root != base.root, &mut |o| o.root = pose.root);
        take(HEADING, pose.heading != base.heading, &mut |o| o.heading = pose.heading);
        for i in 0..7 {
            take(GOALS + i as u32, pose.goals[i] != base.goals[i], &mut |o| {
                o.goals[i] = pose.goals[i]
            });
        }
        for i in 0..4 {
            take(BENDS + i as u32, pose.bends[i] != base.bends[i], &mut |o| {
                o.bends[i] = pose.bends[i]
            });
        }
        take(LOOK, pose.look != base.look, &mut |o| o.look = pose.look);
        for i in 0..2 {
            take(FINGER + i as u32, pose.fingers[i] != base.fingers[i], &mut |o| {
                o.fingers[i] = pose.fingers[i]
            });
        }
        take(EYES, pose.eyes != base.eyes, &mut |o| o.eyes = pose.eyes);
        take(PLATFORM, pose.platform != base.platform, &mut |o| {
            o.platform = pose.platform
        });
        take(PARAMS, pose.params != base.params, &mut |o| {
            o.params = pose.params.clone()
        });
        take(ASIDE, pose.aside != base.aside, &mut |o| o.aside = pose.aside);
        Update {
            seq,
            back: back as u8,
            changed,
            pose: out,
        }
    }

    /// The sequence number of the base, `None` for a full state.
    pub fn base(&self) -> Option<u16> {
        (self.back != 0).then(|| self.seq.wrapping_sub(u16::from(self.back)))
    }

    /// The full pose: carried fields from the update, the rest from `base` (ignored for a full state).
    pub fn apply(&self, base: &Pose) -> Pose {
        let empty = Pose::default();
        let base = if self.back == 0 { &empty } else { base };
        let has = |bit: u32| self.changed & (1 << bit) != 0;
        let (p, b) = (&self.pose, base);
        Pose {
            root: if has(ROOT) { p.root } else { b.root },
            heading: if has(HEADING) { p.heading } else { b.heading },
            goals: std::array::from_fn(|i| if has(GOALS + i as u32) { p.goals[i] } else { b.goals[i] }),
            bends: std::array::from_fn(|i| if has(BENDS + i as u32) { p.bends[i] } else { b.bends[i] }),
            look: if has(LOOK) { p.look } else { b.look },
            aside: if has(ASIDE) { p.aside } else { b.aside },
            fingers: std::array::from_fn(|i| {
                if has(FINGER + i as u32) {
                    p.fingers[i]
                } else {
                    b.fingers[i]
                }
            }),
            eyes: if has(EYES) { p.eyes } else { b.eyes },
            platform: if has(PLATFORM) { p.platform } else { b.platform },
            params: if has(PARAMS) {
                p.params.clone()
            } else {
                b.params.clone()
            },
        }
    }

    /// Appends the update. Panics on more than [`MAX_PARAMS`] parameter bytes.
    pub fn write(&self, out: &mut Vec<u8>) {
        let p = &self.pose;
        put_u16(out, self.seq);
        out.push(self.back);
        put_varint(out, self.changed);
        let has = |bit: u32| self.changed & (1 << bit) != 0;
        let somes = (p.goals.map(|g| g.is_some()).into_iter())
            .chain(p.bends.map(|b| b.is_some()))
            .chain(p.fingers.map(|f| f.is_some()))
            .chain([p.eyes.is_some()]);
        let present = (somes.enumerate())
            .filter(|&(i, some)| some && has(GOALS + i as u32))
            .fold(0u16, |a, (i, _)| a | 1 << i);
        put_u16(out, present);
        if has(ROOT) {
            for v in p.root {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        if has(HEADING) {
            put_u16(out, p.heading);
        }
        for (bit, g) in (GOALS..).zip(&p.goals) {
            if let (true, Some(g)) = (has(bit), g) {
                write_point(out, g.pos);
                out.extend_from_slice(&g.rot.to_le_bytes());
            }
        }
        for (bit, b) in (BENDS..).zip(&p.bends) {
            if let (true, Some(b)) = (has(bit), b) {
                write_point(out, *b);
            }
        }
        for (bit, f) in (FINGER..).zip(&p.fingers) {
            if let (true, Some(f)) = (has(bit), f) {
                out.extend(f.map(|m| m as u8));
            }
        }
        if let (true, Some(e)) = (has(EYES), p.eyes) {
            out.extend([e.look[0] as u8, e.look[1] as u8, e.closed]);
        }
        if has(LOOK) {
            out.extend_from_slice(&p.look.to_le_bytes());
        }
        if has(PLATFORM) {
            p.platform.write(out);
        }
        if has(PARAMS) {
            put_blob(out, &p.params, MAX_PARAMS, "params");
        }
        if has(ASIDE) {
            out.extend_from_slice(&p.aside.to_le_bytes());
        }
    }

    /// Reads one update. A field marked present must be marked changed, so every update has one encoding.
    pub fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        let seq = r.u16("pose seq")?;
        let back = r.u8("pose base")?;
        let changed = r.varint("pose fields")?;
        let present = u32::from(r.u16("pose present")?);
        let optional_changed = (changed >> GOALS) & ((1 << OPTIONAL) - 1);
        if changed & !ALL != 0 || present & !optional_changed != 0 {
            return Err(Error::Invalid("pose field bits"));
        }
        let has = |bit: u32| changed & (1 << bit) != 0;
        let mut p = Pose::default();
        if has(ROOT) {
            for v in &mut p.root {
                let b = r.bytes(4, "pose root")?;
                *v = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            }
        }
        if has(HEADING) {
            p.heading = r.u16("pose heading")?;
        }
        for (i, g) in p.goals.iter_mut().enumerate() {
            if present & (1 << i) != 0 {
                let pos = read_point(r)?;
                let b = r.bytes(4, "pose goal")?;
                *g = Some(Goal {
                    pos,
                    rot: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                });
            }
        }
        for (i, bend) in p.bends.iter_mut().enumerate() {
            if present & (1 << (7 + i)) != 0 {
                *bend = Some(read_point(r)?);
            }
        }
        for (i, f) in p.fingers.iter_mut().enumerate() {
            if present & (1 << (11 + i)) != 0 {
                let b = r.bytes(FINGERS, "pose fingers")?;
                *f = Some(std::array::from_fn(|j| b[j] as i8));
            }
        }
        if present & (1 << 13) != 0 {
            let b = r.bytes(3, "pose eyes")?;
            p.eyes = Some(Eyes {
                look: [b[0] as i8, b[1] as i8],
                closed: b[2],
            });
        }
        if has(LOOK) {
            let b = r.bytes(2, "pose look")?;
            p.look = i16::from_le_bytes([b[0], b[1]]);
        }
        if has(PLATFORM) {
            p.platform = Platform::read(r)?;
        }
        if has(PARAMS) {
            p.params = r.blob(MAX_PARAMS, "params")?.to_vec();
        }
        if has(ASIDE) {
            let b = r.bytes(2, "pose aside")?;
            p.aside = i16::from_le_bytes([b[0], b[1]]);
        }
        Ok(Update {
            seq,
            back,
            changed,
            pose: p,
        })
    }
}

fn write_point(out: &mut Vec<u8>, p: Point) {
    for v in p.0 {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

fn read_point(r: &mut Reader<'_>) -> Result<Point, Error> {
    let b = r.bytes(6, "pose point")?;
    Ok(Point(std::array::from_fn(|i| {
        i16::from_le_bytes([b[2 * i], b[2 * i + 1]])
    })))
}

impl Pose {
    /// The root steps nearest to a world position in metres, clamped.
    pub fn root_from_metres(metres: [f32; 3]) -> [i32; 3] {
        metres.map(|m| {
            (f64::from(m) / f64::from(ROOT_STEP))
                .round()
                .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
        })
    }

    /// The root in metres.
    pub fn root_metres(&self) -> [f32; 3] {
        self.root.map(|q| (f64::from(q) * f64::from(ROOT_STEP)) as f32)
    }
}

/// `value / step` rounded and clamped to `i16`.
pub fn quantise(value: f32, step: f32) -> i16 {
    (value / step).round().clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
}

/// Smallest-three rotations: the largest component of a unit quaternion `[x, y, z, w]` is dropped (its index in
/// the top two bits, its sign made positive), the other three stored in 10 bits each over ±1/√2.
pub mod rotation {
    const SCALE: f32 = 511.0 * std::f32::consts::SQRT_2;

    /// The code of `q` (normalised first; a zero quaternion is the identity).
    pub fn encode(q: [f32; 4]) -> u32 {
        let len = q.iter().map(|c| c * c).sum::<f32>().sqrt();
        let q = if len > 0.0 && len.is_finite() {
            q.map(|c| c / len)
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };
        let largest = (0..4).fold(0, |m, i| if q[i].abs() > q[m].abs() { i } else { m });
        let sign = if q[largest] < 0.0 { -1.0 } else { 1.0 };
        let mut code = (largest as u32) << 30;
        let mut shift = 20u32;
        for (i, c) in q.iter().enumerate() {
            if i != largest {
                let v = ((c * sign * SCALE).round().clamp(-511.0, 511.0) as i32 + 511) as u32;
                code |= v << shift;
                shift = shift.saturating_sub(10);
            }
        }
        code
    }

    /// The unit quaternion `[x, y, z, w]` of any code.
    pub fn decode(code: u32) -> [f32; 4] {
        let largest = (code >> 30) as usize;
        let mut small = [20u32, 10, 0].map(|s| (((code >> s) & 0x3ff) as f32 - 511.0) / SCALE);
        let rest: f32 = small.iter().map(|c| c * c).sum();
        let mut q = [0.0; 4];
        let mut k = 0;
        for (i, c) in q.iter_mut().enumerate() {
            if i == largest {
                *c = (1.0 - rest).max(0.0).sqrt();
            } else {
                *c = std::mem::take(&mut small[k]);
                k += 1;
            }
        }
        let len = q.iter().map(|c| c * c).sum::<f32>().sqrt();
        q.map(|c| c / len)
    }
}

/// Whether sequence number `a` is newer than `b`, wrapping.
pub fn newer(a: u16, b: u16) -> bool {
    a != b && a.wrapping_sub(b) < 0x8000
}

/// The sending side of one stream of poses: numbers updates and bases them on the newest acknowledged state still
/// in its history, or sends a full state.
#[derive(Debug, Default)]
pub struct Sender {
    next: u16,
    sent: VecDeque<(u16, Arc<Pose>)>,
    acked: Option<u16>,
}

impl Sender {
    /// The update for `pose`, remembered as a future base.
    pub fn update(&mut self, pose: &Pose) -> Update {
        self.share(&Arc::new(pose.clone()))
    }

    /// [`Sender::update`] keeping a handle on `pose` rather than a copy: a node relays one pose to every receiver, and
    /// each receiver's history would otherwise hold its own.
    pub fn share(&mut self, pose: &Arc<Pose>) -> Update {
        let seq = self.next;
        self.next = seq.wrapping_add(1);
        let base = self
            .acked
            .and_then(|a| self.sent.iter().find(|(s, _)| *s == a))
            .map(|(s, p)| (*s, &**p));
        let update = Update::new(seq, pose, base);
        if self.sent.len() == HISTORY {
            self.sent.pop_front();
        }
        self.sent.push_back((seq, Arc::clone(pose)));
        update
    }

    /// The receiver has update `seq`; unknown or older numbers than the newest acknowledgement are ignored.
    pub fn ack(&mut self, seq: u16) {
        if self.sent(seq) && self.acked.is_none_or(|a| newer(seq, a)) {
            self.acked = Some(seq);
        }
    }

    /// Whether update `seq` is one this sender sent, among the last [`HISTORY`].
    pub fn sent(&self, seq: u16) -> bool {
        self.sent.iter().any(|(s, _)| *s == seq)
    }
}

/// The receiving side of one stream of poses: applies updates to the bases it kept.
#[derive(Debug, Default)]
pub struct Receiver {
    states: VecDeque<(u16, Pose)>,
}

impl Receiver {
    /// The pose `update` stands for, kept as a future base; `None` when it is not newer than the newest state or
    /// its base is gone. Acknowledge `update.seq` only when this returns a pose.
    pub fn receive(&mut self, update: &Update) -> Option<&Pose> {
        let pose = self.peek(update)?;
        Some(self.keep(update.seq, pose))
    }

    /// The pose `update` stands for without keeping it, for checks before [`Receiver::keep`]; `None` as
    /// [`Receiver::receive`].
    pub fn peek(&self, update: &Update) -> Option<Pose> {
        if let Some((newest, _)) = self.states.back()
            && !newer(update.seq, *newest)
        {
            return None;
        }
        Some(match update.base() {
            None => update.apply(&Pose::default()),
            Some(b) => update.apply(&self.states.iter().find(|(s, _)| *s == b)?.1),
        })
    }

    /// Keeps `pose`, which [`Receiver::peek`] gave for update `seq`, as the newest state.
    pub fn keep(&mut self, seq: u16, pose: Pose) -> &Pose {
        if self.states.len() == HISTORY {
            self.states.pop_front();
        }
        self.states.push_back((seq, pose));
        &self.states.back().expect("a state was just pushed").1
    }

    /// The newest pose received.
    pub fn newest(&self) -> Option<&Pose> {
        self.states.back().map(|(_, p)| p)
    }
}
