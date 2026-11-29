//! Tracker input for the player (ADRs 0113, 0144): the [`Trackers`] resource that sources fill, the system that turns
//! it into the player island's IK targets (calibrating body trackers when asked), and the viewer's scripted source
//! (the headset's is [`crate::vr`]).

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy_ecs::prelude::*;
use civbb_anim::ik::Goal;
use civbb_anim::muscle::HAND;
use civbb_anim::tracking::{self, Calibration, Devices, ROLES, Role};
use civbb_core::math::{add, euler_to_quat, mul, scale};
use civbb_core::schedule::Dt;
use civbb_format::Document;

use crate::frame::Shows;
use crate::island::Island;
use crate::player::Player;

/// The player's trackers: sources (OpenXR in M1.4, OSC later, [`Scripted`] in the viewer) write `devices` in
/// `PosesIn`; [`trackers_system`] then calibrates when asked and sets the player island's IK targets.
#[derive(Resource, Clone, Debug, Default)]
pub struct Trackers {
    /// This frame's device poses in tracking space.
    pub devices: Devices,
    /// Calibrate the body trackers from this frame's `devices`: the user stands in the avatar's rest pose.
    pub calibrate: bool,
    /// The user's offsets per avatar, by package id (ADR 0144); the player island's targets come from its avatar's.
    pub calibrations: HashMap<u64, Calibration>,
    /// This frame's tracked finger muscles per hand (ADR 0129); they need no calibration.
    pub fingers: [Option<[f32; HAND]>; 2],
    /// The user's standing eye height in tracking metres, which maps the room to the avatar (ADR 0144): the source's
    /// estimate or the user's setting; `None` until known.
    pub height: Option<f32>,
}

impl Trackers {
    /// Avatar metres per tracking metre for `avatar`: its eye height over the user's, 1 until the user's is known.
    pub fn ratio(&self, avatar: &Document) -> f32 {
        let eyes = avatar.avatar().map_or(0.0, |a| a.viewpoint[1]);
        match self.height {
            Some(h) if h > 0.0 && eyes > 0.0 => eyes / h,
            _ => 1.0,
        }
    }
}

/// The tracker system of `PosesIn`, after the player's: sets the player island's IK targets from the devices through
/// its avatar's offsets (made on the first frame showing it, ADR 0144), after calibrating its body trackers if asked,
/// and its tracked fingers.
pub(crate) fn trackers_system(
    mut trackers: ResMut<Trackers>,
    player: Res<Player>,
    mut islands: Query<(&mut Island, &Shows)>,
) {
    let Some((mut island, shows)) = player.island.and_then(|e| islands.get_mut(e).ok()) else {
        return;
    };
    let (trackers, avatar) = (&mut *trackers, &shows.0.avatar);
    let ratio = trackers.ratio(avatar);
    let c = (trackers.calibrations)
        .entry(shows.0.id)
        .or_insert_with(|| Calibration::new(avatar));
    if std::mem::take(&mut trackers.calibrate) {
        c.wear(avatar, &trackers.devices, ratio);
    }
    island.targets = c.targets(&trackers.devices, ratio);
    island.targets.fingers = trackers.fingers;
}

/// The scripted wearer is this many times the avatar's size.
pub const USER: f32 = 1.1;
/// Seconds per cycle of the scripted paths.
const PERIOD: f32 = 4.0;

/// Scripted tracker paths, the viewer's debug source (`view --trackers N`): a user [`USER`] times the avatar's size
/// stands in its rest pose on the first frame, which calibrates its body trackers, then squats, sways and nods, circles the hands and
/// lifts the feet in turn.
#[derive(Resource, Clone, Debug)]
pub struct Scripted {
    roles: &'static [Role],
    /// The devices at rest, from the player's avatar on the first frame it is shown.
    rest: Option<Devices>,
    t: f32,
}

impl Scripted {
    /// 3 points (head and hands), 6 (plus hips and feet) or 10 (plus chest, elbows and knees); `None` for other counts.
    pub fn new(points: usize) -> Option<Self> {
        use Role as R;
        let roles: &'static [Role] = match points {
            3 => &[R::Head, R::LeftHand, R::RightHand],
            6 => &[R::Head, R::LeftHand, R::RightHand, R::Hips, R::LeftFoot, R::RightFoot],
            10 => &Role::ALL,
            _ => return None,
        };
        Some(Self {
            roles,
            rest: None,
            t: 0.0,
        })
    }

    /// The devices `t` seconds into the script.
    fn at(&self, rest: &Devices, t: f32) -> Devices {
        let (s, c) = (TAU * t / PERIOD).sin_cos();
        let (s2, c2) = (2.0 * TAU * t / PERIOD).sin_cos();
        let body = [0.05 * s, -0.1 * (1.0 - c), 0.0];
        let mut devices = [None; ROLES];
        for &role in self.roles {
            let Some(r) = rest[role as usize] else { continue };
            let lift = |side: f32| 0.1 * (side * s).max(0.0);
            let (offset, rot) = match role {
                Role::Head => (body, mul(euler_to_quat([15.0 * s2, 0.0, 0.0]), r.rot)),
                Role::LeftHand => (add(body, [0.0, 0.1 * s2, 0.1 * (c2 - 1.0)]), r.rot),
                Role::RightHand => (add(body, [0.0, -0.1 * s2, 0.1 * (c2 - 1.0)]), r.rot),
                Role::LeftFoot => ([0.0, lift(1.0), 0.5 * lift(1.0)], r.rot),
                Role::RightFoot => ([0.0, lift(-1.0), 0.5 * lift(-1.0)], r.rot),
                Role::LeftElbow | Role::RightElbow => (add(body, [0.0, -0.3, -0.2]), r.rot),
                Role::LeftKnee | Role::RightKnee => (add(body, [0.0, 0.0, 0.4]), r.rot),
                Role::Hips | Role::Chest => (body, r.rot),
            };
            devices[role as usize] = Some(Goal {
                pos: add(r.pos, offset),
                rot,
            });
        }
        devices
    }
}

/// The scripted source of `PosesIn`, before [`trackers_system`]: on the first frame showing the player's avatar,
/// devices at rest and a calibration; then the paths.
pub(crate) fn scripted_system(
    dt: Res<Dt>,
    mut scripted: ResMut<Scripted>,
    mut trackers: ResMut<Trackers>,
    player: Res<Player>,
    shows: Query<&Shows>,
) {
    let rest = match scripted.rest {
        Some(rest) => rest,
        None => {
            let Some(shows) = player.island.and_then(|e| shows.get(e).ok()) else {
                return;
            };
            let avatar = &shows.0.avatar;
            let (Some(bones), Some(a)) = (tracking::rest(avatar), avatar.avatar()) else {
                return;
            };
            // Body trackers on their bones at the user's size, the headset and wrists as their fixed offsets have them.
            let mut rest = bones.map(|b| {
                b.map(|g| Goal {
                    pos: scale(g.pos, USER),
                    ..g
                })
            });
            let fixed = Calibration::new(avatar).wearing(&bones, 1.0 / USER);
            for role in [Role::Head, Role::LeftHand, Role::RightHand] {
                rest[role as usize] = fixed[role as usize];
            }
            (trackers.height, trackers.calibrate) = (Some(a.viewpoint[1] * USER), true);
            *scripted.rest.insert(rest)
        }
    };
    trackers.devices = scripted.at(&rest, scripted.t);
    scripted.t += dt.0;
}
