//! How fast the player walks and how high it jumps: our own values, or what a world's scripts set (ADR 0299).

use crate::controller::{GRAVITY, JUMP, PEAK};

use super::{RUN, STRAFE, WALK};

/// The fastest a script may make the player walk, run or strafe, in m/s.
const FASTEST: f32 = 20.0;
/// The strongest gravity a script may set, as a factor on [`GRAVITY`].
const HEAVIEST: f32 = 10.0;

/// The local player's speeds. What scripts set is held to limits, as the node takes who runs or rises too much for a
/// cheater.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speeds {
    /// Forward and back in m/s.
    pub walk: f32,
    /// Forward and back when running, in m/s.
    pub run: f32,
    /// Sideways in m/s.
    pub strafe: f32,
    /// The upward speed a jump starts with, in m/s at scale 1. [`crate::controller::Body`] holds it to what reaches
    /// [`PEAK`] metres under `gravity`.
    pub jump: f32,
    /// A factor on [`GRAVITY`].
    pub gravity: f32,
}

impl Default for Speeds {
    fn default() -> Self {
        Self {
            walk: WALK,
            run: RUN,
            strafe: STRAFE,
            jump: JUMP,
            gravity: 1.0,
        }
    }
}

impl Speeds {
    /// Takes the value a script set, by its number (ADR 0295): 4 walk, 5 run, 6 strafe, 7 jump impulse, 8 gravity.
    /// What isn't finite and other numbers change nothing.
    pub fn set(&mut self, number: u32, value: f32) {
        if !value.is_finite() {
            return;
        }
        // No jump under any gravity allowed starts faster.
        let impulse = (2.0 * GRAVITY * HEAVIEST * PEAK).sqrt();
        let (speed, most) = match number {
            4 => (&mut self.walk, FASTEST),
            5 => (&mut self.run, FASTEST),
            6 => (&mut self.strafe, FASTEST),
            7 => (&mut self.jump, impulse),
            8 => (&mut self.gravity, HEAVIEST),
            _ => return,
        };
        *speed = value.clamp(0.0, most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{Body, WorldMesh};

    /// The highest the feet get in two seconds with a jump at the start.
    fn peak(speeds: Speeds) -> f32 {
        let world = WorldMesh::plane();
        let mut body = Body {
            jump: speeds.jump,
            gravity: speeds.gravity,
            ..Body::default()
        };
        let mut top: f32 = 0.0;
        for i in 0..240 {
            body.step(&world, [0.0; 3], i == 0, 1.0 / 120.0);
            top = top.max(body.pos[1]);
        }
        top
    }

    #[test]
    fn what_a_script_sets_is_held_to_the_limits() {
        let mut speeds = Speeds::default();
        for number in 4..=8 {
            speeds.set(number, f32::NAN);
            speeds.set(number, f32::INFINITY);
        }
        speeds.set(9, 1.0);
        assert_eq!(speeds, Speeds::default());
        for number in 4..=8 {
            speeds.set(number, -1.0);
        }
        let none = Speeds {
            walk: 0.0,
            run: 0.0,
            strafe: 0.0,
            jump: 0.0,
            gravity: 0.0,
        };
        assert_eq!(speeds, none);
        for number in 4..=8 {
            speeds.set(number, 1e9);
        }
        assert_eq!(
            [speeds.walk, speeds.run, speeds.strafe, speeds.gravity],
            [20.0, 20.0, 20.0, 10.0]
        );
        for gravity in [0.01, 0.3, 1.0, 10.0] {
            let top = peak(Speeds { gravity, ..speeds });
            assert!(top <= PEAK, "{gravity}: {top}");
        }
        assert!(peak(speeds) > PEAK - 0.1, "{}", peak(speeds));
        assert_eq!(peak(Speeds { gravity: 0.0, ..speeds }), 0.0);
    }

    /// Lighter gravity set in mid-air carries the player no higher.
    #[test]
    fn gravity_taken_away_in_a_jump_does_not_carry_the_player_off() {
        let world = WorldMesh::plane();
        let mut body = Body::default();
        body.step(&world, [0.0; 3], true, 1.0 / 60.0);
        body.gravity = 0.0;
        let height = body.pos[1];
        body.step(&world, [0.0; 3], false, 1.0 / 60.0);
        assert_eq!((body.vertical, body.pos[1]), (0.0, height));
    }
}
