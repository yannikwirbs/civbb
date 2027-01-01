//! The VR player (design doc §18, ADRs 0125, 0126, 0128, 0129, 0131, 0144): the controllers' sticks move and turn
//! the player as a gamepad's do (or one stick alone, one-handed), their touches and pulls or the tracked hands make
//! the hands' gestures, the head's room-scale motion carries the capsule through the world, its height over the
//! user's (estimated or set) sets the posture (lifted to standing height, seated), the head and wrists drive the
//! avatar without calibration, and the play space follows the avatar, which the headset's eyes are drawn from.

use std::f32::consts::FRAC_PI_4;

use bevy_ecs::prelude::*;
use civbb_anim::ik::Goal;
use civbb_anim::tracking::{Calibration, ROLES, Role};
use civbb_core::math::{Pose, mul, qnormalize, rotate, scale, sub};
use civbb_core::schedule::Dt;
use civbb_format::math::{Quat, Vec3};
use civbb_xr::{Fingers, Pulse};
use gilrs::{Axis, Button};
use serde::{Deserialize, Serialize};

use crate::extract::Camera;
use crate::frame::Shows;
use crate::gamepad::{Pad, Turning};
use crate::hands::{self, Felt};
use crate::island::Island;
use crate::player::{Input, Player, View};
use crate::tracking::Trackers;

/// The head turns this far from the body before the body turns after it at once.
pub const FOLLOW: f32 = FRAC_PI_4;
/// The body also turns after a head that stays turned by more than this (ADR 0323): nearer is looking aside.
pub const SETTLED: f32 = FRAC_PI_4 / 3.0;
/// The time constant, seconds, of that turn.
pub const SETTLE: f32 = 2.0;
/// One-handed, the stick pushed this far forward runs until it is centred (ADR 0131).
pub const RUN_AT: f32 = 0.9;
/// The time constant, seconds, of the standing eye height estimate rising after a higher head (ADR 0144): standing
/// up after starting seated reaches the new height in a few seconds, a jump barely moves it.
pub const RISE: f32 = 2.0;

/// The headset's poses and controls for the frame being stepped (ADR 0124), in the play space: the XR loop writes
/// them after `xrWaitFrame`, for its predicted display time; [`vr_system`] reads them.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct HeadsetPoses(pub civbb_xr::Poses);

/// The controller vibrations asked for during the frame being stepped (ADR 0133), per hand (0 left, 1 right): the
/// XR loop sends them to the runtime after the frame and clears them.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Haptics(pub [Option<Pulse>; 2]);

impl Haptics {
    /// Asks for `pulse` on `hand`; the strongest asked for in a frame wins.
    pub fn pulse(&mut self, hand: usize, pulse: Pulse) {
        let p = &mut self.0[hand];
        if p.is_none_or(|q| q.amplitude < pulse.amplitude) {
            *p = Some(pulse);
        }
    }
}

/// What the left stick's forward is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Steer {
    /// Where the head looks.
    #[default]
    Head,
    /// Where the left controller points.
    Hand,
}

/// The VR player's state beside [`Player`].
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Vr {
    /// What the left stick's forward is.
    pub steer: Steer,
    /// The sticks as a gamepad's: dead zones, turning, running until the left stick is centred.
    pub pad: Pad,
    /// Tracking space from the play space: where the play space lies relative to the avatar's origin and facing, in
    /// the user's metres (ADR 0124's half turn about +Y at first). Room-scale motion shifts it, the body turning
    /// after the head turns it, seated mode lifts it.
    pub play: Pose,
    /// Seated mode (ADR 0131): the play space is lifted so that the head, as it was when the mode began, is at the
    /// user's standing height.
    pub seated: bool,
    /// One-handed mode on this hand (0 left, 1 right; ADR 0131): its stick moves and turns, its click opens the menu.
    pub one_handed: Option<usize>,
    /// The user's standing eye height in room metres, set in the menu (ADR 0144); `None`: estimated from the head.
    pub height: Option<f32>,
    /// The estimated standing eye height: the first tracked head height, rising after higher ones over [`RISE`]
    /// seconds, never falling.
    estimate: Option<f32>,
    /// The seated lift added to `play`, in the user's metres, and the `height` it was measured with; `None` while not
    /// seated or before the head is tracked.
    lift: Option<(f32, Option<f32>)>,
    /// On a seat: what it added to `play`'s height, in the user's metres, and the `lift` and `height` then.
    seat: Option<(f32, Fit)>,
}

/// The seated lift, if any, and the height set in the menu.
type Fit = (Option<f32>, Option<f32>);

impl Vr {
    /// The play space at the avatar, its forward the avatar's.
    pub fn new(turning: Turning, steer: Steer) -> Self {
        Self {
            steer,
            pad: Pad::new(turning),
            play: Pose {
                rot: [0.0, 1.0, 0.0, 0.0],
                ..Pose::IDENTITY
            },
            seated: false,
            one_handed: None,
            height: None,
            estimate: None,
            lift: None,
            seat: None,
        }
    }

    /// Puts the play space of who sits down where the headset at `head` has the head's bone as the sit pose has it,
    /// looking ahead (ADR 0330); gives the height back to who gets up. `astray` says how far that bone is from there
    /// with a headset there, in avatar metres, `ratio` of them per user metre.
    fn sit(&mut self, head: Option<&civbb_xr::xr::Posef>, ratio: f32, astray: impl Fn(&Goal) -> Option<Vec3>) {
        let sized = (self.lift.map(|l| l.0), self.height);
        if let Some((added, _)) = self.seat.filter(|(_, then)| head.is_none() || *then != sized) {
            (self.play.pos[1], self.seat) = (self.play.pos[1] - added, None);
        }
        let Some(head) = head.filter(|_| self.seat.is_none()) else {
            return;
        };
        let back = about_y(-facing(from_play_space(&self.play, head).rot));
        let turned = Pose {
            pos: rotate(back, self.play.pos),
            rot: mul(back, self.play.rot),
            ..self.play
        };
        if let Some(off) = astray(&from_play_space(&turned, head)) {
            let pos = sub(turned.pos, scale(off, 1.0 / ratio));
            self.seat = Some((pos[1] - self.play.pos[1], sized));
            self.play = Pose { pos, ..turned };
        }
    }
}

impl Default for Vr {
    fn default() -> Self {
        Self::new(Turning::default(), Steer::Head)
    }
}

/// A pose in the play space (OpenXR's: floor at y 0, forward -Z) as a device in tracking space, through `play`.
pub fn from_play_space(play: &Pose, pose: &civbb_xr::xr::Posef) -> Goal {
    let (p, o) = (pose.position, pose.orientation);
    Goal {
        pos: play.point([p.x, p.y, p.z]),
        rot: qnormalize(mul(play.rot, [o.x, o.y, o.z, o.w])),
    }
}

/// Where the play space sits in the world: the avatar's origin, carrying `play` at `ratio` avatar metres per user
/// metre ([`Trackers::ratio`], ADR 0144) and the player's scale.
pub fn stage(player: &Player, play: &Pose, ratio: f32) -> Pose {
    let origin = Pose {
        pos: player.pos,
        rot: player.rotation(),
        scale: player.scale,
    };
    Pose {
        pos: origin.point(scale(play.pos, ratio)),
        rot: mul(origin.rot, play.rot),
        scale: player.scale * ratio,
    }
}

/// A trigger or grip pulled this far curls its fingers (ADR 0126).
pub const CURLED: f32 = 0.5;

/// The legacy gesture (`GestureLeft`/`GestureRight` in ADR 0109's order: 0 neutral, 1 fist, 2 open, 3 point, 4
/// peace, 5 rock'n'roll, 6 gun, 7 thumbs up) that curled fingers make: thumb, index, middle, ring, little.
pub fn gesture(curled: [bool; 5]) -> u8 {
    match curled {
        [true, true, true, true, true] => 1,
        [false, false, false, false, false] => 2,
        [true, false, true, true, true] => 3,
        [_, false, false, true, true] => 4,
        [_, false, true, true, false] => 5,
        [false, false, true, true, true] => 6,
        [false, true, true, true, true] => 7,
        _ => 0,
    }
}

/// The fingers a controller curls (ADR 0126): the thumb resting on it, the index finger touching or pulling the
/// trigger, the other three by the grip.
pub fn curled(fingers: &Fingers) -> [bool; 5] {
    let grip = fingers.squeeze >= CURLED;
    let index = fingers.trigger_touch || fingers.trigger >= CURLED;
    [fingers.thumb, index, grip, grip, grip]
}

/// A closed hand opens when its grip is let go to here: a little less than [`CURLED`], so that a trembling hand drops nothing.
const OPENED: f32 = 0.3;

/// Whether a hand is closed as around something, by the controller's grip or the three fingers that hold: all of them close it, and
/// all have to open again. As it was where neither is known, as when tracking is lost.
pub(crate) fn closed(was: bool, fingers: Option<&Fingers>, tracked: Option<&[f32; civbb_anim::muscle::HAND]>) -> bool {
    match (fingers, tracked) {
        (Some(f), _) => f.squeeze >= if was { OPENED } else { CURLED },
        (None, Some(muscles)) => {
            let curled = &hands::curled(muscles)[2..];
            curled.iter().filter(|c| **c).count() >= if was { 1 } else { curled.len() }
        }
        (None, None) => was,
    }
}

/// The yaw a device in tracking space points in: 0 when its forward (OpenXR's -Z) is the avatar's, positive to the left.
fn heading(rot: Quat) -> f32 {
    let [x, _, z] = rotate(rot, [0.0, 0.0, -1.0]);
    if x.hypot(z) < 1e-6 { 0.0 } else { x.atan2(z) }
}

/// The yaw a head in tracking space faces, as [`heading`], but steady where it looks straight up or down, and past that,
/// where its look points behind it: the steeper the look, the more the head's own up axis says where ahead is.
fn facing(rot: Quat) -> f32 {
    let (look, up) = (rotate(rot, [0.0, 0.0, -1.0]), rotate(rot, [0.0, 1.0, 0.0]));
    let steep = look[1].abs();
    let level = 1.0 - steep + steep * up[1];
    let [x, z] = [0, 2].map(|i| look[i] * level - up[i] * look[1] * steep);
    if x.hypot(z) < 1e-6 { 0.0 } else { x.atan2(z) }
}

/// The pitch of a device's forward (OpenXR's -Z) in tracking space: positive up.
fn pitch(rot: Quat) -> f32 {
    let [x, y, z] = rotate(rot, [0.0, 0.0, -1.0]);
    y.atan2(x.hypot(z))
}

fn about_y(angle: f32) -> Quat {
    let (s, c) = (angle / 2.0).sin_cos();
    [0.0, s, 0.0, c]
}

/// The roles of the headset's body trackers, in [`civbb_xr::TRACKERS`] order (ADR 0128).
const TRACKED: [Role; 8] = [
    Role::Hips,
    Role::Chest,
    Role::LeftFoot,
    Role::RightFoot,
    Role::LeftElbow,
    Role::RightElbow,
    Role::LeftKnee,
    Role::RightKnee,
];

/// The legacy `TrackingType` of a calibration: 6 with hips and feet, 4 with hips, else 3 (head and hands).
pub fn tracking_type(calibration: &Calibration) -> f32 {
    let has = |role: Role| calibration.offsets[role as usize].is_some();
    match (has(Role::Hips), has(Role::LeftFoot) && has(Role::RightFoot)) {
        (true, true) => 6.0,
        (true, false) => 4.0,
        _ => 3.0,
    }
}

/// The VR system of `PosesIn`, before the player's: sets the player's [`Input`] from the headset (sticks, jump,
/// run, use, talk, hand gestures, the body turning after the head, room-scale motion, the head's height), keeps the play space on the
/// avatar, estimates the user's standing eye height, and writes the head, wrists, body trackers and tracked fingers
/// into the [`Trackers`] (a thumb's base limited in speed, ADR 0332), asking to calibrate the body trackers on the button.
pub(crate) fn vr_system(
    dt: Res<Dt>,
    (poses, felt): (Res<HeadsetPoses>, Res<Felt>),
    mut vr: ResMut<Vr>,
    mut trackers: ResMut<Trackers>,
    (mut input, mut player): (ResMut<Input>, ResMut<Player>),
    shows: Query<&Shows>,
) {
    let (poses, vr) = (&poses.0, &mut *vr);
    let shows = player.island.and_then(|e| shows.get(e).ok());
    // Made here rather than by the trackers' system later in the frame: room scale needs the head's offset at once.
    let calibration = shows.map(|s| {
        let made = trackers.calibrations.entry(s.0.id);
        *made.or_insert_with(|| Calibration::new(&s.0.avatar))
    });
    // The user's standing eye height: the setting, else the estimate, which only rises (ADR 0144).
    if let Some(y) = poses.head.map(|h| h.position.y) {
        let e = vr.estimate.get_or_insert(y);
        *e += (y - *e).max(0.0) * (dt.0 / RISE).min(1.0);
    }
    trackers.height = vr.height.or(vr.estimate);
    let ratio = shows.map_or(1.0, |s| trackers.ratio(&s.0.avatar));
    let eyes = shows.and_then(|s| s.0.avatar.avatar().map(|a| a.viewpoint[1]));
    // Seated: every device rises by the head's distance below standing height when the mode began or the height was set.
    if let Some((lift, _)) = vr.lift.filter(|&(_, height)| !vr.seated || height != vr.height) {
        (vr.play.pos[1], vr.lift) = (vr.play.pos[1] - lift, None);
    }
    if let (true, None, Some((head, eyes))) = (vr.seated, vr.lift, poses.head.zip(eyes)) {
        let lift = eyes / ratio - head.position.y;
        (vr.play.pos[1], vr.lift) = (vr.play.pos[1] + lift, Some((lift, vr.height)));
    }
    (player.view, player.vr) = (View::First, Some(calibration.as_ref().map_or(3.0, tracking_type)));
    input.interact |= poses.interact;
    // Seated, posed or about to be, the body holds still and the head moves freely in the play space.
    let free = player.station.is_none() && player.floor_pose.is_none() && !input.interact && !input.pose;
    if let Some(head) = poses.head.filter(|_| free) {
        // The body turns after the head past FOLLOW at once, after one that stays past SETTLED slowly; the play space
        // turns back, so the room stays where it was.
        let yaw = facing(from_play_space(&vr.play, &head).rot);
        let over = yaw - yaw.clamp(-FOLLOW, FOLLOW);
        let rest = yaw - over;
        let follow = over + (rest - rest.clamp(-SETTLED, SETTLED)) * (1.0 - (-dt.0 / SETTLE).exp());
        let back = about_y(-follow);
        (vr.play.pos, vr.play.rot) = (rotate(back, vr.play.pos), mul(back, vr.play.rot));
        input.look[0] += follow;
        // Room scale: the body goes where the head's bone went, and the play space shifts back to keep it where it
        // rests over the body; without that bone, the headset.
        let device = from_play_space(&vr.play, &head);
        let bone = shows
            .zip(calibration)
            .and_then(|(s, c)| c.astray(&s.0.avatar, &device, ratio));
        let [x, _, z] = bone.unwrap_or_else(|| scale(device.pos, ratio));
        let across = [x, 0.0, z];
        vr.play.pos = sub(vr.play.pos, scale(across, 1.0 / ratio));
        input.step = rotate(about_y(player.yaw + follow), scale(across, player.scale));
    }
    input.height = match (eyes, poses.head) {
        (Some(eyes), Some(head)) => {
            // As tall as in the room: a seat doesn't make who sits on it crouch.
            let y = from_play_space(&vr.play, &head).pos[1] - vr.seat.map_or(0.0, |s| s.0);
            Some((y * ratio / eyes).clamp(0.0, 1.0))
        }
        _ => None,
    };
    // The left stick moves along the steering direction: as the body's forward and right.
    let (steer, ahead): (_, fn(Quat) -> f32) = match vr.steer {
        Steer::Head => (poses.head, facing),
        Steer::Hand => (poses.aims[0], heading),
    };
    let steering = steer.map(|p| from_play_space(&vr.play, &p).rot);
    let (s, c) = steering.map_or(0.0, ahead).sin_cos();
    // The view's pitch is the steering direction's, which flight follows as the desktop's does (#199).
    input.look[1] += steering.map_or(0.0, pitch) - player.pitch;
    // One-handed, the one stick moves forward and back and turns sideways, and a full push runs.
    let ([[x, y], [turn, _]], run) = match vr.one_handed {
        None => (poses.sticks, poses.clicks[0]),
        Some(h) => {
            let [turn, y] = poses.sticks[h];
            ([[0.0, y], [turn, 0.0]], y >= RUN_AT)
        }
    };
    vr.pad.axis(Axis::LeftStickX, x * c - y * s);
    vr.pad.axis(Axis::LeftStickY, y * c + x * s);
    vr.pad.axis(Axis::RightStickX, turn);
    if run {
        vr.pad.button(Button::LeftThumb, &mut input);
    }
    input.jump |= poses.jump;
    input.talk |= poses.talk;
    // Tracked joints make the gesture where the runtime has them (ADR 0129), else the controller's touches; the
    // trigger's pull closes the fist (ADR 0109), else, and for a bare hand, the tracked index finger's bend. A hand
    // with neither is neutral.
    let tracked = [0, 1].map(|h| poses.hands[h].as_ref().map(|j| hands::muscles(j, h == 1)));
    let hands = [0, 1].map(|h| match (&tracked[h], poses.fingers[h].filter(|_| !felt.bare(h))) {
        (Some(m), f) => (gesture(hands::curled(m)), f.map_or(hands::pull(m), |f| f.trigger)),
        (None, Some(f)) => (gesture(curled(&f)), f.trigger),
        (None, None) => (0, 0.0),
    });
    input.grips = Some(felt.closed());
    input.gestures = hands.map(|h| h.0);
    input.weights = Some(hands.map(|h| h.1));
    vr.pad.apply(&mut input, dt.0, true);
    let mut devices = [None; ROLES];
    devices[Role::Head as usize] = poses.head.as_ref().map(|p| from_play_space(&vr.play, p));
    // Hands by their wrists (ADR 0144): the tracked wrist joint, else the controller's grip carried to the wrist.
    for (h, role) in [Role::LeftHand, Role::RightHand].into_iter().enumerate() {
        let wrist = (poses.hands[h].as_ref().map(|j| j[hands::WRIST]))
            .or_else(|| poses.grips[h].map(|g| hands::wrist(&g, h == 1)));
        devices[role as usize] = wrist.as_ref().map(|p| from_play_space(&vr.play, p));
    }
    for (role, pose) in TRACKED.into_iter().zip(&poses.trackers) {
        devices[role as usize] = pose.as_ref().map(|p| from_play_space(&vr.play, p));
    }
    trackers.devices = devices;
    trackers.fingers = [0, 1].map(|h| Some(hands::steady(trackers.fingers[h], tracked[h]?, dt.0)));
    // The pose calibration is for body trackers only.
    trackers.calibrate |= poses.calibrate && poses.trackers.iter().any(Option::is_some);
}

/// The stage system of `PosesIn`, after the trackers': places the headset's play space on a seat just taken or left,
/// and at the player for the render thread's eyes ([`Camera::stage`]).
pub(crate) fn stage_system(
    poses: Res<HeadsetPoses>,
    mut vr: ResMut<Vr>,
    trackers: Res<Trackers>,
    player: Res<Player>,
    islands: Query<(&Island, &Shows)>,
    mut camera: ResMut<Camera>,
) {
    let (island, shows) = player.island.and_then(|e| islands.get(e).ok()).unzip();
    let sits = player.station.is_some_and(|s| s.seated);
    let sitting = island.and_then(|i| i.model().sitting());
    // A head lost for a moment leaves the seat as it is.
    if !sits || poses.0.head.is_some() {
        let ratio = shows.map_or(1.0, |s| trackers.ratio(&s.0.avatar));
        vr.sit(poses.0.head.as_ref().filter(|_| sits), ratio, |device| {
            let s = shows?;
            let off = trackers.calibrations.get(&s.0.id)?.astray(&s.0.avatar, device, ratio)?;
            Some(sub(off, sitting?.head))
        });
    }
    set_stage(&mut camera, &player, &vr, &trackers, shows);
}

/// Sets [`Camera::stage`] for `player`, whose island `shows` this.
pub(crate) fn set_stage(camera: &mut Camera, player: &Player, vr: &Vr, trackers: &Trackers, shows: Option<&Shows>) {
    let ratio = shows.map_or(1.0, |s| trackers.ratio(&s.0.avatar));
    camera.stage = Some(stage(player, &vr.play, ratio));
}
