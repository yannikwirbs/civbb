//! Generated emotes for the SDK's emote clips (ADR 0250): a few key poses each, with sines for what repeats.

use std::f32::consts::{PI, TAU};

use super::poses::{Hand, Kind, P, bend, hands, pose, stand, thigh};

/// The emotes, each named after its proxy clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Emote {
    /// The right hand raised beside the head, waving.
    Wave,
    /// Clapping before the chest.
    Clap {
        /// On a chair.
        seated: bool,
    },
    /// The right arm and index finger straight ahead.
    Point {
        /// On a chair.
        seated: bool,
    },
    /// Both hands up, pumping.
    Cheer,
    /// A four-second dance to eight beats.
    Dance,
    /// Head hung, kicking at the floor.
    SadKick,
    /// A backflip from a squat.
    Backflip,
    /// Falling onto the back and staying there.
    Die,
    /// Getting up from [`Emote::Die`]'s last pose.
    GetUp,
    /// Seated, the right hand up.
    RaiseHand,
    /// Seated, drumming in the air above the thighs.
    Drum,
    /// Seated, shaking with laughter.
    Laugh,
    /// Seated, shaking the head with the hands open to the sides.
    Disbelief,
    /// Seated, shaking the head with a finger raised.
    Disapprove,
    /// Seated, shaking the right fist.
    ShakeFist,
}

/// One arm: down-up, front-back, twist, forearm stretch and forearm twist. Found by searching for the hand
/// positions on the generated humanoid.
type Arm = [f32; 5];

const WAVING: Arm = [0.43, 0.15, 0.89, 0.1, -0.12];
const CLOSED: Arm = [-1.0, -0.19, 0.26, -0.12, -0.2];
const APART: Arm = [-0.62, -0.03, 0.29, -0.2, 0.09];
const AHEAD: Arm = [0.14, -0.6, -0.24, 0.92, -0.1];
const HIGH: Arm = [0.88, 0.06, 0.75, 0.34, -0.06];
const HALF_HIGH: Arm = [0.39, 0.12, 0.74, -0.39, -0.22];
const RAISED: Arm = [0.81, 0.04, 0.75, -0.01, -0.12];
const DRUM_UP: Arm = [-0.14, 0.0, -0.2, -0.11, -0.49];
const DRUM_DOWN: Arm = [-0.62, -0.05, 0.14, 0.4, -0.82];
const OPEN: Arm = [-0.32, 0.07, 0.8, 0.25, 1.0];
const FINGER: Arm = [-0.36, -0.11, 0.37, -0.34, 0.0];
const FIST: Arm = [0.1, -0.25, 0.57, -0.29, 0.31];

/// Moves `side`'s arm a share `k` of the way to `to`.
fn reach(p: &mut P, side: &str, to: Arm, k: f32) {
    let muscles = [
        "Arm Down-Up",
        "Arm Front-Back",
        "Arm Twist In-Out",
        "Forearm Stretch",
        "Forearm Twist In-Out",
    ];
    for (muscle, to) in muscles.into_iter().zip(to) {
        let name = format!("{side} {muscle}");
        let from = p.get(&name);
        p.set(&name, from + k * (to - from));
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// 0 up to `from`, 1 from `from + ease` to `to - ease`, 0 again from `to`.
fn window(t: f32, from: f32, to: f32, ease: f32) -> f32 {
    smooth((t - from) / ease) * smooth((to - t) / ease)
}

/// The pose at `t` between the key poses around it.
fn between(keys: &[(f32, P)], t: f32) -> P {
    let next = keys.iter().position(|k| k.0 > t).unwrap_or(keys.len() - 1).max(1);
    let ((t0, a), (t1, b)) = (keys[next - 1], keys[next]);
    let k = smooth((t - t0) / (t1 - t0));
    let mix = |a: f32, b: f32| a + k * (b - a);
    P {
        m: std::array::from_fn(|i| mix(a.m[i], b.m[i])),
        pitch: mix(a.pitch, b.pitch),
        lift: mix(a.lift, b.lift),
    }
}

/// Standing with both knees bent by `knee` degrees, the feet under the hips.
fn knees(knee: f32) -> P {
    let mut p = stand();
    p.both("Upper Leg Front-Back", thigh(knee / 2.0));
    p.both("Lower Leg Stretch", bend(knee));
    p
}

/// A squat or tuck: thighs forward, knees bent and the body pitched, in degrees.
fn squat(hip: f32, knee: f32, pitch: f32) -> P {
    let mut p = stand();
    p.both("Upper Leg Front-Back", thigh(hip));
    p.both("Lower Leg Stretch", bend(knee));
    p.pitch = pitch.to_radians();
    p
}

impl Emote {
    /// Seconds per cycle or for the whole clip, and whether it loops.
    pub(super) fn timing(self) -> (f32, bool) {
        match self {
            Emote::Wave => (3.0, false),
            Emote::Clap { .. } | Emote::Cheer | Emote::Drum => (1.0, true),
            Emote::Point { .. } | Emote::SadKick | Emote::GetUp | Emote::Laugh | Emote::ShakeFist => (2.5, false),
            Emote::Dance => (4.0, true),
            Emote::Backflip => (2.0, false),
            Emote::Die => (1.5, false),
            Emote::RaiseHand => (2.0, true),
            Emote::Disbelief | Emote::Disapprove => (3.0, false),
        }
    }

    /// Whether it plays on a chair.
    pub(super) fn seated(self) -> bool {
        use Emote::*;
        matches!(
            self,
            Clap { seated: true }
                | Point { seated: true }
                | RaiseHand
                | Drum
                | Laugh
                | Disbelief
                | Disapprove
                | ShakeFist
        )
    }

    /// The fingers' shape, for emotes where it matters, and whether both hands have it; else the right one only.
    pub(super) fn hand(self) -> Option<(Hand, bool)> {
        match self {
            Emote::Point { .. } | Emote::Disapprove => Some((Hand::Point, false)),
            Emote::ShakeFist => Some((Hand::Fist, false)),
            Emote::Clap { .. } => Some((Hand::Flat, true)),
            _ => None,
        }
    }

    /// The pose at normalised time `t` (0 to 1). [`Emote::Clap`]'s hands close by `closed` of the way from apart to
    /// closed; no other emote reads it.
    pub(super) fn pose(self, t: f32, closed: f32) -> P {
        use Emote::*;
        let mut p = if self.seated() { pose(Kind::Sit, 0.0) } else { stand() };
        // In and out again over a clip that ends as it began.
        let held = window(t, 0.0, 1.0, 0.2);
        // `n` whole waves per clip.
        let wave = |n: f32| (TAU * n * t).sin();
        let beat = |n: f32| 0.5 + 0.5 * (TAU * n * t).cos();
        match self {
            Wave => {
                reach(&mut p, "Right", WAVING, window(t, 0.0, 0.72, 0.14));
                let waving = window(t, 0.08, 0.6, 0.06) * (TAU * (t - 0.1) / 0.14).sin();
                p.add("Right Forearm Stretch", 0.4 * waving);
                p.set("Head Tilt Left-Right", 0.15 * window(t, 0.0, 0.72, 0.14));
            }
            Clap { .. } => {
                for side in ["Left", "Right"] {
                    reach(&mut p, side, APART, 1.0);
                    reach(&mut p, side, CLOSED, closed * beat(2.0));
                }
            }
            Point { seated } => {
                let out = if seated { held } else { window(t, 0.0, 0.75, 0.15) };
                reach(&mut p, "Right", AHEAD, out);
            }
            Cheer => {
                p = knees(20.0 * beat(2.0));
                for side in ["Left", "Right"] {
                    reach(&mut p, side, HALF_HIGH, 1.0);
                    reach(&mut p, side, HIGH, 1.0 - beat(2.0));
                }
                p.set("Head Nod Down-Up", 0.3);
            }
            Dance => {
                p = knees(10.0 + 45.0 * (1.0 - beat(8.0)));
                // The arms take turns: one up while the other is down, every two beats.
                let up = 0.5 + 0.5 * wave(4.0);
                for (side, k) in [("Left", 1.0 - up), ("Right", up)] {
                    reach(&mut p, side, APART, 1.0);
                    reach(&mut p, side, HALF_HIGH, k);
                }
                p.set("Spine Left-Right", 0.25 * wave(4.0));
                p.set("Chest Twist Left-Right", 0.35 * wave(2.0));
                p.set("Head Nod Down-Up", 0.2 * (beat(8.0) - 0.5));
            }
            SadKick => {
                let sad = |hip: f32, knee: f32| {
                    // The pitch is the spine's bend: the body's orientation keeps the legs under the hips.
                    let mut p = squat(0.0, 0.0, 25.0);
                    p.set("Right Upper Leg Front-Back", thigh(hip));
                    p.set("Right Lower Leg Stretch", bend(knee));
                    p.set("Head Nod Down-Up", -0.8);
                    p.set("Neck Nod Down-Up", -0.5);
                    p.set("Spine Front-Back", -0.5);
                    p.set("Chest Front-Back", -0.4);
                    p.both("Arm Down-Up", -0.6);
                    p
                };
                let keys = [
                    (0.0, stand()),
                    (0.22, sad(-15.0, 20.0)),
                    (0.4, sad(35.0, 5.0)),
                    (0.56, sad(0.0, 0.0)),
                    (0.75, stand()),
                    (1.0, stand()),
                ];
                p = between(&keys, t);
            }
            Backflip => {
                let mut crouch = squat(70.0, 100.0, 25.0);
                crouch.both("Arm Front-Back", 0.35);
                let mut leap = squat(0.0, 0.0, 0.0);
                reach(&mut leap, "Left", HIGH, 1.0);
                reach(&mut leap, "Right", HIGH, 1.0);
                let mut tuck = squat(80.0, 100.0, 0.0);
                reach(&mut tuck, "Left", APART, 1.0);
                reach(&mut tuck, "Right", APART, 1.0);
                let keys = [
                    (0.0, stand()),
                    (0.16, crouch),
                    (0.32, leap),
                    (0.52, tuck),
                    (0.58, tuck),
                    (0.7, squat(60.0, 80.0, 0.0)),
                    (0.8, stand()),
                    (1.0, stand()),
                ];
                p = between(&keys, t);
                // One whole turn backwards in the air, on top of the keys' lean.
                let air = ((t - 0.25) / 0.45).clamp(0.0, 1.0);
                p.pitch -= TAU * (0.75 * air + 0.25 * smooth(air));
                p.lift = 0.6 * (PI * air).sin();
            }
            Die => {
                let mut buckle = squat(35.0, 70.0, -5.0);
                buckle.set("Head Nod Down-Up", 0.5);
                buckle.both("Arm Down-Up", 0.0);
                let lie = pose(Kind::Lie, 0.0);
                p = between(&[(0.0, stand()), (0.25, buckle), (0.7, lie), (1.0, lie)], t);
            }
            GetUp => {
                let mut sit = pose(Kind::FloorSit, 0.0);
                sit.pitch = (-10f32).to_radians();
                let mut haunches = squat(105.0, 130.0, 25.0);
                haunches.both("Arm Front-Back", -0.5);
                let keys = [
                    (0.0, pose(Kind::Lie, 0.0)),
                    (0.3, sit),
                    (0.52, haunches),
                    (0.75, stand()),
                    (1.0, stand()),
                ];
                p = between(&keys, t);
            }
            RaiseHand => {
                reach(&mut p, "Right", RAISED, 1.0);
                p.add("Right Forearm Stretch", 0.05 * wave(1.0));
            }
            Drum => {
                for (side, k) in [("Left", 1.0 - beat(2.0)), ("Right", beat(2.0))] {
                    reach(&mut p, side, DRUM_UP, 1.0);
                    reach(&mut p, side, DRUM_DOWN, k);
                }
                p.set("Head Nod Down-Up", 0.15 * wave(2.0));
            }
            Laugh => {
                let shake = wave(6.0);
                p.set("Chest Front-Back", held * (0.15 + 0.2 * shake));
                p.set("Spine Front-Back", held * 0.15);
                p.set("Head Nod Down-Up", held * (0.3 + 0.25 * shake));
                for side in ["Left", "Right"] {
                    reach(&mut p, side, DRUM_DOWN, held);
                }
            }
            Disbelief => {
                for side in ["Left", "Right"] {
                    reach(&mut p, side, OPEN, held);
                }
                p.set("Head Turn Left-Right", held * 0.6 * wave(3.0));
                p.set("Head Nod Down-Up", held * 0.2);
            }
            Disapprove => {
                reach(&mut p, "Right", FINGER, held);
                p.set("Head Turn Left-Right", held * 0.6 * wave(3.0));
                p.set("Head Nod Down-Up", held * -0.25);
            }
            ShakeFist => {
                reach(&mut p, "Right", FIST, held);
                p.add("Right Forearm Stretch", held * 0.3 * wave(7.0));
                p.set("Head Nod Down-Up", held * -0.2);
            }
        }
        if let Some((hand, both)) = self.hand() {
            p.take_hand(&hands(hand), both);
        }
        p
    }
}
