//! The local player in desktop mode: input moves one island through the world (ADR 0110) and places the camera at its
//! viewpoint (design doc §18, ADR 0106), and provides its platform values (ADR 0107).

use std::f32::consts::TAU;

use bevy_ecs::prelude::*;
use civbb_anim::defaults::{CROUCH_BELOW, POSE, PRONE_BELOW};
use civbb_audio::spatial::Falloff;
use civbb_core::math::{add, dot, length, scale, sub};
use civbb_core::schedule::Dt;
use civbb_format::Document;
use civbb_format::math::{Quat, Vec3};
use civbb_format::state::Platform;
use serde::{Deserialize, Serialize};

use crate::controller::{Body, HEIGHT, RADIUS, WorldMesh};
use crate::extract::Camera;
use crate::frame::Shows;
use crate::gamepad::Turning;
use crate::island::Island;
use crate::net::remote::RemotePlayer;
use crate::station::{self, Nodes, REACH, Station};

/// Walking speed forward and back in m/s, the legacy world default (ADR 0106).
pub const WALK: f32 = 2.0;
/// Running speed forward and back in m/s.
pub const RUN: f32 = 4.0;
/// Sideways speed in m/s, running or not.
pub const STRAFE: f32 = 2.0;
pub use crate::controller::{GRAVITY, JUMP};
mod look;
pub(crate) use look::fold;
mod speeds;
pub use speeds::Speeds;
/// The view's pitch stays within ±89°.
const PITCH_LIMIT: f32 = 89.0 * std::f32::consts::PI / 180.0;
/// The third-person camera's distance behind the viewpoint, in viewpoint heights.
const THIRD_PERSON: f32 = 1.5;
/// The lowest eye height in metres the player can choose (ADR 0114).
pub const EYE_MIN: f32 = 0.2;
/// The highest eye height in metres the player can choose.
pub const EYE_MAX: f32 = 5.0;
/// The factor one press of `=` or `-` (or the VR menu's Bigger and Smaller) multiplies or divides the eye height by
/// (ADR 0114).
pub const RESIZE: f32 = 1.1;

/// What the player asks for, written before each frame; the frame consumes `jump` and `look`.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    /// Forward (+1) to back (-1).
    pub forward: f32,
    /// Right (+1) to left (-1).
    pub right: f32,
    /// Run instead of walk.
    pub run: bool,
    /// Jump once.
    pub jump: bool,
    /// Turn since the last frame in radians: yaw (positive turns left) and pitch (positive looks up).
    pub look: [f32; 2],
    /// Switch between standing and crouching once.
    pub crouch: bool,
    /// Switch between standing and lying prone once.
    pub prone: bool,
    /// Left and right hand gestures, 0 (neutral) to 7 (thumbs up), as the legacy `GestureLeft` and `GestureRight`.
    pub gestures: [u8; 2],
    /// `GestureLeftWeight` and `GestureRightWeight` from analog triggers (ADR 0126); `None` on the desktop, where a
    /// fist is closed all the way.
    pub weights: Option<[f32; 2]>,
    /// Away from keyboard: the window lost focus.
    pub afk: bool,
    /// Multiply the eye height by this once (ADR 0114).
    pub resize: Option<f32>,
    /// Use the nearest station, or leave the one sat in, once.
    pub interact: bool,
    /// Cycle the floor pose once: none, sitting, lying (ADR 0119).
    pub pose: bool,
    /// Start or stop flying once, where the world allows it.
    pub fly: bool,
    /// Move the body this far in the world over the frame besides walking, through the world as walking does: the
    /// headset's room-scale motion (ADR 0125).
    pub step: Vec3,
    /// The headset's height over the user's standing height, 0 to 1: sets the posture and `Upright` in place of the
    /// crouch and prone toggles (ADRs 0125, 0144); `None` on the desktop.
    pub height: Option<f32>,
    /// The talk key or a controller's talk button (ADR 0170) is held: talk, or mute and unmute an open microphone once
    /// (ADR 0161).
    pub talk: bool,
    /// Take the marked thing with the left or the right hand, or let go of what it holds or waits for, once (ADR 0222).
    pub take: [bool; 2],
    /// Which hands are closed as around something, by the controllers or the tracked fingers: a hand holds a thing as long.
    /// `None` on the desktop.
    pub grips: Option<[bool; 2]>,
}

/// What the world allows the player (ADR 0119), from its document (ADR 0270).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct WorldRules {
    /// Flying.
    pub flight: bool,
    /// How far voices carry (ADR 0165). Past the node's 25 m (ADR 0159) none arrive, whatever this says.
    pub voice: Falloff,
    /// The eye heights in metres that visitors are held to, lowest and highest (ADR 0271).
    pub eye_heights: Option<[f32; 2]>,
}

impl WorldRules {
    /// The rules that `document` carries; one that is no world allows nothing extra.
    pub fn of(document: &Document) -> Self {
        WorldRules {
            flight: document.world().is_some_and(|w| w.rules.flight),
            eye_heights: (document.world())
                .and_then(|w| w.rules.eye_height)
                .map(|h| [h.min, h.max]),
            ..Self::default()
        }
    }
}

/// How upright the player is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Posture {
    /// On their feet.
    #[default]
    Standing,
    /// Crouching: half speed.
    Crouching,
    /// Lying prone: quarter speed.
    Prone,
}

impl Posture {
    /// The `Upright` value: 1 standing, within the usual crouching and prone bands of locomotion layers otherwise.
    pub fn upright(self) -> f32 {
        match self {
            Posture::Standing => 1.0,
            Posture::Crouching => 0.55,
            Posture::Prone => 0.25,
        }
    }

    /// The posture whose band of the default locomotion layer holds `upright` (ADR 0125).
    pub fn at(upright: f32) -> Self {
        if upright < PRONE_BELOW {
            Posture::Prone
        } else if upright < CROUCH_BELOW {
            Posture::Crouching
        } else {
            Posture::Standing
        }
    }

    /// The capsule's height in metres at scale 1 (ADR 0118): prone it is a ball.
    pub fn height(self) -> f32 {
        match self {
            Posture::Standing => HEIGHT,
            Posture::Crouching => 1.0,
            Posture::Prone => 2.0 * RADIUS,
        }
    }

    /// The factor on movement speeds.
    fn speed(self) -> f32 {
        match self {
            Posture::Standing => 1.0,
            Posture::Crouching => 0.5,
            Posture::Prone => 0.25,
        }
    }

    /// `self` after a crouch toggle, then a prone toggle, as asked.
    fn toggled(self, crouch: bool, prone: bool) -> Self {
        let p = match (crouch, self) {
            (false, p) => p,
            (true, Posture::Crouching) => Posture::Standing,
            (true, _) => Posture::Crouching,
        };
        match (prone, p) {
            (false, p) => p,
            (true, Posture::Prone) => Posture::Standing,
            (true, _) => Posture::Prone,
        }
    }
}

/// A pose held on the spot, played by the default Action layer on [`POSE`] (ADR 0119).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloorPose {
    /// Sitting on the floor.
    Sitting,
    /// Lying on the back.
    Lying,
}

impl FloorPose {
    /// The [`POSE`] value.
    pub fn value(pose: Option<Self>) -> f32 {
        match pose {
            None => 0.0,
            Some(FloorPose::Sitting) => 1.0,
            Some(FloorPose::Lying) => 2.0,
        }
    }
}

/// Where the camera is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// The viewer's own camera; the player does not place it.
    #[default]
    Orbit,
    /// At the avatar's viewpoint.
    First,
    /// Behind the viewpoint, looking at it.
    Third,
}

impl View {
    /// The next mode in the cycle orbit, first person, third person.
    pub fn next(self) -> Self {
        match self {
            View::Orbit => View::First,
            View::First => View::Third,
            View::Third => View::Orbit,
        }
    }
}

/// The local player: which island it moves and where.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Player {
    /// The island moved; `None` moves nothing.
    pub island: Option<Entity>,
    /// Where the avatar stands (its origin).
    pub pos: Vec3,
    /// Facing in radians about +Y; 0 faces +Z.
    pub yaw: f32,
    /// The view's elevation in radians.
    pub pitch: f32,
    /// The view's turn from the body in radians, positive to the left, within half a turn; 0 unless a station or a
    /// floor pose holds the body (ADR 0333).
    pub aside: f32,
    /// How far the eye is from the avatar's viewpoint, in avatar space: on its way to where the posture has the head, 0
    /// standing and in VR (ADR 0333).
    pub lean: Vec3,
    /// The viewpoint of the avatar worn, in avatar space; 0 without one.
    pub viewpoint: Vec3,
    /// Upward speed in m/s.
    pub vertical: f32,
    /// Velocity over the last step in m/s, in the world.
    pub velocity: Vec3,
    /// Turn rate over the last step in radians per second, positive to the left.
    pub turn: f32,
    /// Standing on the ground.
    pub grounded: bool,
    /// Standing, crouching or prone.
    pub posture: Posture,
    /// The camera mode.
    pub view: View,
    /// The chosen eye height in metres; `None` is the avatar's own (ADR 0114). A world may hold `scale` to less or
    /// more (ADR 0271).
    pub eye_height: Option<f32>,
    /// The avatar's scale: the eye height it is shown with over the avatar's own.
    pub scale: f32,
    /// The station sat in.
    pub station: Option<Station>,
    /// The floor pose held.
    pub floor_pose: Option<FloorPose>,
    /// Flying: no gravity, moving along the view (ADR 0119).
    pub flying: bool,
    /// In VR, the `TrackingType` its trackers give (ADR 0125); `None` on the desktop.
    pub vr: Option<f32>,
    /// `Voice`: how loud the player talks, 0 to 1 (ADR 0161).
    pub voice: f32,
    /// `MuteSelf`: there are others and they do not hear the microphone.
    pub muted: bool,
    /// How a gamepad turns on the desktop; in VR it is the pad in `Vr`.
    pub turning: Turning,
    /// How fast it moves and how high it jumps.
    pub speeds: Speeds,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            island: None,
            pos: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            aside: 0.0,
            lean: [0.0; 3],
            viewpoint: [0.0; 3],
            vertical: 0.0,
            velocity: [0.0; 3],
            turn: 0.0,
            grounded: true,
            posture: Posture::Standing,
            view: View::Orbit,
            eye_height: None,
            scale: 1.0,
            station: None,
            floor_pose: None,
            flying: false,
            vr: None,
            voice: 0.0,
            muted: false,
            turning: Turning::default(),
            speeds: Speeds::default(),
        }
    }
}

impl Player {
    /// Facing as a unit vector on the ground.
    pub fn forward(&self) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        [s, 0.0, c]
    }

    /// Facing as a rotation about +Y.
    pub fn rotation(&self) -> Quat {
        let (s, c) = (self.yaw / 2.0).sin_cos();
        [0.0, s, 0.0, c]
    }

    /// Applies `factor` to the eye height, kept within [`EYE_MIN`] and [`EYE_MAX`], and sets the scale for an avatar
    /// whose own eye height is `own` metres; without one (`own` not positive) the scale is 1. The `world`'s eye
    /// heights narrow that range and hold the avatar to it, also where nothing was chosen; where they leave nothing
    /// of the range they don't count.
    pub fn rescale(&mut self, factor: Option<f32>, own: f32, world: Option<[f32; 2]>) {
        if own <= 0.0 {
            self.scale = 1.0;
            return;
        }
        let world = world
            .map(|[low, high]| [low.max(EYE_MIN), high.min(EYE_MAX)])
            .filter(|[low, high]| low <= high);
        let held = |eye: f32| world.map_or(eye, |[low, high]| eye.clamp(low, high));
        if let Some(f) = factor {
            let [low, high] = world.unwrap_or([EYE_MIN, EYE_MAX]);
            self.eye_height = Some((held(self.eye_height.unwrap_or(own)) * f).clamp(low, high));
        }
        self.scale = held(self.eye_height.unwrap_or(own)) / own;
    }

    /// Sits in `station`: at its seat, facing its way, still. [`player_system`] then fits the avatar to the seat.
    pub fn sit(&mut self, station: Station) {
        (self.pos, self.yaw, self.station) = (station.seat, station.yaw, Some(station));
        self.aside = 0.0;
        (self.vertical, self.velocity, self.turn, self.grounded) = (0.0, [0.0; 3], 0.0, true);
    }

    /// Stands still at `pos`, facing `yaw`, out of any station. The body first turns to where the view looks, under a
    /// still eye.
    pub fn stand(&mut self, pos: Vec3, yaw: f32) {
        self.face_view();
        (self.pos, self.yaw, self.station) = (pos, yaw, None);
        (self.vertical, self.velocity, self.turn, self.grounded) = (0.0, [0.0; 3], 0.0, true);
    }

    /// Moves and turns by `input` over `dt` seconds through `world` (ADR 0110), at the player's scale (ADR 0114). In a
    /// station and in a floor pose the view alone turns and pitches (ADR 0333); jumping or using leaves a station.
    pub fn step(&mut self, input: &Input, dt: f32, world: &WorldMesh) {
        let start = self.pos;
        self.pitch = (self.pitch + input.look[1]).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        if let Some(station) = self.station {
            self.look_round(input.look[0]);
            if input.jump || input.interact {
                (self.pos, self.station) = (station.exit, None);
                self.face_view();
            }
            (self.velocity, self.turn) = ([0.0; 3], 0.0);
            return;
        }
        // A floor pose holds the body still; moving or jumping ends it, on the next frame's input.
        let was_posed = self.floor_pose.is_some();
        let moving = input.forward != 0.0 || input.right != 0.0 || input.jump;
        self.floor_pose = match (input.pose, self.floor_pose) {
            (true, None) => Some(FloorPose::Sitting),
            (true, Some(FloorPose::Sitting)) => Some(FloorPose::Lying),
            (true, Some(FloorPose::Lying)) => None,
            (false, p) => p.filter(|_| !moving),
        };
        let still = was_posed || self.floor_pose.is_some();
        if still {
            self.look_round(input.look[0]);
        }
        // Getting up starts from where one looks, also where the menu ended the pose.
        if self.floor_pose.is_none() {
            self.face_view();
        }
        let look = if still { 0.0 } else { input.look[0] };
        self.yaw = (self.yaw + look).rem_euclid(TAU);
        self.turn = if dt > 0.0 { look / dt } else { 0.0 };
        // Getting up only where the taller capsule fits; otherwise the posture stays.
        let wanted = match input.height {
            Some(h) => Posture::at(h),
            None => self.posture.toggled(input.crouch, input.prone),
        };
        if wanted.height() <= self.posture.height() || world.fits(self.pos, wanted.height(), self.scale) {
            self.posture = wanted;
        }
        let (f, r) = match still {
            true => (0.0, 0.0),
            false => (input.forward.clamp(-1.0, 1.0), input.right.clamp(-1.0, 1.0)),
        };
        // Diagonal input is not faster than straight input.
        let n = (f * f + r * r).sqrt().max(1.0) / (self.posture.speed() * self.scale);
        let along = f / n * if input.run { self.speeds.run } else { self.speeds.walk };
        let side = r / n * self.speeds.strafe;
        let (forward, right) = (self.forward(), self.right());
        let room = match (still, dt > 0.0) {
            (false, true) => scale(input.step, 1.0 / dt),
            _ => [0.0; 3],
        };
        let mut body = Body {
            pos: self.pos,
            vertical: self.vertical,
            grounded: self.grounded,
            height: self.posture.height(),
            scale: self.scale,
            jump: self.speeds.jump,
            gravity: self.speeds.gravity,
        };
        if self.flying {
            let (sp, cp) = self.pitch.sin_cos();
            let ahead = [forward[0] * cp, sp, forward[2] * cp];
            let velocity = add(scale(ahead, along), scale(right, side));
            body.fly(world, add(velocity, room), dt);
        } else {
            body.step(
                world,
                add(add(scale(forward, along), scale(right, side)), room),
                input.jump && !still,
                dt,
            );
        }
        (self.pos, self.vertical, self.grounded) = (body.pos, body.vertical, body.grounded);
        self.velocity = if dt > 0.0 {
            scale(sub(self.pos, start), 1.0 / dt)
        } else {
            [0.0; 3]
        };
    }

    /// The avatar's right on the ground: avatars face +Z, so it is forward x up.
    pub fn right(&self) -> Vec3 {
        let f = self.forward();
        [-f[2], 0.0, f[0]]
    }

    /// The platform values the player provides (ADR 0107), given what `input` holds and the avatar's own eye height
    /// `own`: velocity in avatar space (x right, z forward, avatar metres), turn rate (positive to the right), ground
    /// contact, posture, gestures, AFK, desktop or VR tracking (ADR 0125), stations and scale (ADR 0114).
    pub fn platform_values(&self, input: &Input, own: f32) -> [(Platform, f32); 22] {
        use Platform::*;
        let flag = |b: bool| f32::from(u8::from(b));
        let v = scale(self.velocity, 1.0 / self.scale);
        let eye = own * self.scale;
        let [left, right] = input.gestures;
        // A key press closes the fist all the way.
        let [left_weight, right_weight] = input.weights.unwrap_or([flag(left == 1), flag(right == 1)]);
        [
            (VelocityX, dot(v, self.right())),
            (VelocityY, v[1]),
            (VelocityZ, dot(v, self.forward())),
            (VelocityMagnitude, length(v)),
            (AngularY, -self.turn),
            (Grounded, flag(self.grounded)),
            (Upright, input.height.unwrap_or(self.posture.upright())),
            (Afk, flag(input.afk)),
            (TrackingType, self.vr.unwrap_or(3.0)),
            (VrMode, flag(self.vr.is_some())),
            (GestureLeft, f32::from(left)),
            (GestureRight, f32::from(right)),
            (GestureLeftWeight, left_weight),
            (GestureRightWeight, right_weight),
            (InStation, flag(self.station.is_some())),
            (Seated, flag(self.station.is_some_and(|s| s.seated))),
            (Voice, self.voice),
            (MuteSelf, flag(self.muted)),
            (ScaleFactor, self.scale),
            (ScaleFactorInverse, 1.0 / self.scale),
            (EyeHeight, eye),
            (
                EyeHeightPercent,
                ((eye - EYE_MIN) / (EYE_MAX - EYE_MIN)).clamp(0.0, 1.0),
            ),
        ]
    }
}

/// The player system of [`civbb_core::schedule::Step::PosesIn`]: scales the [`Player`], seats it in the nearest
/// [`Station`] when asked, steps it by the [`Input`], places its island and, outside orbit mode, the [`Camera`].
pub(crate) fn player_system(
    dt: Res<Dt>,
    mut input: ResMut<Input>,
    mut player: ResMut<Player>,
    mut camera: ResMut<Camera>,
    (world, rules): (Res<WorldMesh>, Res<WorldRules>),
    stations: Query<(&Station, Option<&Nodes>)>,
    mut islands: Query<(&mut Island, &Shows, Option<&RemotePlayer>)>,
) {
    let viewpoint = (player.island.and_then(|e| islands.get(e).ok()))
        .and_then(|(_, shows, _)| shows.0.avatar.avatar().map(|a| a.viewpoint))
        .unwrap_or([0.0; 3]);
    player.viewpoint = viewpoint;
    let before = (player.eye_height, player.scale);
    player.rescale(input.resize, viewpoint[1], rules.eye_heights);
    if player.scale > before.1 {
        // Growing only where there is room; in a seat, where the player gets off.
        let at = player.station.map_or(player.pos, |s| s.exit);
        match world.grown(at, player.posture.height(), before.1, player.scale) {
            Some(pos) if player.station.is_none() => player.pos = pos,
            Some(_) => {}
            None => (player.eye_height, player.scale) = before,
        }
    }
    if input.interact
        && player.station.is_none()
        && let Some(s) = {
            // Nobody sits down on somebody (ADR 0271).
            // Nor in a seat that is switched off (ADR 0307).
            let on = stations.iter().filter(|(_, nodes)| nodes.is_none_or(Nodes::is_on));
            let free = on.map(|(s, _)| s).filter(|s| {
                let mut others = islands.iter().filter(|(.., remote)| remote.is_some());
                !others.any(|(island, ..)| island.in_station() && s.taken_by(island.origin.pos))
            });
            station::nearest(free, player.pos, REACH * player.scale.max(1.0))
        }
    {
        player.sit(s);
        input.interact = false;
    }
    // Floor poses only on avatars whose Action layer is the default one (ADR 0119).
    let entry = |island: &Island| island.model().controller().and_then(|c| c.state.find(POSE));
    if (player.island.and_then(|e| islands.get(e).ok())).is_none_or(|(island, ..)| entry(island).is_none()) {
        input.pose = false;
    }
    player.flying = rules.flight && (player.flying != input.fly);
    // A seat ends both, and neither starts in one.
    if player.station.is_some() {
        (player.floor_pose, player.flying) = (None, false);
    }
    player.step(&input, dt.0, &world);
    (input.jump, input.look, input.crouch, input.prone) = (false, [0.0; 2], false, false);
    (input.resize, input.interact, input.pose, input.fly) = (None, false, false, false);
    input.step = [0.0; 3];
    let Some((mut island, ..)) = player.island.and_then(|e| islands.get_mut(e).ok()) else {
        return;
    };
    // Each frame: the size can change in the seat.
    if let Some(s) = player.station {
        player.pos = s.origin(island.model().sitting(), player.scale);
    }
    player.glide(island.model(), viewpoint, dt.0, &world);
    for (p, v) in player.platform_values(&input, viewpoint[1]) {
        island.set_platform(p, v);
    }
    if let Some(e) = entry(&island) {
        island.set_param(e, FloorPose::value(player.floor_pose));
    }
    place(&player, &mut island, Some(&mut camera), viewpoint);
}

/// Puts the player's `island` where the player is and, outside orbit mode, the camera at its eye.
pub(crate) fn place(player: &Player, island: &mut Island, camera: Option<&mut Camera>, viewpoint: Vec3) {
    island.origin.pos = player.pos;
    island.origin.rot = player.rotation();
    island.origin.scale = player.scale;
    island.hide_head = player.view == View::First;
    island.targets.look = player.pitch;
    island.targets.aside = fold(player.aside);
    if let Some(camera) = camera
        && let Some((eye, target)) = player.camera(player.eye(viewpoint), viewpoint[1] * island.origin.scale)
    {
        (camera.eye, camera.target) = (eye, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn step(p: &mut Player, input: &Input, dt: f32) {
        p.step(input, dt, &WorldMesh::plane());
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn walks_runs_and_strafes_at_the_set_speeds() {
        let mut p = Player::default();
        let walk = Input {
            forward: 1.0,
            ..Default::default()
        };
        for _ in 0..60 {
            step(&mut p, &walk, DT);
        }
        assert!(close(p.pos, [0.0, 0.0, WALK]), "{:?}", p.pos);
        let run = Input { run: true, ..walk };
        for _ in 0..60 {
            step(&mut p, &run, DT);
        }
        assert!(close(p.pos, [0.0, 0.0, WALK + RUN]), "{:?}", p.pos);
        // Right of an avatar facing +Z is -X.
        let mut p = Player::default();
        step(
            &mut p,
            &Input {
                right: 1.0,
                ..Default::default()
            },
            1.0,
        );
        assert!(close(p.pos, [-STRAFE, 0.0, 0.0]), "{:?}", p.pos);
        // Diagonal: no faster than straight.
        let mut p = Player::default();
        step(
            &mut p,
            &Input {
                forward: 1.0,
                right: 1.0,
                ..Default::default()
            },
            1.0,
        );
        assert!((p.pos[0].hypot(p.pos[2]) - WALK).abs() < 1e-4, "{:?}", p.pos);
    }

    #[test]
    fn turning_left_then_walking_heads_to_plus_x() {
        let mut p = Player::default();
        step(
            &mut p,
            &Input {
                look: [std::f32::consts::FRAC_PI_2, 0.0],
                ..Default::default()
            },
            0.0,
        );
        step(
            &mut p,
            &Input {
                forward: 1.0,
                ..Default::default()
            },
            1.0,
        );
        assert!(close(p.pos, [WALK, 0.0, 0.0]), "{:?}", p.pos);
        // The rotation turns +Z to the facing.
        assert!(close(
            civbb_core::math::rotate(p.rotation(), [0.0, 0.0, 1.0]),
            p.forward()
        ));
    }

    #[test]
    fn a_jump_rises_and_lands() {
        let mut p = Player::default();
        step(
            &mut p,
            &Input {
                jump: true,
                ..Default::default()
            },
            DT,
        );
        assert!(!p.grounded && p.pos[1] > 0.0);
        let mut top = 0.0_f32;
        for _ in 0..120 {
            step(&mut p, &Input::default(), DT);
            top = top.max(p.pos[1]);
        }
        // v² / 2g, give or take the integration.
        assert!((top - JUMP * JUMP / (2.0 * GRAVITY)).abs() < 0.03, "{top}");
        assert!(p.grounded && p.pos[1].abs() < 1e-5 && p.vertical == 0.0, "{p:?}");
    }

    #[test]
    fn floor_poses_cycle_hold_the_body_and_end_on_moving() {
        let mut p = Player::default();
        let pose = Input {
            pose: true,
            ..Default::default()
        };
        let walk = Input {
            forward: 1.0,
            look: [0.5, 0.0],
            ..Default::default()
        };
        step(&mut p, &pose, DT);
        assert_eq!(p.floor_pose, Some(FloorPose::Sitting));
        step(&mut p, &pose, DT);
        assert_eq!(p.floor_pose, Some(FloorPose::Lying));
        step(&mut p, &pose, DT);
        assert_eq!(p.floor_pose, None);
        step(&mut p, &pose, DT);
        // Moving ends the pose without a step or a turn that frame, then walks.
        step(&mut p, &walk, DT);
        assert!(
            p.floor_pose.is_none() && close(p.pos, [0.0; 3]) && p.yaw == 0.5,
            "{p:?}"
        );
        step(&mut p, &walk, DT);
        assert!(p.pos[2] > 0.0 && p.yaw == 1.0, "{p:?}");
        // So does jumping, without jumping.
        step(&mut p, &pose, DT);
        step(
            &mut p,
            &Input {
                jump: true,
                ..Default::default()
            },
            DT,
        );
        assert!(p.floor_pose.is_none() && p.grounded && p.vertical == 0.0, "{p:?}");
    }

    #[test]
    fn flying_moves_along_the_view_without_gravity_and_stops_at_the_ground() {
        let mut p = Player {
            flying: true,
            pitch: std::f32::consts::FRAC_PI_4,
            ..Default::default()
        };
        let ahead = Input {
            forward: 1.0,
            ..Default::default()
        };
        for _ in 0..60 {
            step(&mut p, &ahead, DT);
        }
        let d = WALK * std::f32::consts::FRAC_1_SQRT_2;
        assert!(close(p.pos, [0.0, d, d]) && !p.grounded, "{p:?}");
        // Hovering in place, then down into the ground, which holds.
        for _ in 0..60 {
            step(&mut p, &Input::default(), DT);
        }
        assert!(close(p.pos, [0.0, d, d]), "{p:?}");
        p.pitch = -std::f32::consts::FRAC_PI_4;
        for _ in 0..120 {
            step(&mut p, &ahead, DT);
        }
        assert!(p.pos[1].abs() < 1e-3 && p.pos[2] > 2.0 * d, "{p:?}");
        // Landing on foot again after flight stops.
        (p.flying, p.pos[1]) = (false, 1.0);
        for _ in 0..60 {
            step(&mut p, &Input::default(), DT);
        }
        assert!(p.grounded && p.pos[1].abs() < 1e-5, "{p:?}");
    }

    #[test]
    fn crouching_and_prone_toggle_and_slow_down() {
        let mut p = Player::default();
        let toggle = |crouch, prone| Input {
            crouch,
            prone,
            ..Default::default()
        };
        step(&mut p, &toggle(true, false), 0.0);
        assert_eq!(p.posture, Posture::Crouching);
        step(&mut p, &toggle(false, true), 0.0);
        assert_eq!(p.posture, Posture::Prone);
        step(&mut p, &toggle(false, true), 0.0);
        assert_eq!(p.posture, Posture::Standing);
        step(&mut p, &toggle(true, false), 0.0);
        step(
            &mut p,
            &Input {
                forward: 1.0,
                ..Default::default()
            },
            1.0,
        );
        assert!(close(p.pos, [0.0, 0.0, WALK / 2.0]), "{:?}", p.pos);
    }

    #[test]
    fn platform_values_are_in_avatar_space() {
        use Platform::*;
        let mut p = Player {
            yaw: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        };
        let input = Input {
            right: 1.0,
            look: [-0.1, 0.0],
            gestures: [1, 4],
            afk: true,
            ..Default::default()
        };
        step(&mut p, &input, 0.5);
        let values = p.platform_values(&input, 1.5);
        let value = |q| values.iter().find(|(p, _)| *p == q).expect("provided").1;
        // Strafing right at strafe speed while turning right at 0.2 rad/s.
        assert!((value(VelocityX) - STRAFE).abs() < 1e-3, "{values:?}");
        assert!(value(VelocityZ).abs() < 1e-3 && value(VelocityY) == 0.0);
        assert!((value(VelocityMagnitude) - STRAFE).abs() < 1e-3);
        assert!((value(AngularY) - 0.2).abs() < 1e-5);
        assert_eq!(
            [Grounded, Upright, Afk, TrackingType, VrMode].map(value),
            [1.0, 1.0, 1.0, 3.0, 0.0]
        );
        assert_eq!(
            [GestureLeft, GestureRight, GestureLeftWeight, GestureRightWeight].map(value),
            [1.0, 4.0, 1.0, 0.0]
        );
        // In the air: falling, not grounded.
        step(
            &mut p,
            &Input {
                jump: true,
                ..Default::default()
            },
            DT,
        );
        // Past the top of the jump (0.31 s), before landing (0.61 s).
        for _ in 0..25 {
            step(&mut p, &Input::default(), DT);
        }
        let values = p.platform_values(&Input::default(), 1.5);
        let value = |q| values.iter().find(|(p, _)| *p == q).expect("provided").1;
        assert!(value(VelocityY) < 0.0 && value(Grounded) == 0.0, "{values:?}");
    }

    #[test]
    fn pitch_stays_short_of_straight_up_and_down() {
        let mut p = Player::default();
        let up = Input {
            look: [0.0, 10.0],
            ..Default::default()
        };
        step(&mut p, &up, DT);
        assert_eq!(p.pitch, PITCH_LIMIT);
    }

    #[test]
    fn cameras_by_view() {
        let mut p = Player::default();
        let eye = [0.0, 1.5, 0.1];
        assert_eq!(p.camera(eye, 1.5), None);
        p.view = View::First;
        assert_eq!(p.camera(eye, 1.5), Some((eye, [0.0, 1.5, 1.1])));
        p.view = View::Third;
        let (from, at) = p.camera(eye, 1.5).expect("third person places the camera");
        assert_eq!(at, eye);
        assert!(close(from, [0.0, 1.5, 0.1 - THIRD_PERSON * 1.5]));
        assert_eq!(p.view.next(), View::Orbit);
    }

    #[test]
    fn eye_height_scales_speeds_and_the_jump_within_limits() {
        use Platform::*;
        let mut p = Player::default();
        // An avatar with its eyes at 1.5 m, doubled.
        p.rescale(Some(2.0), 1.5, None);
        assert_eq!((p.eye_height, p.scale), (Some(3.0), 2.0));
        let walk = Input {
            forward: 1.0,
            ..Default::default()
        };
        step(&mut p, &walk, 1.0);
        assert!(close(p.pos, [0.0, 0.0, 2.0 * WALK]), "{:?}", p.pos);
        // Platform velocities stay in avatar metres, so the gait matches the speed.
        let values = p.platform_values(&walk, 1.5);
        let value = |q| values.iter().find(|(p, _)| *p == q).expect("provided").1;
        assert!((value(VelocityZ) - WALK).abs() < 1e-4, "{values:?}");
        assert_eq!([ScaleFactor, ScaleFactorInverse, EyeHeight].map(value), [2.0, 0.5, 3.0]);
        assert!((value(EyeHeightPercent) - (3.0 - EYE_MIN) / (EYE_MAX - EYE_MIN)).abs() < 1e-6);
        // The jump reaches twice its height.
        let mut top = 0.0_f32;
        step(
            &mut p,
            &Input {
                jump: true,
                ..Default::default()
            },
            DT,
        );
        for _ in 0..120 {
            step(&mut p, &Input::default(), DT);
            top = top.max(p.pos[1]);
        }
        assert!((top - 2.0 * JUMP * JUMP / (2.0 * GRAVITY)).abs() < 0.05, "{top}");
        // Chosen heights stay within the limits; another avatar keeps the eye height and takes its own scale.
        p.rescale(Some(100.0), 1.5, None);
        assert_eq!(p.eye_height, Some(EYE_MAX));
        p.rescale(Some(1e-3), 1.5, None);
        assert_eq!(p.eye_height, Some(EYE_MIN));
        p.rescale(None, 0.8, None);
        assert_eq!(p.scale, EYE_MIN / 0.8);
        // No avatar, no scale.
        p.rescale(Some(2.0), 0.0, None);
        assert_eq!(p.scale, 1.0);
    }

    #[test]
    fn a_station_holds_the_player_until_a_jump_or_use() {
        use Platform::*;
        let station = Station {
            seat: [1.0, 0.0, 2.0],
            yaw: 1.0,
            exit: [1.0, 0.0, 3.0],
            seated: true,
        };
        let mut p = Player::default();
        p.sit(station);
        let walk = Input {
            forward: 1.0,
            look: [0.5, 0.2],
            crouch: true,
            ..Default::default()
        };
        step(&mut p, &walk, 1.0);
        assert_eq!((p.pos, p.yaw, p.posture), (station.seat, 1.0, Posture::Standing));
        assert_eq!((p.velocity, p.pitch), ([0.0; 3], 0.2));
        let values = p.platform_values(&walk, 1.5);
        let value = |q| values.iter().find(|(p, _)| *p == q).expect("provided").1;
        assert_eq!(
            [InStation, Seated, VelocityZ, Grounded].map(value),
            [1.0, 1.0, 0.0, 1.0]
        );
        for leave in [
            Input {
                jump: true,
                ..Default::default()
            },
            Input {
                interact: true,
                ..Default::default()
            },
        ] {
            p.sit(station);
            step(&mut p, &leave, DT);
            assert_eq!((p.pos, p.station), (station.exit, None));
        }
        // A station without sitting.
        p.sit(Station {
            seated: false,
            ..station
        });
        let values = p.platform_values(&Input::default(), 1.5);
        let value = |q| values.iter().find(|(p, _)| *p == q).expect("provided").1;
        assert_eq!([InStation, Seated].map(value), [1.0, 0.0]);
    }
}
