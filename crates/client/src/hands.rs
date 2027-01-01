//! Tracked hands (design doc §7, ADR 0129): OpenXR hand joints to Unity's finger muscles, the fingers they curl, the
//! wrist of a hand holding a controller (ADR 0144), and what a hand does that holds none (ADR 0323).

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;
use civbb_anim::muscle::{HAND, HANDS, MUSCLES};
use civbb_core::math::{conj, length, mul, rotate, sub};
use civbb_format::math::{Quat, Vec3};
use civbb_xr::{Fingers, Joints, xr};

use crate::press::PULL;
use crate::vr::{self, HeadsetPoses};

/// `xr::HandJoint` indices: the wrist, the IK's hand device (ADR 0144), and the thumb's metacarpal (its proximal and
/// distal follow).
pub const WRIST: usize = 1;
const THUMB: usize = 2;
/// Each finger's metacarpal (index, middle, ring, little); its proximal, intermediate and distal follow.
const FINGERS: [usize; 4] = [6, 11, 16, 21];
/// The tips of the thumb and the index finger.
const TIPS: [usize; 2] = [5, 10];

/// A bare hand pinches with its tips this close, metres, and lets go past the second.
const PINCH: [f32; 2] = [0.02, 0.035];

/// The thumb metacarpal's angle from the wrist's forward towards the thumb side at `Thumb.1 Stretched` 0, degrees;
/// each unit is half the muscle's span. A first guess until a headset check (#174).
const THUMB_ACROSS: f32 = 25.0;
/// The thumb metacarpal's angle out of the back of the hand's plane towards the palm at `Thumb.Spread` 0, degrees;
/// each unit is the muscle's range. A first guess until a headset check (#174).
const THUMB_OUT: f32 = 20.0;
/// The most a tracked thumb's base turns, degrees per second (ADR 0332). Joints flip it by 30 degrees in one frame;
/// a headset recording's real thumbs stayed under 375 in 99.9 % of frames (#403).
const THUMB_SPEED: f32 = 400.0;

/// The grip pose's axes in the hand joints' frame (left, right): +X out of the left palm and into the right one, -Z
/// through the fist from the little finger to the thumb, as OpenXR defines both.
const GRIP: [Quat; 2] = [[0.5, -0.5, -0.5, 0.5], [0.5, 0.5, 0.5, 0.5]];
/// The wrist joint from a controller's grip, in the hand joints' frame (+Y out of the back of the hand, +Z from the
/// fingers towards the arm), metres: the grip lines up with the palm's centre (OpenXR), the wrist half a palm behind
/// it and inside the hand. A first guess until a headset check (#174, ADR 0144).
const WRIST_FROM_GRIP: Vec3 = [0.0, 0.02, 0.06];

fn quat(p: &xr::Posef) -> Quat {
    let o = p.orientation;
    [o.x, o.y, o.z, o.w]
}

/// Where joint `child`'s bone points in joint `parent`'s frame.
fn direction(joints: &Joints, parent: usize, child: usize) -> Vec3 {
    rotate(mul(conj(quat(&joints[parent])), quat(&joints[child])), [0.0, 0.0, -1.0])
}

/// A bone direction in its parent joint's frame as the parent's bend towards the palm (-Y) and then sideways
/// towards +X, degrees.
fn bend([x, y, z]: Vec3) -> (f32, f32) {
    ((-y).atan2(-z).to_degrees(), x.atan2(y.hypot(z)).to_degrees())
}

/// Degrees per unit of muscle `m` in Unity's default range: half its span.
fn unit(m: usize) -> f32 {
    (MUSCLES[m].max - MUSCLES[m].min) / 2.0
}

/// One hand's finger muscles from its joints (the `right` hand's or the left's), in [`HAND`] order: each stretch +1
/// straight and -1 bent by its muscle's span, each spread the sideways angle over its range, positive apart (index
/// and middle towards the thumb, ring and little away from it).
pub fn muscles(joints: &Joints, right: bool) -> [f32; HAND] {
    let first = HANDS[usize::from(right)];
    // +X is towards the thumb on the left hand, towards the little finger on the right.
    let thumbward = if right { -1.0 } else { 1.0 };
    let stretch = |i: usize, parent: usize| 1.0 - bend(direction(joints, parent, parent + 1)).0 / unit(first + i);
    let mut out = [0.0; HAND];
    // The thumb's metacarpal against the wrist: across the palm and out of it; then its two joints.
    let [x, y, z] = direction(joints, WRIST, THUMB);
    let across = (thumbward * x).atan2(-z).to_degrees();
    let out_of = (-y).atan2(x.hypot(z)).to_degrees();
    out[0] = (across - THUMB_ACROSS) / unit(first);
    out[1] = (out_of - THUMB_OUT) / unit(first + 1);
    out[2] = stretch(2, THUMB);
    out[3] = stretch(3, THUMB + 1);
    for (k, &base) in FINGERS.iter().enumerate() {
        let i = 4 + 4 * k;
        let apart = if k < 2 { thumbward } else { -thumbward };
        out[i] = stretch(i, base);
        out[i + 1] = apart * bend(direction(joints, base, base + 1)).1 / unit(first + i + 1);
        out[i + 2] = stretch(i + 2, base + 1);
        out[i + 3] = stretch(i + 3, base + 2);
    }
    out.map(|v| v.clamp(-1.0, 1.0))
}

/// The fingers a tracked hand curls (thumb, index, middle, ring, little): those whose stretches average below 0, bent
/// past half their span; the thumb by its two joints.
pub fn curled(muscles: &[f32; HAND]) -> [bool; 5] {
    let mut out = [(muscles[2] + muscles[3]) < 0.0; 5];
    for (k, c) in out.iter_mut().enumerate().skip(1) {
        let i = 4 * k;
        *c = muscles[i] + muscles[i + 2] + muscles[i + 3] < 0.0;
    }
    out
}

/// How far a tracked index finger is bent, 0 straight to 1 fully: the gesture weight a trigger's pull gives otherwise.
pub fn pull(muscles: &[f32; HAND]) -> f32 {
    let index = (muscles[4] + muscles[6] + muscles[7]) / 3.0;
    ((1.0 - index) / 2.0).clamp(0.0, 1.0)
}

/// The muscles a hand shows `dt` seconds after it showed `was`: `now`, but the thumb's base (its first two muscles)
/// no further from `was` than a thumb turns (ADR 0332). Without `was`, `now`. What isn't finite there stays as it was,
/// so that it doesn't last.
pub(crate) fn steady(was: Option<[f32; HAND]>, now: [f32; HAND], dt: f32) -> [f32; HAND] {
    let mut out = now;
    for i in 0..2 {
        if !now[i].is_finite() {
            out[i] = was.map_or(0.0, |w| w[i]);
        } else if let Some(was) = was {
            // The left hand's muscles have the right hand's ranges.
            let step = THUMB_SPEED * dt / unit(HANDS[0] + i);
            out[i] = was[i] + (now[i] - was[i]).clamp(-step, step);
        }
    }
    out
}

/// The wrist joint of the hand holding a controller at `grip` (the `right` one's or the left's): the grip's axes
/// turned back to the hand joints' and carried to the wrist, so a hand is placed alike with and without tracked joints.
pub fn wrist(grip: &xr::Posef, right: bool) -> xr::Posef {
    let rot = mul(quat(grip), conj(GRIP[usize::from(right)]));
    let p = grip.position;
    let [px, py, pz] = rotate(rot, WRIST_FROM_GRIP);
    let [x, y, z, w] = rot;
    xr::Posef {
        orientation: xr::Quaternionf { x, y, z, w },
        position: xr::Vector3f {
            x: p.x + px,
            y: p.y + py,
            z: p.z + pz,
        },
    }
}

/// One hand's state across frames.
#[derive(Clone, Copy, Debug, Default)]
struct Hand {
    /// What its trigger and grip say: the controller's, or for a bare hand the pinch as the trigger.
    fingers: Option<Fingers>,
    /// Closed as around something ([`vr::closed`]).
    closed: bool,
    /// The holding fingers were all seen open since the controller fell silent.
    seen_open: bool,
    /// No controller is in it: the joints say what it does.
    bare: bool,
    pinched: bool,
    /// While bare and closed: the index finger was straight since it closed, and is bent again.
    straight: bool,
    bent: bool,
}

impl Hand {
    /// Weighs the controller against the joints. A controller that tells nothing is none once the joints were seen
    /// open (an Index controller's are curled round its grip from the start), until it tells something.
    fn feel(&mut self, fingers: Option<Fingers>, joints: Option<&Joints>, right: bool) {
        let tracked = joints.map(|j| muscles(j, right));
        let silent = fingers.is_none_or(|f| f.trigger <= 0.0 && f.squeeze <= 0.0 && !f.trigger_touch && !f.thumb);
        let open = tracked.is_some_and(|m| !curled(&m)[2..].contains(&true));
        // Lost joints leave a closed hand as it was; an open one has to be seen open again, since the first joints
        // after a gap (controllers put down) may be those of a relaxed, curled hand.
        self.seen_open = silent && (open || self.seen_open && (tracked.is_some() || self.closed));
        self.bare = self.seen_open && (tracked.is_some() || self.bare);
        let controller = fingers.filter(|_| !self.bare);
        // Without a controller and never seen open, a hand does not newly close.
        let may_close = self.closed || self.bare || fingers.is_some();
        self.closed = vr::closed(self.closed, controller.as_ref(), tracked.as_ref()) && may_close;
        let apart = joints.map(|j| {
            let [a, b] = TIPS.map(|t| j[t].position);
            length(sub([a.x, a.y, a.z], [b.x, b.y, b.z]))
        });
        let near = PINCH[usize::from(self.pinched)];
        self.pinched = self.bare && !self.closed && apart.is_some_and(|d| d < near);
        self.fingers = if self.bare {
            Some(Fingers {
                trigger: f32::from(u8::from(self.pinched)),
                ..Fingers::default()
            })
        } else {
            fingers
        };
        if !(self.bare && self.closed) {
            (self.straight, self.bent) = (false, false);
        } else if let Some(m) = tracked {
            // The fist has its index finger bent already: it counts once it was straight.
            let pull = pull(&m);
            self.straight |= pull < PULL[1];
            self.bent = self.straight && pull >= PULL[usize::from(self.bent)];
        }
    }
}

/// What each hand does this frame, for all that reads triggers and grips; the headset's poses stay as told.
#[derive(Resource, Debug, Default)]
pub(crate) struct Felt([Hand; 2]);

impl Felt {
    pub(crate) fn closed(&self) -> [bool; 2] {
        self.0.map(|h| h.closed)
    }

    pub(crate) fn bare(&self, hand: usize) -> bool {
        self.0[hand].bare
    }

    /// Whether each hand's trigger is pulled, or a bare hand pinches.
    pub(crate) fn pulls(&self) -> [bool; 2] {
        self.0.map(|h| h.fingers.is_some_and(|f| f.trigger >= PULL[0]))
    }
}

/// The system of `PosesIn` before all that reads the hands.
pub(crate) fn hands_system(poses: Res<HeadsetPoses>, mut felt: ResMut<Felt>) {
    for (h, hand) in felt.0.iter_mut().enumerate() {
        hand.feel(poses.0.fingers[h], poses.0.hands[h].as_ref(), h == 1);
    }
}

/// The headset as what reads its triggers is to see it.
#[derive(SystemParam)]
pub(crate) struct Headset<'w> {
    poses: Option<Res<'w, HeadsetPoses>>,
    felt: Option<Res<'w, Felt>>,
}

impl Headset<'_> {
    /// The poses with each hand's fingers as it uses them.
    pub(crate) fn felt(&self) -> Option<HeadsetPoses> {
        let mut out = self.poses.as_ref()?.0;
        if let Some(felt) = &self.felt {
            out.fingers = felt.0.map(|h| h.fingers);
        }
        Some(HeadsetPoses(out))
    }

    /// For a bare closed hand: whether its index finger uses what it holds.
    pub(crate) fn used(&self, hand: usize) -> Option<bool> {
        let hand = self.felt.as_ref()?.0[hand];
        (hand.bare && hand.closed).then_some(hand.bent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A right hand open or with all fingers bent, the tips of thumb and index finger `apart` metres from each other.
    fn joints(fist: bool, apart: f32) -> Joints {
        let at = |x| xr::Posef {
            orientation: xr::Quaternionf {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            position: xr::Vector3f { x, y: 0.0, z: 0.0 },
        };
        let mut out = [at(0.0); 26];
        out[TIPS[1]] = at(apart);
        if fist {
            for base in FINGERS {
                for (k, joint) in out[base + 1..base + 4].iter_mut().enumerate() {
                    // Each joint bends by 80 degrees towards the palm (about -X).
                    let (s, c) = (-40f32.to_radians() * (k + 1) as f32).sin_cos();
                    (joint.orientation.x, joint.orientation.w) = (s, c);
                }
            }
        }
        out
    }

    #[test]
    fn a_pinch_is_a_pull_and_a_fist_is_none() {
        let mut hand = Hand::default();
        let mut pulls = |fist, apart| {
            hand.feel(Some(Fingers::default()), Some(&joints(fist, apart)), true);
            hand.fingers.is_some_and(|f| f.trigger >= 1.0)
        };
        for (apart, pulled) in [
            (0.1, false),
            (0.03, false),
            (0.01, true),
            (0.03, true),
            (0.04, false),
            (0.03, false),
        ] {
            assert_eq!(pulls(false, apart), pulled, "{apart}");
        }
        // Three fingers closed with the tips together, and a pinch that they close on.
        assert!(!pulls(true, 0.01));
        assert!(pulls(false, 0.01));
        assert!(!pulls(true, 0.01));
    }

    #[test]
    fn a_thumb_value_that_is_not_finite_does_not_last() {
        let bad = [f32::NAN; HAND];
        for was in [None, Some([0.5; HAND])] {
            let shown = steady(was, bad, 0.01);
            assert_eq!(shown[..2], [was.map_or(0.0, |_| 0.5); 2]);
        }
    }
}
