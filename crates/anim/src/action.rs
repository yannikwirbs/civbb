//! Platform values at rest and state actions: entry operations, pose sources, layer weights, locomotion and audio
//! events.

use civbb_format::animator::{EntryOp, PosePart, PoseSource, Remap};
use civbb_format::audio::{AudioAction, AudioClipIndex, AudioSourceIndex, ClipChoice, ClipOrder, RandomRange};
use civbb_format::state::{Entry, EntryKind, Platform, Range};

/// A platform value's value for an avatar standing still on the ground at its own scale, which an instance starts
/// at (#86); `None` leaves the entry's default until the engine sets it. A creator's default of 0 for `Grounded`
/// would start the avatar falling (VRChat's locomotion layer leaves Standing for SmallHop).
pub fn at_rest(p: Platform) -> Option<f32> {
    use Platform::*;
    match p {
        Grounded | Upright | IsAnimatorEnabled | ScaleFactor | ScaleFactorInverse => Some(1.0),
        AvatarVersion => Some(3.0),
        _ => None,
    }
}

/// The type whose values `e` holds, for [`coerce`]: a float or int with an int range holds whole numbers, and with the
/// range 0 to 1 it is a bool (ADR 0199).
pub fn held(e: &Entry) -> EntryKind {
    match (e.kind, e.range) {
        (EntryKind::Float | EntryKind::Int, Some(Range::Int { min: 0, max: 1 })) => EntryKind::Bool,
        (EntryKind::Float, Some(Range::Int { .. })) => EntryKind::Int,
        (kind, _) => kind,
    }
}

/// `v` as an entry that holds `kind` ([`held`]) takes it: ints round, halves to the even number, bools and triggers are
/// 1 when not 0 (ADR 0011, ADR 0199).
pub fn coerce(kind: EntryKind, v: f32) -> f32 {
    match kind {
        EntryKind::Float => v,
        EntryKind::Int => v.round_ties_even(),
        EntryKind::Bool | EntryKind::Trigger => f32::from(u8::from(v != 0.0)),
    }
}

/// Small deterministic generator for random driver operations (xorshift64*).
#[derive(Clone, Debug)]
pub struct Rng(pub u64);

impl Rng {
    /// Uniform in `[0, 1)`.
    pub fn unit(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Applies entry operations in order.
pub fn drive(ops: &[EntryOp], decls: &[Entry], params: &mut [f32], rng: &mut Rng) {
    for op in ops {
        let kind = |param: u32| held(&decls[param as usize]);
        let (dst, v) = match *op {
            EntryOp::Set { param, value } => (param, value),
            EntryOp::Add { param, value } => (param, params[param as usize] + value),
            EntryOp::Random {
                param,
                min,
                max,
                chance,
            } => {
                let r = rng.unit();
                let v = match kind(param) {
                    EntryKind::Float => min + r * (max - min),
                    // Inclusive integer range.
                    EntryKind::Int => (min + r * (max - min + 1.0)).floor().min(max),
                    EntryKind::Bool | EntryKind::Trigger => f32::from(u8::from(r < chance)),
                };
                (param, v)
            }
            EntryOp::Copy { src, dst, remap } => {
                let v = params[src as usize];
                let v = match remap {
                    Some(Remap {
                        from: [a, b],
                        to: [c, d],
                    }) if b != a => c + (v - a) / (b - a) * (d - c),
                    Some(Remap { to: [c, _], .. }) => c,
                    None => v,
                };
                // Unlike every other conversion, a copy to an int rounds down (ADR 0199).
                (dst, if kind(dst) == EntryKind::Int { v.floor() } else { v })
            }
        };
        params[dst as usize] = coerce(kind(dst), v);
    }
}

/// What an audio action does to its source, for whoever plays the avatar's sounds (ADR 0162). Apply it in the order of
/// the fields: stop the source, change its settings, play it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioEvent {
    /// The source.
    pub source: AudioSourceIndex,
    /// Stop it.
    pub stop: bool,
    /// Its new clip.
    pub clip: Option<Setting<AudioClipIndex>>,
    /// Its new volume.
    pub volume: Option<Setting<f32>>,
    /// Its new pitch.
    pub pitch: Option<Setting<f32>>,
    /// Whether it loops.
    pub looping: Option<Setting<bool>>,
    /// Play its clip from the beginning in so many seconds.
    pub play: Option<f32>,
}

/// A setting an [`AudioEvent`] changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setting<T> {
    /// The new value.
    pub value: T,
    /// Only for a source that is not playing (after the event's own stop).
    pub if_stopped: bool,
}

/// No clip picked yet.
pub const NO_PICK: u32 = u32::MAX;

/// The event of entering a state with `x`. `last` is the position of the clip this action picked last, or
/// [`NO_PICK`].
pub fn audio_enter(x: &AudioAction, params: &[f32], last: &mut u32, rng: &mut Rng) -> AudioEvent {
    let mut draw = |r: RandomRange| Setting {
        value: r.min + rng.unit() * (r.max - r.min),
        if_stopped: r.if_stopped,
    };
    let (volume, pitch) = (x.volume.map(&mut draw), x.pitch.map(&mut draw));
    let clip = x.clip.as_ref().map(|c| {
        let value = pick(c, params, last, rng).map(|i| c.clips[i as usize]);
        (value, c.if_stopped)
    });
    // An entry that names no clip of the choice plays nothing.
    let silent = matches!(clip, Some((None, _)));
    AudioEvent {
        source: x.source,
        stop: x.stop_on_enter,
        clip: clip.and_then(|(value, if_stopped)| value.map(|value| Setting { value, if_stopped })),
        volume,
        pitch,
        looping: x.looping.map(|l| Setting {
            value: l.looping,
            if_stopped: l.if_stopped,
        }),
        play: (x.play_on_enter && !silent).then_some(x.delay),
    }
}

/// The event of leaving a state with `x`, if it does anything then.
pub fn audio_exit(x: &AudioAction) -> Option<AudioEvent> {
    (x.stop_on_exit || x.play_on_exit).then_some(AudioEvent {
        source: x.source,
        stop: x.stop_on_exit,
        clip: None,
        volume: None,
        pitch: None,
        looping: None,
        play: x.play_on_exit.then_some(0.0),
    })
}

/// The position in `c.clips` picked next, kept in `last`.
fn pick(c: &ClipChoice, params: &[f32], last: &mut u32, rng: &mut Rng) -> Option<u32> {
    let n = c.clips.len() as u32;
    let mut below = |n: u32| ((rng.unit() * n as f32) as u32).min(n.saturating_sub(1));
    let i = match c.order {
        ClipOrder::RandomNoRepeat if *last < n && n > 1 => {
            let i = below(n - 1);
            i + u32::from(i >= *last)
        }
        ClipOrder::Random | ClipOrder::RandomNoRepeat => below(n),
        ClipOrder::Cycle => last.wrapping_add(1) % n.max(1),
        ClipOrder::Entry { entry } => {
            let v = params[entry as usize].round();
            // Negative and huge values saturate; both name no clip.
            if v < 0.0 { NO_PICK } else { v as u32 }
        }
    };
    if i >= n {
        return None;
    }
    *last = i;
    Some(i)
}

/// Where each body part takes its pose from, in [`PosePart`] order.
pub type PoseSources = [PoseSource; 10];

/// The index of a part in [`PoseSources`].
pub fn part_index(p: PosePart) -> usize {
    p as usize
}
