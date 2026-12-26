//! The item role: what a document needs to be held (ADR 0217).

use serde::{Deserialize, Serialize};

use crate::math::{Quat, Vec3};

/// The parts only an item has: a thing that the host provides and players hold.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// How a hand holds it.
    pub grip: Grip,
}

/// Where the wrist of the **right** hand is while it holds the item, in the item's own space (where the root stands, its
/// scale included; metres, +Y up, the item's front towards +Z, so its left is +X).
///
/// The wrist's axes are those of ADR 0144, the same for every avatar: **-Z points from the wrist to the fingers, +Y out of
/// the back of the hand**, so the palm looks along -Y; +X goes from the thumb to the little finger on the right hand (from the
/// little finger to the thumb on the left). The middle of the palm is about 6 cm along -Z and 2 cm along -Y from the wrist.
///
/// The left hand holds the item in the mirror, [`Grip::left`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grip {
    /// Where the wrist is.
    pub position: Vec3,
    /// Turns the wrist's axes into the item's: the unit quaternion that takes -Z to where the fingers point, and +Y to
    /// where the back of the hand looks.
    pub rotation: Quat,
}

impl Grip {
    /// The left hand's wrist: this one mirrored at the item's middle plane, x = 0, so that up stays up, the front stays in
    /// front, and what the right thumb touches on the item's left the left thumb touches on its right (ADR 0219).
    pub fn left(&self) -> Self {
        let ([px, py, pz], [x, y, z, w]) = (self.position, self.rotation);
        Self {
            position: [-px, py, pz],
            rotation: [x, -y, -z, w],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `q` applied to `v`.
    fn turn(q: Quat, v: Vec3) -> Vec3 {
        let cross = |a: Vec3, b: Vec3| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let u = [q[0], q[1], q[2]];
        let t = cross(u, v).map(|c| 2.0 * c);
        let tt = cross(u, t);
        std::array::from_fn(|k| v[k] + q[3] * t[k] + tt[k])
    }

    #[test]
    fn the_left_hand_is_the_mirror_of_the_right() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        // Any turn that no symmetry hides.
        let grip = Grip {
            position: [0.1, 0.2, 0.3],
            rotation: [0.5 * half, 0.5 * half, half, 0.5 * 2f32.sqrt() * half],
        };
        assert!(crate::math::is_unit(&grip.rotation));
        let left = grip.left();
        assert_eq!(left.left(), grip);
        assert_eq!(left.position, [-0.1, 0.2, 0.3]);
        // The fingers and the back of the hand point the same way in the mirror; across the hand the other way round, for a
        // mirrored right hand is a left one.
        for (axis, sign) in [([0.0, 0.0, -1.0], 1.0), ([0.0, 1.0, 0.0], 1.0), ([1.0, 0.0, 0.0], -1.0)] {
            let [x, y, z] = turn(grip.rotation, axis).map(|c| sign * c);
            let got = turn(left.rotation, axis);
            let far = [got[0] + x, got[1] - y, got[2] - z];
            assert!(far.iter().all(|d| d.abs() < 1e-6), "{axis:?}: {got:?}");
        }
    }
}
