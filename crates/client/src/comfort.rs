//! The comfort vignette (design doc §18, ADR 0131): how far it closes, from the artificial motion of what carries the
//! view, and the ring it draws in front of the eyes.

use std::f32::consts::{PI, TAU};

use bevy_ecs::prelude::*;
use civbb_core::math::{Pose, conj, length, mul, sub};
use civbb_core::schedule::Dt;
use civbb_render::overlay::{NO_TEXTURE, Vertex};

use crate::extract::Camera;
use crate::gamepad::SMOOTH;
use crate::menu::Overlay;
use crate::player::{Player, WALK};

/// The vignette's amount moves towards its target at most this much per second.
pub const RATE: f32 = 4.0;
/// A frame that moves the view's carrier further than this (in metres at the player's scale) is a jump, not motion.
const JUMP: f32 = 2.0;
/// A frame that turns it further than this is a snap, not motion: 15°.
const SNAP: f32 = PI / 12.0;
/// Segments of the ring.
const SEGMENTS: usize = 48;
/// The view's clear half-angle with the vignette open, and how much it narrows closed: 50° to 25°.
const OPEN: f32 = 5.0 * PI / 18.0;
const NARROWS: f32 = 5.0 * PI / 36.0;
/// The fade from clear to black: 20°.
const FADE: f32 = PI / 9.0;
/// Black reaches out to 89°.
const EDGE: f32 = 89.0 * PI / 180.0;
/// The matrix set the ring is drawn in: in front of the eyes ([`civbb_render::overlay::lens`]).
pub const LENS: u32 = 1;

/// The comfort settings and the vignette's state.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Comfort {
    /// The vignette's strength, 0 (off) to 1.
    pub vignette: f32,
    /// How far the vignette is closed, 0 to 1: the strength times the artificial motion, eased at [`RATE`].
    pub amount: f32,
    /// Where the view's carrier was at the last frame.
    last: Option<Pose>,
}

/// The artificial motion of the view's carrier from `a` to `b` over `dt` seconds at the player's `scale`, 0 to 1: its
/// speed over walking speed or its turn rate over smooth turning's, whichever is larger; 0 for a jump or a snap.
pub fn motion(a: &Pose, b: &Pose, dt: f32, scale: f32) -> f32 {
    let moved = length(sub(b.pos, a.pos));
    // The relative turn's angle; atan2 stays exact for tiny turns, where acos of a dot product does not.
    let [x, y, z, w] = mul(conj(a.rot), b.rot);
    let turned = 2.0 * length([x, y, z]).atan2(w.abs());
    if dt <= 0.0 || moved > JUMP * scale || turned > SNAP {
        return 0.0;
    }
    (moved / (WALK * scale * dt)).max(turned / (SMOOTH * dt)).min(1.0)
}

/// The comfort system of `PosesIn`, after the player's and the stage's: moves the vignette's amount towards its
/// strength times the motion of the play space in the world (VR, [`Camera::stage`]) or of the player's origin
/// without its turning (the desktop: the mouse is the head), and hands it to the [`Overlay`].
pub(crate) fn comfort_system(
    dt: Res<Dt>,
    player: Res<Player>,
    camera: Res<Camera>,
    mut comfort: ResMut<Comfort>,
    overlay: Option<ResMut<Overlay>>,
) {
    let carrier = camera.stage.unwrap_or(Pose {
        pos: player.pos,
        ..Pose::IDENTITY
    });
    let moving = comfort
        .last
        .map_or(0.0, |last| motion(&last, &carrier, dt.0, player.scale));
    comfort.last = Some(carrier);
    let (target, step) = (comfort.vignette.clamp(0.0, 1.0) * moving, RATE * dt.0);
    comfort.amount += (target - comfort.amount).clamp(-step, step);
    if let Some(mut overlay) = overlay {
        overlay.vignette = comfort.amount;
    }
}

/// Appends the vignette closed by `amount` (0 to 1) to `out`, in tangents of the angle off the eye's axis
/// ([`LENS`]): clear inside 50° to 25°, fading to black over 20°, black out to 89°. Nothing while it is open.
pub fn vignette(amount: f32, out: &mut Vec<Vertex>) {
    if amount <= 0.0 {
        return;
    }
    let clear = OPEN - NARROWS * amount.min(1.0);
    let rings = [(clear.tan(), 0.0), ((clear + FADE).tan(), 1.0), (EDGE.tan(), 1.0)];
    let at = |(r, alpha): (f32, f32), i: usize| {
        let (s, c) = (TAU * i as f32 / SEGMENTS as f32).sin_cos();
        Vertex {
            pos: [r * c, r * s],
            uv: [0.0; 2],
            color: [0.0, 0.0, 0.0, alpha],
            texture: NO_TEXTURE,
            space: LENS,
            depth: 0.0,
            level: 0.0,
        }
    };
    for pair in rings.windows(2) {
        let (inner, outer) = (pair[0], pair[1]);
        for i in 0..SEGMENTS {
            let [a, b, c, d] = [at(inner, i), at(inner, i + 1), at(outer, i + 1), at(outer, i)];
            out.extend([a, b, c, a, c, d]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(pos: [f32; 3], yaw: f32) -> Pose {
        let (s, c) = (yaw / 2.0).sin_cos();
        Pose {
            pos,
            rot: [0.0, s, 0.0, c],
            scale: 1.0,
        }
    }

    #[test]
    fn walking_or_smooth_turning_is_full_motion_and_jumps_are_none() {
        let dt = 1.0 / 60.0;
        let still = at([0.0; 3], 0.0);
        assert_eq!(motion(&still, &still, dt, 1.0), 0.0);
        let half = motion(&still, &at([0.0, 0.0, WALK * dt / 2.0], 0.0), dt, 1.0);
        assert!((half - 0.5).abs() < 1e-3, "{half}");
        // At twice the scale, walking speed is twice as fast.
        let scaled = motion(&still, &at([0.0, 0.0, WALK * dt], 0.0), dt, 2.0);
        assert!((scaled - 0.5).abs() < 1e-3, "{scaled}");
        assert_eq!(motion(&still, &at([0.0, 0.0, 1.0], 0.0), dt, 1.0), 1.0);
        let turning = motion(&still, &at([0.0; 3], SMOOTH * dt), dt, 1.0);
        assert!((turning - 1.0).abs() < 1e-2, "{turning}");
        // A 30° snap and a 3 m teleport are not motion.
        assert_eq!(motion(&still, &at([0.0; 3], PI / 6.0), dt, 1.0), 0.0);
        assert_eq!(motion(&still, &at([3.0, 0.0, 0.0], 0.0), dt, 1.0), 0.0);
    }

    #[test]
    fn the_ring_narrows_with_the_amount() {
        let mut out = Vec::new();
        vignette(0.0, &mut out);
        assert!(out.is_empty());
        let inner = |amount: f32| {
            let mut out = Vec::new();
            vignette(amount, &mut out);
            assert_eq!(out.len(), 2 * SEGMENTS * 6);
            assert!(out.iter().all(|v| v.space == LENS && v.color[..3] == [0.0; 3]));
            // The clear disc's radius: the smallest radius of a transparent vertex.
            (out.iter().filter(|v| v.color[3] == 0.0))
                .map(|v| v.pos[0].hypot(v.pos[1]))
                .fold(f32::MAX, f32::min)
        };
        assert!((inner(0.01) - (OPEN - NARROWS * 0.01).tan()).abs() < 1e-4);
        assert!((inner(1.0) - (5.0 * PI / 36.0).tan()).abs() < 1e-4);
    }
}
