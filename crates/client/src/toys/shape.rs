//! An item as hands and the ground meet it (ADR 0222): where its middle is and how large it is, how high it stands, and how a hand
//! of any size holds it.

use civbb_core::math::{Pose, add, conj, length, mul, rotate, scale, sub, transform_point};
use civbb_format::item::{self, Grip, Wear};
use civbb_format::math::Vec3;
use civbb_protocol::pose::{Goal, Point, rotation};
use civbb_protocol::thing::{self, Hand, Place, Spot};

use super::image::coarse_level;
use crate::island::Island;
use crate::package::Package;
use crate::view::skin_matrices;

/// The palm's middle from the wrist, in the wrist's axes, of a hand whose owner's eyes are at [`TALL`] ([`Grip`]).
const PALM: Vec3 = [0.0, -0.02, -0.06];
/// The eye height in metres that grips are made for.
pub const TALL: f32 = 1.6;
/// The largest item in metres from its middle that is reached for as such; a larger one is taken by its middle.
const LARGEST: f32 = 0.5;

/// What of an item matters beside its look, in its own space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    grip: Grip,
    /// How it is worn, if it is made for that.
    pub wear: Option<Wear>,
    /// What it does to the view of who holds or wears it.
    pub effects: Option<item::Effects>,
    /// The finest mip level that the effects' image may be sampled from while it turns or zooms (ADR 0257).
    pub level: Option<f32>,
    /// Its middle.
    pub middle: Vec3,
    /// From there to its furthest corner.
    pub radius: f32,
    /// Its lowest point's height.
    pub low: f32,
}

impl Shape {
    /// That of `package` at rest.
    pub fn of(package: &Package) -> Shape {
        let mut island = Island::new(package.model.clone(), 0, false, Pose::IDENTITY);
        island.step(0.0, &mut Default::default());
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        let mut joints = Vec::new();
        for (mesh, _) in (package.avatar.meshes.iter().zip(island.drawn())).filter(|(_, drawn)| **drawn) {
            skin_matrices(mesh, &island, &mut joints);
            for (i, p) in mesh.positions.iter().enumerate() {
                // By the joint that moves it most, which is exact for what is rigid.
                let skin = mesh.skin.as_ref().filter(|s| !s.joints.is_empty());
                let joint = skin.map_or(0, |s| {
                    let weights = s.vertex_weights[i].iter().zip(s.vertex_joints[i]);
                    weights.max_by(|a, b| a.0.total_cmp(b.0)).map_or(0, |(_, j)| j as usize)
                });
                let p = transform_point(&joints[joint], *p);
                for k in 0..3 {
                    (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
                }
            }
        }
        let grip = package.avatar.item().map_or(NO_GRIP, |item| item.grip);
        // Nothing to see, or clips have thrown it out of the world.
        if !(0..3).all(|k| lo[k] <= hi[k] && lo[k].abs().max(hi[k].abs()) < 100.0) {
            (lo, hi) = ([-0.05; 3], [0.05; 3]);
        }
        Shape {
            grip,
            wear: package.avatar.item().and_then(|item| item.wear),
            effects: package.avatar.item().and_then(|item| item.effects),
            level: (package.avatar.item().and_then(|item| item.effects?.image))
                .and_then(|i| coarse_level(package.textures.get(i.texture as usize)?.as_ref())),
            middle: scale(add(lo, hi), 0.5),
            radius: (length(sub(hi, lo)) / 2.0).min(LARGEST),
            low: lo[1],
        }
    }

    /// How `hand` holds it, of someone `size` times as large as grips are made for: the palm where the grip has it, and the wrist
    /// as far from there as that hand's is.
    pub fn grip(&self, hand: Hand, size: f32) -> thing::Grip {
        let grip = match hand {
            Hand::Left => self.grip.left(),
            Hand::Right => self.grip,
        };
        let back = conj(grip.rotation);
        let pos = sub(scale(PALM, size - 1.0), rotate(back, grip.position));
        thing::Grip {
            hand,
            offset: Goal {
                pos: Point::from_metres(pos),
                rot: rotation::encode(back),
            },
        }
    }
}

const NO_GRIP: Grip = Grip {
    position: [0.0; 3],
    rotation: [0.0, 0.0, 0.0, 1.0],
};

/// The palm's middle of the hand at `wrist`, of someone of that `size`.
pub fn palm(wrist: &Pose, size: f32) -> Vec3 {
    wrist.point(scale(PALM, size))
}

/// Where something held so is, the holder's hand at `wrist`.
pub fn held(wrist: &Pose, grip: &thing::Grip) -> Pose {
    Pose {
        pos: wrist.point(grip.offset.pos.metres()),
        rot: mul(wrist.rot, rotation::decode(grip.offset.rot)),
        scale: 1.0,
    }
}

/// Where something lies, in the world.
pub fn lying(place: &Place) -> Pose {
    let root = civbb_protocol::pose::Pose {
        root: place.pos,
        ..Default::default()
    };
    Pose {
        pos: root.root_metres(),
        rot: rotation::decode(place.rot),
        scale: 1.0,
    }
}

/// The place at `pos`, upright and turned by `yaw`; 0 faces +Z.
pub fn place(pos: Vec3, yaw: f32) -> Place {
    let (s, c) = (yaw / 2.0).sin_cos();
    Place {
        pos: civbb_protocol::pose::Pose::root_from_metres(pos),
        rot: rotation::encode([0.0, s, 0.0, c]),
    }
}

/// Whether two spots are the same place, the same hold, whoever waits, or worn the same way.
pub fn same(a: &Spot, b: &Spot) -> bool {
    match (a, b) {
        (Spot::Lying(a), Spot::Lying(b)) => a == b,
        (Spot::Held { by: a, grip: g, .. }, Spot::Held { by: b, grip: h, .. }) => (a, g) == (b, h),
        (Spot::Worn { .. }, Spot::Worn { .. }) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        length(sub(a, b)) < 2e-3
    }

    #[test]
    fn a_hand_of_any_size_has_its_palm_where_the_grip_says() {
        let package = Package::new(civbb_corpus::items::unknown(), Vec::new());
        let shape = Shape::of(&package);
        assert!(
            close(shape.middle, [0.0, 0.05, 0.0]) && shape.low.abs() < 1e-6,
            "{shape:?}"
        );
        assert!((shape.radius - 0.05 * 3f32.sqrt()).abs() < 1e-4, "{shape:?}");
        // Any wrist: what counts is where the palm is on the item.
        let wrist = Pose {
            pos: [1.0, 2.0, 3.0],
            rot: civbb_core::math::euler_to_quat([20.0, 50.0, -70.0]),
            scale: 1.0,
        };
        for size in [0.2, 1.0, 3.0] {
            for (hand, side) in [(Hand::Left, 0.05), (Hand::Right, -0.05)] {
                let item = held(&wrist, &shape.grip(hand, size));
                // The box's side, on the side of that hand.
                let touched = item.point([side, 0.05, 0.0]);
                assert!(close(touched, palm(&wrist, size)), "{hand:?} {size}");
                // The fingers point to its front, the thumb up: that is -X on the right hand and +X on the left.
                let axis = |v| rotate(conj(item.rot), rotate(wrist.rot, v));
                assert!(close(axis([0.0, 0.0, -1.0]), [0.0, 0.0, 1.0]));
                assert!(close(axis([side.signum(), 0.0, 0.0]), [0.0, 1.0, 0.0]));
            }
        }
    }
}
