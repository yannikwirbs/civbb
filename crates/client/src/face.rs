//! Face and eye tracking (design doc §7, ADR 0132): the runtime's face weights (XR_FB_face_tracking2 or
//! XR_HTC_facial_tracking) as Unified Expressions shapes, the eye gaze as look directions, both written into the
//! player's avatar as VRCFaceTracking's `v2/` parameters, simplified and binary ones included, so face-tracking
//! avatars work unchanged.

use std::collections::HashMap;

use bevy_ecs::prelude::*;
use civbb_anim::eyes::Gaze;
use civbb_core::math::{conj, mul, rotate};
use civbb_format::state::{EntryIndex, StateTable};
use civbb_xr::xr::sys::{EyeExpressionHTC as E, FaceExpression2FB as F, LipExpressionHTC as L};
use civbb_xr::{Face, xr};

use crate::frame::Shows;
use crate::island::Island;
use crate::player::Player;
use crate::vr::HeadsetPoses;

macro_rules! shapes {
    ($($s:ident),* $(,)?) => {
        /// The Unified Expressions shapes the face trackers give, in its documentation's order.
        #[allow(missing_docs)] // The names are Unified Expressions'.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Shape { $($s),* }

        /// Each [`Shape`]'s parameter name.
        pub const SHAPES: [&str; [$(stringify!($s)),*].len()] = [$(concat!("v2/", stringify!($s))),*];
    };
}

shapes!(
    EyeLookOutRight,
    EyeLookInRight,
    EyeLookUpRight,
    EyeLookDownRight,
    EyeLookOutLeft,
    EyeLookInLeft,
    EyeLookUpLeft,
    EyeLookDownLeft,
    EyeClosedRight,
    EyeClosedLeft,
    EyeSquintRight,
    EyeSquintLeft,
    EyeWideRight,
    EyeWideLeft,
    BrowPinchRight,
    BrowPinchLeft,
    BrowLowererRight,
    BrowLowererLeft,
    BrowInnerUpRight,
    BrowInnerUpLeft,
    BrowOuterUpRight,
    BrowOuterUpLeft,
    NoseSneerRight,
    NoseSneerLeft,
    CheekSquintRight,
    CheekSquintLeft,
    CheekPuffRight,
    CheekPuffLeft,
    CheekSuckRight,
    CheekSuckLeft,
    JawOpen,
    MouthClosed,
    JawRight,
    JawLeft,
    JawForward,
    LipSuckUpperRight,
    LipSuckUpperLeft,
    LipSuckLowerRight,
    LipSuckLowerLeft,
    LipFunnelUpperRight,
    LipFunnelUpperLeft,
    LipFunnelLowerRight,
    LipFunnelLowerLeft,
    LipPuckerUpperRight,
    LipPuckerUpperLeft,
    LipPuckerLowerRight,
    LipPuckerLowerLeft,
    MouthUpperUpRight,
    MouthUpperUpLeft,
    MouthLowerDownRight,
    MouthLowerDownLeft,
    MouthUpperRight,
    MouthUpperLeft,
    MouthLowerRight,
    MouthLowerLeft,
    MouthCornerPullRight,
    MouthCornerPullLeft,
    MouthCornerSlantRight,
    MouthCornerSlantLeft,
    MouthFrownRight,
    MouthFrownLeft,
    MouthStretchRight,
    MouthStretchLeft,
    MouthDimpleRight,
    MouthDimpleLeft,
    MouthRaiserUpper,
    MouthRaiserLower,
    MouthPressRight,
    MouthPressLeft,
    MouthTightenerRight,
    MouthTightenerLeft,
    TongueOut,
    TongueUp,
    TongueDown,
    TongueRight,
    TongueLeft,
    TongueRoll,
);

use Shape::*;

/// XR_FB_face_tracking2's weights as shapes (VRCFaceTracking's Meta table); a weight may feed several.
const FB: [(F, Shape); 72] = [
    (F::BROW_LOWERER_L, BrowLowererLeft),
    (F::BROW_LOWERER_L, BrowPinchLeft),
    (F::BROW_LOWERER_R, BrowLowererRight),
    (F::BROW_LOWERER_R, BrowPinchRight),
    (F::CHEEK_PUFF_L, CheekPuffLeft),
    (F::CHEEK_PUFF_R, CheekPuffRight),
    (F::CHEEK_RAISER_L, CheekSquintLeft),
    (F::CHEEK_RAISER_R, CheekSquintRight),
    (F::CHEEK_SUCK_L, CheekSuckLeft),
    (F::CHEEK_SUCK_R, CheekSuckRight),
    (F::CHIN_RAISER_B, MouthRaiserLower),
    (F::CHIN_RAISER_T, MouthRaiserUpper),
    (F::DIMPLER_L, MouthDimpleLeft),
    (F::DIMPLER_R, MouthDimpleRight),
    (F::EYES_CLOSED_L, EyeClosedLeft),
    (F::EYES_CLOSED_R, EyeClosedRight),
    (F::INNER_BROW_RAISER_L, BrowInnerUpLeft),
    (F::INNER_BROW_RAISER_R, BrowInnerUpRight),
    (F::JAW_DROP, JawOpen),
    (F::JAW_SIDEWAYS_LEFT, JawLeft),
    (F::JAW_SIDEWAYS_RIGHT, JawRight),
    (F::JAW_THRUST, JawForward),
    (F::LID_TIGHTENER_L, EyeSquintLeft),
    (F::LID_TIGHTENER_R, EyeSquintRight),
    (F::LIP_CORNER_DEPRESSOR_L, MouthFrownLeft),
    (F::LIP_CORNER_DEPRESSOR_R, MouthFrownRight),
    (F::LIP_CORNER_PULLER_L, MouthCornerPullLeft),
    (F::LIP_CORNER_PULLER_L, MouthCornerSlantLeft),
    (F::LIP_CORNER_PULLER_R, MouthCornerPullRight),
    (F::LIP_CORNER_PULLER_R, MouthCornerSlantRight),
    (F::LIP_FUNNELER_LB, LipFunnelLowerLeft),
    (F::LIP_FUNNELER_LT, LipFunnelUpperLeft),
    (F::LIP_FUNNELER_RB, LipFunnelLowerRight),
    (F::LIP_FUNNELER_RT, LipFunnelUpperRight),
    (F::LIP_PRESSOR_L, MouthPressLeft),
    (F::LIP_PRESSOR_R, MouthPressRight),
    (F::LIP_PUCKER_L, LipPuckerUpperLeft),
    (F::LIP_PUCKER_L, LipPuckerLowerLeft),
    (F::LIP_PUCKER_R, LipPuckerUpperRight),
    (F::LIP_PUCKER_R, LipPuckerLowerRight),
    (F::LIP_STRETCHER_L, MouthStretchLeft),
    (F::LIP_STRETCHER_R, MouthStretchRight),
    (F::LIP_SUCK_LB, LipSuckLowerLeft),
    (F::LIP_SUCK_LT, LipSuckUpperLeft),
    (F::LIP_SUCK_RB, LipSuckLowerRight),
    (F::LIP_SUCK_RT, LipSuckUpperRight),
    (F::LIP_TIGHTENER_L, MouthTightenerLeft),
    (F::LIP_TIGHTENER_R, MouthTightenerRight),
    (F::LIPS_TOWARD, MouthClosed),
    (F::LOWER_LIP_DEPRESSOR_L, MouthLowerDownLeft),
    (F::LOWER_LIP_DEPRESSOR_R, MouthLowerDownRight),
    (F::MOUTH_LEFT, MouthUpperLeft),
    (F::MOUTH_LEFT, MouthLowerLeft),
    (F::MOUTH_RIGHT, MouthUpperRight),
    (F::MOUTH_RIGHT, MouthLowerRight),
    (F::NOSE_WRINKLER_L, NoseSneerLeft),
    (F::NOSE_WRINKLER_R, NoseSneerRight),
    (F::OUTER_BROW_RAISER_L, BrowOuterUpLeft),
    (F::OUTER_BROW_RAISER_R, BrowOuterUpRight),
    (F::UPPER_LID_RAISER_L, EyeWideLeft),
    (F::UPPER_LID_RAISER_R, EyeWideRight),
    (F::UPPER_LIP_RAISER_L, MouthUpperUpLeft),
    (F::UPPER_LIP_RAISER_R, MouthUpperUpRight),
    (F::TONGUE_OUT, TongueOut),
    // Valid only while the runtime says they follow the eyes. Left and right are the user's: the left eye looking
    // left looks out, the right eye looking left looks in.
    (F::EYES_LOOK_DOWN_L, EyeLookDownLeft),
    (F::EYES_LOOK_DOWN_R, EyeLookDownRight),
    (F::EYES_LOOK_LEFT_L, EyeLookOutLeft),
    (F::EYES_LOOK_LEFT_R, EyeLookInRight),
    (F::EYES_LOOK_RIGHT_L, EyeLookInLeft),
    (F::EYES_LOOK_RIGHT_R, EyeLookOutRight),
    (F::EYES_LOOK_UP_L, EyeLookUpLeft),
    (F::EYES_LOOK_UP_R, EyeLookUpRight),
];
/// The eye look entries at the end of [`FB`].
const FB_LOOK: usize = 8;

/// XR_HTC_facial_tracking's eye weights as shapes (VRCFaceTracking's SRanipal table: a squeeze also lowers the brow
/// and squints the cheek).
const HTC_EYE: [(E, Shape); 20] = [
    (E::LEFT_BLINK, EyeClosedLeft),
    (E::RIGHT_BLINK, EyeClosedRight),
    (E::LEFT_WIDE, EyeWideLeft),
    (E::RIGHT_WIDE, EyeWideRight),
    (E::LEFT_SQUEEZE, EyeSquintLeft),
    (E::LEFT_SQUEEZE, BrowLowererLeft),
    (E::LEFT_SQUEEZE, BrowPinchLeft),
    (E::LEFT_SQUEEZE, CheekSquintLeft),
    (E::RIGHT_SQUEEZE, EyeSquintRight),
    (E::RIGHT_SQUEEZE, BrowLowererRight),
    (E::RIGHT_SQUEEZE, BrowPinchRight),
    (E::RIGHT_SQUEEZE, CheekSquintRight),
    (E::LEFT_DOWN, EyeLookDownLeft),
    (E::RIGHT_DOWN, EyeLookDownRight),
    (E::LEFT_UP, EyeLookUpLeft),
    (E::RIGHT_UP, EyeLookUpRight),
    (E::LEFT_OUT, EyeLookOutLeft),
    (E::RIGHT_OUT, EyeLookOutRight),
    (E::LEFT_IN, EyeLookInLeft),
    (E::RIGHT_IN, EyeLookInRight),
];

/// XR_HTC_facial_tracking's lip weights as shapes (VRCFaceTracking's SRanipal table). The ape shape (jaw open, lips
/// closed) also opens the jaw; the tongue's two steps are summed separately.
const HTC_LIP: [(L, Shape); 37] = [
    (L::JAW_RIGHT, JawRight),
    (L::JAW_LEFT, JawLeft),
    (L::JAW_FORWARD, JawForward),
    (L::JAW_OPEN, JawOpen),
    (L::MOUTH_APE_SHAPE, JawOpen),
    (L::MOUTH_APE_SHAPE, MouthClosed),
    (L::MOUTH_UPPER_RIGHT, MouthUpperRight),
    (L::MOUTH_UPPER_LEFT, MouthUpperLeft),
    (L::MOUTH_LOWER_RIGHT, MouthLowerRight),
    (L::MOUTH_LOWER_LEFT, MouthLowerLeft),
    (L::MOUTH_UPPER_OVERTURN, LipFunnelUpperRight),
    (L::MOUTH_UPPER_OVERTURN, LipFunnelUpperLeft),
    (L::MOUTH_LOWER_OVERTURN, LipFunnelLowerRight),
    (L::MOUTH_LOWER_OVERTURN, LipFunnelLowerLeft),
    (L::MOUTH_POUT, LipPuckerUpperRight),
    (L::MOUTH_POUT, LipPuckerUpperLeft),
    (L::MOUTH_POUT, LipPuckerLowerRight),
    (L::MOUTH_POUT, LipPuckerLowerLeft),
    (L::MOUTH_SMILE_RIGHT, MouthCornerPullRight),
    (L::MOUTH_SMILE_RIGHT, MouthCornerSlantRight),
    (L::MOUTH_SMILE_LEFT, MouthCornerPullLeft),
    (L::MOUTH_SMILE_LEFT, MouthCornerSlantLeft),
    (L::MOUTH_SAD_RIGHT, MouthFrownRight),
    (L::MOUTH_SAD_RIGHT, MouthStretchRight),
    (L::MOUTH_SAD_LEFT, MouthFrownLeft),
    (L::MOUTH_SAD_LEFT, MouthStretchLeft),
    (L::CHEEK_PUFF_RIGHT, CheekPuffRight),
    (L::CHEEK_PUFF_LEFT, CheekPuffLeft),
    (L::CHEEK_SUCK, CheekSuckRight),
    (L::CHEEK_SUCK, CheekSuckLeft),
    (L::MOUTH_UPPER_UPRIGHT, MouthUpperUpRight),
    (L::MOUTH_UPPER_UPLEFT, MouthUpperUpLeft),
    (L::MOUTH_LOWER_DOWNRIGHT, MouthLowerDownRight),
    (L::MOUTH_LOWER_DOWNLEFT, MouthLowerDownLeft),
    (L::MOUTH_UPPER_INSIDE, LipSuckUpperRight),
    (L::MOUTH_UPPER_INSIDE, LipSuckUpperLeft),
    (L::MOUTH_LOWER_OVERLAY, MouthRaiserLower),
];

/// More of HTC's lip weights: the lower lip sucked in, and the tongue.
const HTC_LIP_MORE: [(L, Shape); 7] = [
    (L::MOUTH_LOWER_INSIDE, LipSuckLowerRight),
    (L::MOUTH_LOWER_INSIDE, LipSuckLowerLeft),
    (L::TONGUE_LEFT, TongueLeft),
    (L::TONGUE_RIGHT, TongueRight),
    (L::TONGUE_UP, TongueUp),
    (L::TONGUE_DOWN, TongueDown),
    (L::TONGUE_ROLL, TongueRoll),
];

/// One frame's face as Unified Expressions shapes, 0 to 1 each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Expressions {
    /// By [`Shape`].
    pub shapes: [f32; SHAPES.len()],
    /// The eyes are tracked (their closing and look shapes follow them).
    pub eyes: bool,
    /// The mouth and jaw are tracked.
    pub lips: bool,
}

impl Expressions {
    /// The shapes of a runtime's face weights.
    pub fn new(face: &Face) -> Self {
        let mut shapes = [0.0; SHAPES.len()];
        let mut add = |w: f32, s: Shape| {
            let v = &mut shapes[s as usize];
            *v = (*v + w).clamp(0.0, 1.0);
        };
        match face {
            Face::Fb { weights, eyes } => {
                let used = if *eyes { FB.len() } else { FB.len() - FB_LOOK };
                for &(f, s) in &FB[..used] {
                    add(weights[f.into_raw() as usize], s);
                }
                Self {
                    shapes,
                    eyes: *eyes,
                    lips: true,
                }
            }
            Face::Htc { eyes, lips } => {
                for (w, &(e, s)) in eyes.iter().flat_map(|w| HTC_EYE.iter().map(move |m| (w, m))) {
                    add(w[e.into_raw() as usize], s);
                }
                if let Some(w) = lips {
                    for &(l, s) in HTC_LIP.iter().chain(&HTC_LIP_MORE) {
                        add(w[l.into_raw() as usize], s);
                    }
                    // The first step pushes the tongue out to half way, the second the rest.
                    let out =
                        (w[L::TONGUE_LONGSTEP1.into_raw() as usize] + w[L::TONGUE_LONGSTEP2.into_raw() as usize]) / 2.0;
                    add(out, TongueOut);
                }
                Self {
                    shapes,
                    eyes: eyes.is_some(),
                    lips: lips.is_some(),
                }
            }
        }
    }

    fn get(&self, s: Shape) -> f32 {
        self.shapes[s as usize]
    }

    /// VRCFaceTracking's simplified parameters (averaged sides and halves, signed pairs), by name.
    pub fn simplified(&self) -> [(&'static str, f32); 49] {
        let s = |x| self.get(x);
        let mean = |a: f32, b: f32| (a + b) / 2.0;
        // 0 closed, 0.75 open, 1 wide.
        let lid = |closed: f32, wide: f32| 0.75 * (1.0 - closed) + 0.25 * wide;
        let (lid_r, lid_l) = (
            lid(s(EyeClosedRight), s(EyeWideRight)),
            lid(s(EyeClosedLeft), s(EyeWideLeft)),
        );
        let up_r = mean(s(BrowInnerUpRight), s(BrowOuterUpRight));
        let up_l = mean(s(BrowInnerUpLeft), s(BrowOuterUpLeft));
        let down_r = mean(s(BrowLowererRight), s(BrowPinchRight));
        let down_l = mean(s(BrowLowererLeft), s(BrowPinchLeft));
        let puff_suck_r = s(CheekPuffRight) - s(CheekSuckRight);
        let puff_suck_l = s(CheekPuffLeft) - s(CheekSuckLeft);
        let suck_upper = mean(s(LipSuckUpperRight), s(LipSuckUpperLeft));
        let suck_lower = mean(s(LipSuckLowerRight), s(LipSuckLowerLeft));
        let funnel_upper = mean(s(LipFunnelUpperRight), s(LipFunnelUpperLeft));
        let funnel_lower = mean(s(LipFunnelLowerRight), s(LipFunnelLowerLeft));
        let pucker_upper = mean(s(LipPuckerUpperRight), s(LipPuckerUpperLeft));
        let pucker_lower = mean(s(LipPuckerLowerRight), s(LipPuckerLowerLeft));
        let upper_up = mean(s(MouthUpperUpRight), s(MouthUpperUpLeft));
        let lower_down = mean(s(MouthLowerDownRight), s(MouthLowerDownLeft));
        let upper_x = s(MouthUpperRight) - s(MouthUpperLeft);
        let lower_x = s(MouthLowerRight) - s(MouthLowerLeft);
        let smile_r = mean(s(MouthCornerPullRight), s(MouthCornerSlantRight));
        let smile_l = mean(s(MouthCornerPullLeft), s(MouthCornerSlantLeft));
        let sad_r = mean(s(MouthFrownRight), s(MouthStretchRight));
        let sad_l = mean(s(MouthFrownLeft), s(MouthStretchLeft));
        let (smile_frown_r, smile_frown_l) = (smile_r - s(MouthFrownRight), smile_l - s(MouthFrownLeft));
        [
            ("v2/EyeLidRight", lid_r),
            ("v2/EyeLidLeft", lid_l),
            ("v2/EyeLid", mean(lid_r, lid_l)),
            ("v2/EyeSquint", mean(s(EyeSquintRight), s(EyeSquintLeft))),
            ("v2/BrowUpRight", up_r),
            ("v2/BrowUpLeft", up_l),
            ("v2/BrowUp", mean(up_r, up_l)),
            ("v2/BrowDownRight", down_r),
            ("v2/BrowDownLeft", down_l),
            ("v2/BrowDown", mean(down_r, down_l)),
            ("v2/BrowInnerUp", mean(s(BrowInnerUpRight), s(BrowInnerUpLeft))),
            ("v2/BrowOuterUp", mean(s(BrowOuterUpRight), s(BrowOuterUpLeft))),
            ("v2/BrowExpressionRight", up_r - down_r),
            ("v2/BrowExpressionLeft", up_l - down_l),
            ("v2/BrowExpression", mean(up_r - down_r, up_l - down_l)),
            ("v2/NoseSneer", mean(s(NoseSneerRight), s(NoseSneerLeft))),
            ("v2/CheekSquint", mean(s(CheekSquintRight), s(CheekSquintLeft))),
            ("v2/CheekPuffSuckRight", puff_suck_r),
            ("v2/CheekPuffSuckLeft", puff_suck_l),
            ("v2/CheekPuffSuck", mean(puff_suck_r, puff_suck_l)),
            ("v2/JawX", s(JawRight) - s(JawLeft)),
            ("v2/JawZ", s(JawForward)),
            ("v2/LipSuckUpper", suck_upper),
            ("v2/LipSuckLower", suck_lower),
            ("v2/LipSuck", mean(suck_upper, suck_lower)),
            ("v2/LipFunnelUpper", funnel_upper),
            ("v2/LipFunnelLower", funnel_lower),
            ("v2/LipFunnel", mean(funnel_upper, funnel_lower)),
            ("v2/LipPuckerUpper", pucker_upper),
            ("v2/LipPuckerLower", pucker_lower),
            ("v2/LipPucker", mean(pucker_upper, pucker_lower)),
            ("v2/MouthUpperUp", upper_up),
            ("v2/MouthLowerDown", lower_down),
            ("v2/MouthOpen", mean(upper_up, lower_down)),
            ("v2/MouthX", mean(upper_x, lower_x)),
            ("v2/MouthUpperX", upper_x),
            ("v2/MouthLowerX", lower_x),
            ("v2/MouthSmileRight", smile_r),
            ("v2/MouthSmileLeft", smile_l),
            ("v2/MouthSadRight", sad_r),
            ("v2/MouthSadLeft", sad_l),
            ("v2/SmileFrownRight", smile_frown_r),
            ("v2/SmileFrownLeft", smile_frown_l),
            ("v2/SmileFrown", mean(smile_frown_r, smile_frown_l)),
            ("v2/SmileSadRight", smile_r - sad_r),
            ("v2/SmileSadLeft", smile_l - sad_l),
            ("v2/SmileSad", mean(smile_r - sad_r, smile_l - sad_l)),
            ("v2/TongueX", s(TongueRight) - s(TongueLeft)),
            ("v2/TongueY", s(TongueUp) - s(TongueDown)),
        ]
    }
}

/// Where the eyes look from the head: the gaze direction's right and up components in the head's frame
/// (VRCFaceTracking's normalized cartesian `EyeX`, `EyeY`), -1 to 1.
pub fn gaze(head: &xr::Posef, gaze: &xr::Posef) -> [f32; 2] {
    let q = |p: &xr::Posef| [p.orientation.x, p.orientation.y, p.orientation.z, p.orientation.w];
    let [x, y, _] = rotate(mul(conj(q(head)), q(gaze)), [0.0, 0.0, -1.0]);
    [x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)]
}

/// [`gaze`]'s direction in degrees to the left and up, as [`Gaze::look`].
fn degrees([x, y]: [f32; 2]) -> [f32; 2] {
    let ahead = (1.0 - x * x - y * y).max(0.0).sqrt();
    [(-x).atan2(ahead).to_degrees(), y.asin().to_degrees()]
}

/// The gaze parameters: both eyes look the same way (XR_EXT_eye_gaze_interaction gives one gaze).
pub fn gaze_params([x, y]: [f32; 2]) -> [(&'static str, f32); 6] {
    [
        ("v2/EyeX", x),
        ("v2/EyeY", y),
        ("v2/EyeLeftX", x),
        ("v2/EyeLeftY", y),
        ("v2/EyeRightX", x),
        ("v2/EyeRightY", y),
    ]
}

/// Binary parameters of up to this many bits are written.
const BITS: u32 = 8;

/// Where one parameter goes in an avatar's state.
#[derive(Clone, Debug, PartialEq)]
enum Bind {
    /// An entry takes the value.
    Value(EntryIndex),
    /// Bools `name1`, `name2`, `name4`.. take the magnitude in as many bits (0 to 2^n - 1 for 0 to 1), and
    /// `nameNegative` the sign.
    Binary {
        bits: Vec<EntryIndex>,
        negative: Option<EntryIndex>,
    },
}

/// The external entry named `name`, alone or after a `/` (VRCFaceTracking's prefixed categories, `FT/v2/JawOpen`).
pub(crate) fn find(state: &StateTable, name: &str) -> Option<EntryIndex> {
    let i = state.entries.iter().position(|e| {
        e.external && (e.name.strip_suffix(name)).is_some_and(|before| before.is_empty() || before.ends_with('/'))
    })?;
    EntryIndex::try_from(i).ok()
}

/// Where the parameter `name` goes in `state`: an entry of that name, then its binary bools.
fn bind(state: &StateTable, name: &str) -> Vec<Bind> {
    let mut out: Vec<Bind> = find(state, name).map(Bind::Value).into_iter().collect();
    let bits: Vec<_> = (0..BITS)
        .map_while(|b| find(state, &format!("{name}{}", 1u32 << b)))
        .collect();
    if !bits.is_empty() {
        let negative = find(state, &format!("{name}Negative"));
        out.push(Bind::Binary { bits, negative });
    }
    out
}

/// The tracking-state bools VRCFaceTracking sets.
pub(crate) const ACTIVE: [&str; 3] = ["EyeTrackingActive", "LipTrackingActive", "ExpressionTrackingActive"];

/// Face tracking for the player's avatar: where each parameter goes in the avatar shown, found on its first frame, and
/// the user's eyes for avatars without such parameters.
#[derive(Resource, Default, Debug)]
pub struct FaceTracking {
    /// The package the binds are for.
    package: Option<u64>,
    binds: HashMap<&'static str, Vec<Bind>>,
    /// The user's own eyes in this frame; `None` while they are not tracked.
    pub(crate) eyes: Option<Gaze>,
    /// Where they looked last: closed lids can hide the gaze.
    look: [f32; 2],
}

impl FaceTracking {
    fn write(&mut self, state: &StateTable, island: &mut Island, name: &'static str, value: f32) {
        let binds = (self.binds.entry(name)).or_insert_with(|| bind(state, name));
        for b in binds.iter() {
            match b {
                Bind::Value(e) => island.set_param(*e, value),
                Bind::Binary { bits, negative } => {
                    let steps = (1u32 << bits.len()) - 1;
                    let n = (value.abs().min(1.0) * steps as f32).round() as u32;
                    for (k, e) in bits.iter().enumerate() {
                        island.set_param(*e, f32::from(u8::from(n & (1 << k) != 0)));
                    }
                    if let Some(e) = negative {
                        island.set_param(*e, f32::from(u8::from(value < 0.0)));
                    }
                }
            }
        }
    }
}

/// The face system of `PosesIn`, after the VR system: writes the headset's face and gaze into the player avatar's
/// parameters; while either is lost its values hold and its tracking bool is false. Tracked eyes also go to the island
/// and to the others (ADR 0177), for avatars without those parameters.
pub(crate) fn face_system(
    poses: Res<HeadsetPoses>,
    mut face: ResMut<FaceTracking>,
    player: Res<Player>,
    mut islands: Query<(&mut Island, &Shows)>,
) {
    let poses = &poses.0;
    let expressions = poses.face.as_ref().map(Expressions::new);
    let gaze = poses.head.zip(poses.gaze).map(|(h, g)| gaze(&h, &g));
    let eyes = gaze.is_some() || expressions.is_some_and(|e| e.eyes);
    if let Some(g) = gaze {
        face.look = degrees(g);
    }
    // One lid shut alone is a wink, which the avatar's one blink cannot show.
    let closed =
        (expressions.filter(|e| e.eyes)).map_or(0.0, |e| e.get(Shape::EyeClosedRight).min(e.get(Shape::EyeClosedLeft)));
    let look = face.look;
    face.eyes = eyes.then_some(Gaze { look, closed });
    let Some((mut island, shows)) = player.island.and_then(|e| islands.get_mut(e).ok()) else {
        return;
    };
    if let Some(gaze) = face.eyes {
        island.track_eyes(gaze);
    }
    let Some(state) = shows.0.model.controller().map(|c| &c.state) else {
        return;
    };
    if face.package != Some(shows.0.id) {
        (face.package, face.binds) = (Some(shows.0.id), HashMap::new());
    }
    if let Some(e) = &expressions {
        for (name, &w) in SHAPES.iter().zip(&e.shapes) {
            face.write(state, &mut island, name, w);
        }
        for (name, w) in e.simplified() {
            face.write(state, &mut island, name, w.clamp(-1.0, 1.0));
        }
    }
    for (name, w) in gaze.map(gaze_params).into_iter().flatten() {
        face.write(state, &mut island, name, w);
    }
    let lips = expressions.is_some_and(|e| e.lips);
    for (name, on) in ACTIVE.into_iter().zip([eyes, lips, expressions.is_some()]) {
        face.write(state, &mut island, name, f32::from(u8::from(on)));
    }
}
