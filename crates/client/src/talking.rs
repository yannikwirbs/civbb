//! Who is talking, shown in the world (design doc §13, ADR 0172): a disc with a voice's bars above the head of everyone whose
//! voice arrives, bright while it is heard and dim and struck through while the player's own settings or the distance
//! silence it.

use civbb_core::math::{add, length, scale, sub};
use civbb_format::math::Vec3;
use civbb_render::overlay::{NO_TEXTURE, Vertex};
use civbb_ui::draw::{DrawList, Texture};

/// The matrix set of the world itself: vertices hold world coordinates, z in their depth.
pub const WORLD: u32 = 3;
/// The disc's centre above the head bone in metres, for an avatar at its own size: clear of hair and most hats.
const ABOVE: f32 = 0.4;
/// The disc's radius, in metres for each metre from the listener, and at least.
const RADIUS: [f32; 2] = [0.02, 0.04];

/// The centre and radius of the mark over a head at `head` of an avatar `size` times its own size, for a listener at `ear`.
pub(crate) fn mark(head: Vec3, size: f32, ear: Vec3) -> (Vec3, f32) {
    let at = add(head, [0.0, ABOVE * size, 0.0]);
    (at, (RADIUS[0] * length(sub(at, ear))).max(RADIUS[1]))
}

/// The mark above someone who talks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Talker {
    /// The disc's centre in the world.
    pub at: Vec3,
    /// Its radius to the right and upwards as the listener sees it.
    axes: [Vec3; 2],
    /// Whether the player hears it.
    pub heard: bool,
}

impl Talker {
    /// The mark for a head at `head` of an avatar `size` times its own size, facing the listener at `ear` whose right and
    /// up are `right` and `up`.
    pub(crate) fn above(head: Vec3, size: f32, [ear, right, up]: [Vec3; 3], heard: bool) -> Talker {
        let (at, radius) = mark(head, size, ear);
        Talker {
            at,
            axes: [scale(right, radius), scale(up, radius)],
            heard,
        }
    }
}

/// Appends the marks of `talkers` to `out`.
pub(crate) fn draw(talkers: &[Talker], out: &mut Vec<Vertex>) {
    let mut list = DrawList::default();
    for talker in talkers {
        let (disc, ink) = if talker.heard {
            ([0.02, 0.6, 0.1, 0.95], [1.0; 4])
        } else {
            ([0.02, 0.02, 0.02, 0.6], [0.35, 0.35, 0.35, 1.0])
        };
        // In radii around the centre, y down.
        list.clear();
        list.disc([0.0; 2], 1.0, disc);
        for (x, tall) in [(-0.4, 0.25), (0.0, 0.55), (0.4, 0.35)] {
            list.rect(
                [x - 0.1, -tall],
                [x + 0.1, tall],
                [0.0; 2],
                [0.0; 2],
                ink,
                Texture::None,
            );
        }
        if !talker.heard {
            list.line([-0.6, -0.6], [0.6, 0.6], 0.16, [0.8, 0.03, 0.03, 1.0]);
        }
        face(&list, talker.at, talker.axes, out);
    }
}

/// Appends `list` in the world: its origin at `at`, one to its right and one upwards as `axes` say, in plain colours.
pub(crate) fn face(list: &DrawList, at: Vec3, [right, up]: [Vec3; 2], out: &mut Vec<Vertex>) {
    out.extend(list.vertices.iter().map(|v| {
        let [x, y, z] = add(at, sub(scale(right, v.pos[0]), scale(up, v.pos[1])));
        Vertex {
            pos: [x, y],
            uv: [0.0; 2],
            color: v.color,
            texture: NO_TEXTURE,
            space: WORLD,
            depth: z,
            level: 0.0,
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_above_the_head_and_as_large_from_afar() {
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        for (z, size, radius) in [(-1.0, 1.0, 0.04), (-10.0, 1.0, 0.2), (-10.0, 2.0, 0.2)] {
            let head = [3.0, 1.5, z];
            let talker = Talker::above(head, size, [[3.0, 1.5 + ABOVE * size, 0.0], axes[0], axes[1]], true);
            let mut out = Vec::new();
            draw(&[talker], &mut out);
            assert!(out.iter().all(|v| v.space == WORLD && v.depth == z));
            let far = |k: usize, middle: f32| out.iter().map(|v| (v.pos[k] - middle).abs()).fold(0.0, f32::max);
            assert!((far(0, 3.0) - radius).abs() < 1e-3);
            assert!((far(1, 1.5 + ABOVE * size) - radius).abs() < 1e-3);
        }
    }
}
