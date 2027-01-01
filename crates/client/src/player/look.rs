//! Where the local player looks (ADR 0333): the view's turn from a body that is held, the direction and the camera.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use civbb_core::math::{Pose, add, length, rotate, scale, sub};
use civbb_format::math::Vec3;

use super::{FloorPose, Player, Posture, THIRD_PERSON, View};
use crate::controller::WorldMesh;
use crate::island::{Leans, Model};

/// The eye's glide to another posture's place has 1/e of the way left after so many seconds: 5 % after 0.2 s.
const GLIDE: f32 = 0.07;
/// So near its goal, in avatar metres, the eye is there.
const THERE: f32 = 1e-4;
/// The eye stays this share of its standing height above the avatar's origin.
const LOWEST: f32 = 0.05;
/// And so far from a wall, in metres at scale 1.
const CLEAR: f32 = 0.1;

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

    /// The body turns to where the view looks, under an eye that stays where it is.
    pub(super) fn face_view(&mut self) {
        if self.aside != 0.0 {
            let (s, c) = (-self.aside / 2.0).sin_cos();
            let eye = rotate([0.0, s, 0.0, c], add(self.viewpoint, self.lean));
            self.lean = sub(eye, self.viewpoint);
        }
        self.yaw = self.heading().rem_euclid(TAU);
        self.aside = 0.0;
    }

    /// Moves the eye towards where the posture of an avatar with that `model` has the head, but into no floor or wall.
    /// In a headset the head is the user's, and the eye its viewpoint.
    pub(super) fn glide(&mut self, model: &Model, viewpoint: Vec3, dt: f32, world: &WorldMesh) {
        if self.vr.is_some() {
            self.lean = [0.0; 3];
            return;
        }
        // While they are still being measured, which takes longer than a frame, the eye stays where it is.
        let of = |posture: fn(&Leans) -> Vec3| model.leans_known().map_or(self.lean, posture);
        let goal = match (self.station, self.floor_pose, self.posture) {
            (Some(s), ..) if s.seated => of(|l| l.seated),
            (_, Some(FloorPose::Sitting), _) => of(|l| l.sitting),
            (_, Some(FloorPose::Lying), _) => of(|l| l.lying),
            (.., Posture::Crouching) => of(|l| l.crouching),
            (.., Posture::Prone) => of(|l| l.prone),
            (.., Posture::Standing) => [0.0; 3],
        };
        let left = sub(goal, self.lean);
        self.lean = match length(left) > THERE {
            true => add(self.lean, scale(left, 1.0 - (-dt / GLIDE).exp())),
            false => goal,
        };
        if self.lean != [0.0; 3] {
            self.keep_clear(viewpoint, world);
        }
    }

    /// Takes the eye out of the floor, and back to [`CLEAR`] before a wall between the body's middle and it.
    fn keep_clear(&mut self, viewpoint: Vec3, world: &WorldMesh) {
        self.lean[1] = self.lean[1].max((LOWEST - 1.0) * viewpoint[1]);
        let [x, y, z] = add(viewpoint, self.lean);
        let far = x.hypot(z);
        if far <= 0.0 {
            return;
        }
        let along = rotate(self.rotation(), [x / far, 0.0, z / far]);
        let middle = add(self.pos, [0.0, y * self.scale, 0.0]);
        if let Some(wall) = world.ray(middle, along, (far + CLEAR) * self.scale) {
            let keeps = (wall / self.scale - CLEAR).max(0.0) / far;
            (self.lean[0], self.lean[2]) = (x * keeps - viewpoint[0], z * keeps - viewpoint[2]);
        }
    }

    /// The eye in the world, for an avatar with that `viewpoint`.
    pub fn eye(&self, viewpoint: Vec3) -> Vec3 {
        let origin = Pose {
            pos: self.pos,
            rot: self.rotation(),
            scale: self.scale,
        };
        origin.point(add(viewpoint, self.lean))
    }

    /// From where the desktop's player points at things, for eyes `height` metres above the ground when standing: the
    /// camera's eye.
    pub(crate) fn aims_from(&self, height: f32) -> Vec3 {
        let [x, _, z] = self.viewpoint;
        let off = add([x, 0.0, z], self.lean);
        add(
            add(self.pos, [0.0, height, 0.0]),
            scale(rotate(self.rotation(), off), self.scale),
        )
    }

    /// The yaw of where the desktop's player looks: the body's with the view's turn from it.
    pub fn heading(&self) -> f32 {
        self.yaw + self.aside
    }

    /// The unit vector along which the desktop's player looks.
    pub fn sight(&self) -> Vec3 {
        let ((sin, cos), (x, z)) = (self.pitch.sin_cos(), self.heading().sin_cos());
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
