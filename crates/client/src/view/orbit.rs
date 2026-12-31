//! The viewer's orbit camera, and where it starts: the grid of copies and an avatar's bounds.

use civbb_format::Document;
use civbb_format::math::Vec3;

/// An orbit camera: yaw and pitch around a target at a distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    /// The point looked at.
    pub target: Vec3,
    /// Rotation about +Y in radians; 0 looks from +Z.
    pub yaw: f32,
    /// Elevation in radians, kept within ±1.5.
    pub pitch: f32,
    /// Distance from the target.
    pub distance: f32,
}

/// What a mouse drag does to an [`Orbit`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    /// Turns it around its target (left button).
    Turn,
    /// Moves its target up and down (right button).
    Lift,
}

impl Orbit {
    /// The camera position.
    pub fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let t = self.target;
        let d = self.distance;
        [t[0] + d * cp * sy, t[1] + d * sp, t[2] + d * cp * cy]
    }

    /// Follows a mouse drag of `dx`, `dy` pixels.
    pub fn drag(&mut self, drag: Drag, dx: f32, dy: f32) {
        match drag {
            Drag::Turn => {
                self.yaw -= dx * 0.005;
                self.pitch = (self.pitch + dy * 0.005).clamp(-1.5, 1.5);
            }
            // What is looked at goes about as far as the mouse, at any distance.
            Drag::Lift => self.target[1] += dy * 0.0015 * self.distance,
        }
    }

    /// Zooms by `notches` wheel steps (positive moves closer).
    pub fn zoom(&mut self, notches: f32) {
        self.distance = (self.distance * 0.9_f32.powf(notches)).clamp(0.2, 500.0);
    }
}

/// Where each of `copies` avatars stands: a square grid `spacing` apart, centred on X, rows going back along -Z.
pub fn grid(copies: u32, spacing: f32) -> Vec<Vec3> {
    let cols = (copies as f32).sqrt().ceil().max(1.0) as u32;
    (0..copies)
        .map(|i| {
            let (c, r) = (i % cols, i / cols);
            [
                (c as f32 - (cols - 1) as f32 / 2.0) * spacing,
                0.0,
                -(r as f32) * spacing,
            ]
        })
        .collect()
}

/// The avatar's bind-pose bounds: lowest and highest corner over every mesh's vertices.
pub(crate) fn bounds(avatar: &Document) -> (Vec3, Vec3) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in avatar.meshes.iter().flat_map(|m| &m.positions) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if lo[0] > hi[0] { ([0.0; 3], [0.0; 3]) } else { (lo, hi) }
}
