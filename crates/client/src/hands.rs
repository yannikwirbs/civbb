//! Tracked hands (design doc §7, ADR 0129): OpenXR hand joints to Unity's finger muscles, the fingers they curl, and
//! the wrist of a hand holding a controller (ADR 0144).

use civbb_anim::muscle::{HAND, HANDS, MUSCLES};
use civbb_core::math::{conj, mul, rotate};
use civbb_format::math::{Quat, Vec3};
use civbb_xr::{Joints, xr};

/// `xr::HandJoint` indices: the wrist, the IK's hand device (ADR 0144), and the thumb's metacarpal (its proximal and
/// distal follow).
pub const WRIST: usize = 1;
const THUMB: usize = 2;
/// Each finger's metacarpal (index, middle, ring, little); its proximal, intermediate and distal follow.
const FINGERS: [usize; 4] = [6, 11, 16, 21];

/// The thumb metacarpal's angle from the wrist's forward towards the thumb side at `Thumb.1 Stretched` 0, degrees;
/// each unit is half the muscle's span. A first guess until a headset check (#174).
const THUMB_ACROSS: f32 = 25.0;
/// The thumb metacarpal's angle out of the back of the hand's plane towards the palm at `Thumb.Spread` 0, degrees;
/// each unit is the muscle's range. A first guess until a headset check (#174).
const THUMB_OUT: f32 = 20.0;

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
