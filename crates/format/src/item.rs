//! The item role: what a document needs to be held and worn (ADRs 0217, 0225).

use serde::{Deserialize, Serialize};

use crate::math::{Quat, Vec3};

/// The parts only an item has: a thing that the host provides and players hold.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// How a hand holds it.
    pub grip: Grip,
    /// How it is worn; `None` for an item that is only held.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wear: Option<Wear>,
    /// What it does to the view of who holds or wears it; `None` for most.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effects: Option<Effects>,
}

/// What an item does to the view of who holds or wears it (ADR 0255). All but `waves` are shares, 0 to 1, of the most that a
/// client shows, so that the client's limits can change and every package stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Effects {
    /// How far colours turn: 1 is once around.
    pub hue: f32,
    /// How often the turn swings to and fro per second, as a share of the client's fastest; 0: it stands still.
    pub hue_speed: f32,
    /// How much colour goes.
    pub grey: f32,
    /// How far the view waves.
    pub wobble: f32,
    /// How blurred it is.
    pub blur: f32,
    /// How large its blocks are.
    pub blocks: f32,
    /// How dark its rim is.
    pub edges: f32,
    /// Waves of the wobble per unit of tangent of the angle off the eye's axis, 1 to 10.
    pub waves: f32,
    /// How fast the waves move, as a share of the client's fastest.
    pub wobble_speed: f32,
    /// An image of the item's own over the view (ADR 0257); `None` for most.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<Image>,
}

/// An item's image over the view: centred, half transparent at most (ADR 0257). All floats are shares, 0 to 1, of the most
/// that a client shows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image {
    /// Index into [`Document::textures`](crate::Document::textures) of a square image.
    pub texture: u32,
    /// How opaque it is.
    pub opacity: f32,
    /// How large.
    pub size: f32,
    /// How fast it turns.
    pub spin: f32,
    /// How deep its opacity swings.
    pub pulse: f32,
    /// How deep its size swings.
    pub zoom: f32,
    /// How fast both swing.
    pub speed: f32,
}

/// The part of a body that an item is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// On the head: the point is the top of the head, the width that of the head a little above the eyes, hair included.
    Head,
    /// On the face: the point is between the eyes on the skin, the width that of the head at the eyes.
    Face,
    /// On the back: the point is on the back between the shoulders, the width from one shoulder joint to the other.
    Back,
    /// On either hand: the point is the wrist, the width from there to the middle finger's first joint.
    Hand,
    /// Around the hips: the point is their middle, the width that of the body there.
    Hips,
}

/// How a body wears the item, in the item's own space like a [`Grip`]. The item is scaled so that `width` becomes the width of the
/// wearer's own part, and goes where `position` meets that part's point.
///
/// The axes of a part are those of an avatar at rest: +Y up, +Z to the front, so +X to its left. Those of a hand: +Y out of its
/// back, +Z to the fingers; the left hand wears the item in the mirror, as [`Grip::left`] holds it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wear {
    /// Where.
    pub part: Part,
    /// Where the part's point is.
    pub position: Vec3,
    /// Turns the part's axes into the item's: the unit quaternion that takes +Y to where the part's up is, and +Z to its front.
    pub rotation: Quat,
    /// How wide the part is that it fits as it is, in metres.
    pub width: f32,
}

impl Wear {
    /// Of an item for a hand, how the left one wears it: in the mirror at the item's middle plane, x = 0.
    pub fn left(&self) -> Self {
        let Grip { position, rotation } = Grip {
            position: self.position,
            rotation: self.rotation,
        }
        .left();
        Self {
            position,
            rotation,
            ..*self
        }
    }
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
