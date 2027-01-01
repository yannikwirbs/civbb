//! Where the local player looks (ADR 0333): the view's turn from a body that is held, the direction and the camera.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use civbb_core::math::{add, scale, sub};
use civbb_format::math::Vec3;

use super::{Player, THIRD_PERSON, View};

/// The turn the head takes for a view turned `aside` radians from the body: past a quarter turn it comes back towards
/// straight ahead, so it never flips behind the back and faces a camera that stands in front.
pub(crate) fn fold(aside: f32) -> f32 {
    match aside.abs() > FRAC_PI_2 {
        true => aside.signum() * (PI - aside.abs()),
        false => aside,
    }
}

impl Player {
    /// The mouse's turn `look` while a station or a floor pose holds the body: it turns the view alone, all the way
    /// round in third person and up to a quarter turn to each side otherwise. A headset turns no held body.
    pub(super) fn look_round(&mut self, look: f32) {
        let turned = self.aside + look;
        self.aside = match (self.vr, self.view) {
            (Some(_), _) => 0.0,
            (None, View::Third) if turned.abs() > PI => (turned + PI).rem_euclid(TAU) - PI,
            (None, View::Third) => turned,
            (None, _) => turned.clamp(-FRAC_PI_2, FRAC_PI_2),
        };
    }

    /// The body turns to where the view looks.
    pub(super) fn face_view(&mut self) {
        self.yaw = (self.yaw + self.aside).rem_euclid(TAU);
        self.aside = 0.0;
    }

    /// The unit vector along which the desktop's player looks.
    pub fn sight(&self) -> Vec3 {
        let ((sin, cos), (x, z)) = (self.pitch.sin_cos(), (self.yaw + self.aside).sin_cos());
        [x * cos, sin, z * cos]
    }

    /// The camera's eye and the point it looks at, for an avatar whose viewpoint is `eye` in the world and
    /// `height` metres above its origin; `None` in orbit mode.
    pub fn camera(&self, eye: Vec3, height: f32) -> Option<(Vec3, Vec3)> {
        let look = self.sight();
        match self.view {
            View::Orbit => None,
            View::First => Some((eye, add(eye, look))),
            View::Third => Some((sub(eye, scale(look, THIRD_PERSON * height.max(0.5))), eye)),
        }
    }
}
