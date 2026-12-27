//! Whether the microphone is on, shown fixed to the view, low on the left, in the headset and in the window (ADR
//! 0170): a bright green disc while the player is sent, a dim one with a struck-through microphone while not, a red one with it while a
//! moderator has the player muted for everybody (ADR 0233).

use std::f32::consts::TAU;

use bevy_ecs::prelude::*;
use civbb_core::math::{add, cross, dot, scale, sub, unit};
use civbb_format::math::{Mat4, Vec3};
use civbb_render::View;
use civbb_render::overlay::{NO_TEXTURE, Vertex};
use civbb_ui::draw::{DrawList, Texture};

use crate::menu::Overlay;
use crate::voice::Voice;

/// The matrix set of the plane one metre ahead of the head ([`ahead`]).
pub const AHEAD: u32 = 2;
/// The icon's centre on that plane in metres, right and down: 27° off the look, inside the desktop's lower edge.
pub const PLACE: [f32; 2] = [-0.3, 0.4];
/// The disc's radius in metres.
pub const RADIUS: f32 = 0.032;

/// The system of `NetworkApply` after the voice's: shows what the voice thread was told this frame.
pub(crate) fn microphone_system(voice: Res<Voice>, overlay: Option<ResMut<Overlay>>) {
    if let Some(mut overlay) = overlay {
        (overlay.microphone, overlay.silenced) = (voice.microphone(), voice.silenced());
    }
}

/// Metres on the plane one metre ahead of the head (x right, y down) to the world, column-major, for a head whose eyes
/// are `views` in a world `size` times the user's. One plane for both eyes, unlike [`civbb_render::overlay::lens`]: on
/// headsets whose displays are turned outwards, the same place in both lenses is not one place.
pub(crate) fn ahead(views: &[View], size: f32) -> Mat4 {
    let mean = |of: &dyn Fn(&View) -> Vec3| views.iter().map(of).fold([0.0; 3], add);
    let row = |v: &View, r: usize| [v.view_proj[r], v.view_proj[r + 4], v.view_proj[r + 8]];
    // Clip w is the distance along the look, clip x the way right plus a part of that.
    let forward = unit(mean(&|v| row(v, 3))).unwrap_or([0.0, 0.0, -1.0]);
    let across = mean(&|v| row(v, 0));
    let right = unit(sub(across, scale(forward, dot(across, forward)))).unwrap_or([1.0, 0.0, 0.0]);
    let down = cross(forward, right);
    let head = scale(mean(&|v| v.eye), 1.0 / views.len() as f32);
    let [x, y, z] = [right, down, forward].map(|a| scale(a, size));
    let o = add(head, z);
    [
        x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, z[0], z[1], z[2], 0.0, o[0], o[1], o[2], 1.0,
    ]
}

/// Appends the icon to `out`: nothing for `None`.
pub(crate) fn draw(on: Option<bool>, silenced: bool, out: &mut Vec<Vertex>) {
    let Some(on) = on else { return };
    let (disc, ink, stroke) = match (silenced, on) {
        (true, _) => ([0.6, 0.02, 0.02, 0.95], [1.0; 4], [1.0; 4]),
        (false, true) => ([0.02, 0.6, 0.1, 0.95], [1.0; 4], [0.0; 4]),
        (false, false) => ([0.02, 0.02, 0.02, 0.5], [0.35, 0.35, 0.35, 1.0], [0.8, 0.03, 0.03, 1.0]),
    };
    let at = |x: f32, y: f32| [PLACE[0] + x * RADIUS, PLACE[1] + y * RADIUS];
    let mut list = DrawList::default();
    list.disc(PLACE, RADIUS, disc);
    // The capsule, the bow around its lower half, the stand.
    list.disc(at(0.0, -0.42), 0.22 * RADIUS, ink);
    list.disc(at(0.0, 0.0), 0.22 * RADIUS, ink);
    list.rect(at(-0.22, -0.42), at(0.22, 0.0), [0.0; 2], [0.0; 2], ink, Texture::None);
    let bow = [0.34, 0.44].map(|r| r * RADIUS);
    list.sector(at(0.0, 0.0), bow[0], bow[1], TAU / 4.0, 3.0 * TAU / 4.0, ink);
    list.line(at(0.0, 0.4), at(0.0, 0.66), 0.1 * RADIUS, ink);
    list.line(at(-0.24, 0.66), at(0.24, 0.66), 0.1 * RADIUS, ink);
    if !on {
        list.line(at(-0.6, -0.6), at(0.6, 0.6), 0.16 * RADIUS, stroke);
    }
    out.extend(list.vertices.iter().map(|v| Vertex {
        pos: v.pos,
        uv: [0.0; 2],
        color: v.color,
        texture: NO_TEXTURE,
        space: AHEAD,
        depth: 0.0,
        level: 0.0,
    }));
}
