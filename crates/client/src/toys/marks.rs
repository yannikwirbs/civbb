//! The marks on things (ADR 0222), drawn over the world: a white ring around the one that a hand would take, an orange one around what
//! somebody waits for, with an open hand over it if it is this player who can give it.

use std::f32::consts::TAU;

use civbb_core::math::{length, scale, sub};
use civbb_format::math::Vec3;
use civbb_render::overlay::Vertex;
use civbb_ui::draw::{DrawList, Texture};

use crate::talking;

/// A ring's radius in metres for each metre from the viewer at least, so that it is seen from afar, and at least.
const SMALLEST: [f32; 2] = [0.02, 0.04];

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 0.95];
const ORANGE: [f32; 4] = [1.0, 0.3, 0.02, 0.95];
const DARK: [f32; 4] = [0.0, 0.0, 0.0, 0.5];

/// What a mark says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Says {
    /// The hand would take it.
    Take,
    /// This player waits for it.
    Waiting,
    /// Somebody waits for this player to let go of it.
    Wanted,
}

/// A mark on a thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// The thing's middle in the world.
    pub at: Vec3,
    /// The ring's radius to the right and upwards as the viewer sees it.
    axes: [Vec3; 2],
    /// What it says.
    pub says: Says,
}

impl Mark {
    /// Around a thing of that `radius` at `at`, facing the viewer at `eye` whose right and up are `right` and `up`.
    pub(crate) fn around(at: Vec3, radius: f32, [eye, right, up]: [Vec3; 3], says: Says) -> Mark {
        let radius = (1.1 * radius).max(SMALLEST[0] * length(sub(at, eye))).max(SMALLEST[1]);
        Mark {
            at,
            axes: [scale(right, radius), scale(up, radius)],
            says,
        }
    }
}

/// Appends `marks` to `out`.
pub(crate) fn draw(marks: &[Mark], out: &mut Vec<Vertex>) {
    let mut list = DrawList::default();
    for mark in marks {
        list.clear();
        let color = match mark.says {
            Says::Take => WHITE,
            Says::Waiting | Says::Wanted => ORANGE,
        };
        list.sector([0.0; 2], 0.94, 1.12, 0.0, TAU, DARK);
        list.sector([0.0; 2], 0.98, 1.08, 0.0, TAU, color);
        if mark.says == Says::Wanted {
            // Over the ring, y down.
            let y = -1.75;
            list.disc([0.0, y], 0.6, ORANGE);
            list.disc([0.0, y + 0.18], 0.2, WHITE);
            for (x, tall) in [(-0.15, 0.32), (-0.05, 0.4), (0.05, 0.4), (0.15, 0.32)] {
                list.rect(
                    [x - 0.035, y + 0.1 - tall],
                    [x + 0.035, y + 0.1],
                    [0.0; 2],
                    [0.0; 2],
                    WHITE,
                    Texture::None,
                );
            }
            list.line([0.12, y + 0.22], [0.36, y], 0.08, WHITE);
        }
        talking::face(&list, mark.at, mark.axes, out);
    }
}
