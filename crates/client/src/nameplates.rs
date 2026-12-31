//! Names over the other players (ADR 0247): a plate in the world over each head, facing the viewer. A plate before the
//! player's eyes also says that the world's scripts do not run (#344).
//!
//! Names are 3 to 20 of `[A-Za-z0-9_]` (hub-client refuses any other), so the glyphs they need are few and the atlas holds them.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

use bevy_ecs::prelude::*;
use civbb_core::math::{add, length, scale, sub};
use civbb_core::schedule::Dt;
use civbb_format::math::Vec3;
use civbb_protocol::PlayerId;
use civbb_render::overlay::{NO_TEXTURE, Vertex};
use civbb_ui::draw::{DrawList, Texture};
use civbb_ui::text::Text;

use crate::extract::Camera;
use crate::frame::Shows;
use crate::island::Island;
use crate::menu::{ExpressionMenu, Overlay};
use crate::net::Network;
use crate::net::names::Names;
use crate::net::remote::RemotePlayer;
use crate::scripts::Scripts;
use crate::talking::{self, WORLD};
use crate::voice;
use crate::vr::HeadsetPoses;

/// The letters' height, in metres for each metre from the viewer, and at least.
const HEIGHT: [f32; 2] = [0.02, 0.05];
/// Up to this many metres from the viewer a plate is whole, and from this many on there is none.
const FADE: [f32; 2] = [15.0, 20.0];
/// Only the nearest have one.
const MOST: usize = 32;
/// The letters' height in the atlas's pixels, in which a plate is laid out.
const LETTERS: f32 = 40.0;
/// Half a plate's height, and what it is wider than its letters on each side, in those pixels.
const HALF: f32 = 26.0;
const PAD: f32 = 10.0;
/// Names laid out before all are forgotten, those of players who are gone with them.
const KEPT: usize = 256;
/// Seconds that the note on the scripts stays, and how many of them it fades for.
const NOTED: [f32; 2] = [10.0, 1.0];
/// Metres from the eyes to it, ahead and down, and its letters' height.
const NOTE: [f32; 3] = [1.5, 0.3, 0.04];

/// A name as laid out around the origin, in atlas pixels with y down; empty without fonts.
#[derive(Debug)]
struct Laid {
    name: String,
    list: DrawList,
}

/// The plate over one head.
#[derive(Clone, Debug)]
pub struct Plate {
    /// Its centre in the world.
    pub at: Vec3,
    /// One atlas pixel to the right and upwards as the viewer sees it.
    axes: [Vec3; 2],
    alpha: f32,
    laid: Arc<Laid>,
}

impl Plate {
    /// The plate for a head at `head` of an avatar `size` times its own size, facing the viewer at `ear` whose right and up
    /// are `right` and `up`: just above where the talker's mark is. `None` when too far.
    fn over(head: Vec3, size: f32, [ear, right, up]: [Vec3; 3], laid: Arc<Laid>) -> Option<Plate> {
        let alpha = ((FADE[1] - length(sub(head, ear))) / (FADE[1] - FADE[0])).min(1.0);
        if alpha <= 0.0 {
            return None;
        }
        let (mark, radius) = talking::mark(head, size, ear);
        let pixel = (HEIGHT[0] * length(sub(mark, ear))).max(HEIGHT[1]) / LETTERS;
        Some(Plate {
            at: add(mark, scale(up, 1.25 * radius + HALF * pixel)),
            axes: [scale(right, pixel), scale(up, pixel)],
            alpha,
            laid,
        })
    }

    /// `list`, laid out around the origin in atlas pixels with y down, called `name`; [`Plate::put`] says where it is.
    pub(crate) fn board(name: &str, list: DrawList) -> Plate {
        Plate {
            at: [0.0; 3],
            axes: [[0.0; 3]; 2],
            alpha: 1.0,
            laid: Arc::new(Laid {
                name: name.into(),
                list,
            }),
        }
    }

    /// Puts its middle at `at`, one pixel to the right and upwards being `axes`.
    pub(crate) fn put(&mut self, at: Vec3, axes: [Vec3; 2]) {
        (self.at, self.axes) = (at, axes);
    }

    /// The name it shows, or the note.
    pub fn name(&self) -> &str {
        &self.laid.name
    }
}

/// Someone who may get a plate: how far the head is, where, and the avatar's size.
#[derive(Clone, Copy, Debug)]
struct Near {
    far: f32,
    player: PlayerId,
    head: Vec3,
    size: f32,
}

/// Leaves the [`MOST`] nearest, from far to near as they are drawn.
fn nearest(all: &mut Vec<Near>) {
    all.sort_unstable_by(|a, b| a.far.total_cmp(&b.far).then(a.player.0.cmp(&b.player.0)));
    all.truncate(MOST);
    all.reverse();
}

/// Whether names are shown, and what a frame of them reuses.
#[derive(Resource)]
pub struct Nameplates {
    /// Switched on the menu's safety page, and kept.
    pub on: bool,
    /// By the name shown.
    laid: HashMap<String, Arc<Laid>>,
    /// The [`Text::generation`] the layouts point into.
    generation: u64,
    order: Vec<Near>,
    /// "Player N" of who has no name yet.
    number: String,
}

impl Default for Nameplates {
    fn default() -> Self {
        Self {
            on: true,
            laid: HashMap::new(),
            generation: 0,
            order: Vec::new(),
            number: String::new(),
        }
    }
}

/// `name` as laid out; kept until the atlas is another.
fn lay(kept: &mut HashMap<String, Arc<Laid>>, generation: &mut u64, text: &mut Text, name: &str) -> Arc<Laid> {
    if *generation != text.generation() || kept.len() >= KEPT {
        kept.clear();
        *generation = text.generation();
    }
    if let Some(laid) = kept.get(name) {
        return Arc::clone(laid);
    }
    let mut letters = DrawList::default();
    // Always around the same point, as glyphs snap to whole pixels; wide enough for twenty of the widest.
    text.label(&mut letters, name, [0.0; 2], 1024.0, LETTERS, [1.0; 4]);
    let mut list = DrawList::default();
    if let Some(half) = letters.vertices.iter().map(|v| v.pos[0].abs()).reduce(f32::max) {
        let (min, max) = ([-half - PAD, -HALF], [half + PAD, HALF]);
        list.rect(min, max, [0.0; 2], [0.0; 2], [0.0, 0.0, 0.0, 0.5], Texture::None);
        list.vertices.append(&mut letters.vertices);
    }
    let laid = Arc::new(Laid {
        name: name.into(),
        list,
    });
    kept.insert(name.into(), Arc::clone(&laid));
    laid
}

/// The system of `Extract` that puts a plate over every other player shown, unless switched off or the start screen is up.
pub(crate) fn plates_system(
    mut plates: ResMut<Nameplates>,
    (menu, overlay): (Option<ResMut<ExpressionMenu>>, Option<ResMut<Overlay>>),
    (camera, headset): (Option<Res<Camera>>, Option<Res<HeadsetPoses>>),
    (net, names): (Option<Res<Network>>, Option<Res<Names>>),
    players: Query<(&Island, &Shows, &RemotePlayer)>,
) {
    let Some(mut overlay) = overlay else {
        return;
    };
    overlay.plates.clear();
    let (Some(mut menu), Some(camera)) = (menu, camera) else {
        return;
    };
    // While covered, the atlas in the overlay is the start screen's.
    if !plates.on || menu.covered {
        return;
    }
    // The renderer has one atlas, so the glyphs are the menu's.
    let Some(text) = menu.glyphs() else {
        return;
    };
    let (ear, [right, up, _]) = voice::head(&camera, headset.as_deref());
    let p = &mut *plates;
    p.order.clear();
    p.order.extend(players.iter().filter_map(|(island, shows, remote)| {
        let head = voice::mouth(island, shows);
        let far = length(sub(head, ear));
        (far < FADE[1]).then_some(Near {
            far,
            player: remote.player,
            head,
            size: island.origin.scale,
        })
    }));
    nearest(&mut p.order);
    for near in &p.order {
        let who = net.as_ref().and_then(|n| Some(n.players.get(&near.player)?.who));
        let known = names.as_ref().zip(who).and_then(|(names, who)| names.of(who));
        let name = known.unwrap_or_else(|| {
            p.number.clear();
            _ = write!(p.number, "Player {}", near.player.0);
            &p.number
        });
        let laid = lay(&mut p.laid, &mut p.generation, text, name);
        overlay
            .plates
            .extend(Plate::over(near.head, near.size, [ear, right, up], laid));
    }
    if !overlay.plates.is_empty() {
        overlay.atlas = Some(Arc::clone(text.atlas()));
    }
}

/// The system of `Extract` that tells the player once that the world's scripts do not run, in a headset too.
pub(crate) fn note_system(
    (scripts, dt): (Res<Scripts>, Res<Dt>),
    (menu, overlay): (Option<ResMut<ExpressionMenu>>, Option<ResMut<Overlay>>),
    (camera, headset): (Option<Res<Camera>>, Option<Res<HeadsetPoses>>),
    mut noted: Local<f32>,
) {
    let Some(mut overlay) = overlay else {
        return;
    };
    overlay.note = None;
    let (Some(note), Some(mut menu), Some(camera)) = (scripts.note(), menu, camera) else {
        return;
    };
    let left = NOTED[0] - *noted;
    if menu.covered || left <= 0.0 {
        return;
    }
    let Some(text) = menu.glyphs() else {
        return;
    };
    *noted += dt.0;
    let laid = lay(&mut HashMap::new(), &mut 0, text, &format!("World: {note}"));
    let (eyes, [right, up, back]) = voice::head(&camera, headset.as_deref());
    let pixel = NOTE[2] / LETTERS;
    overlay.note = Some(Plate {
        at: sub(eyes, add(scale(back, NOTE[0]), scale(up, NOTE[1]))),
        axes: [scale(right, pixel), scale(up, pixel)],
        alpha: (left / NOTED[1]).min(1.0),
        laid,
    });
    overlay.atlas = Some(Arc::clone(text.atlas()));
}

/// Appends `plates` in the world, their letters sampling the bindless slot `atlas`.
pub(crate) fn draw(plates: &[Plate], atlas: u32, out: &mut Vec<Vertex>) {
    for plate in plates {
        let [right, up] = plate.axes;
        out.extend(plate.laid.list.vertices.iter().map(|v| {
            let [x, y, z] = add(plate.at, sub(scale(right, v.pos[0]), scale(up, v.pos[1])));
            let [r, g, b, a] = v.color;
            Vertex {
                pos: [x, y],
                uv: v.uv,
                color: [r, g, b, a * plate.alpha],
                texture: if v.texture == Texture::Atlas { atlas } else { NO_TEXTURE },
                space: WORLD,
                depth: z,
                level: 0.0,
            }
        }));
    }
}

/// A plate as [`plates_system`] makes it, for the renderer's test; `None` too far.
#[cfg(test)]
pub(crate) fn plate(text: &mut Text, name: &str, head: Vec3, view: [Vec3; 3]) -> Option<Plate> {
    let laid = lay(&mut HashMap::new(), &mut 0, text, name);
    Plate::over(head, 1.0, view, laid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plate_faces_the_viewer_and_keeps_its_size_from_afar() {
        let laid = Arc::new(Laid {
            name: "Ben".into(),
            list: DrawList::default(),
        });
        let view = [[0.0, 1.5, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];
        for (far, pixel, alpha) in [(1.0, 0.05, 1.0), (10.0, 0.2, 1.0), (17.5, 0.35, 0.5)] {
            let head = [far, 1.5, 0.0];
            let plate = Plate::over(head, 1.0, view, Arc::clone(&laid)).expect("near enough");
            assert!((length(plate.axes[0]) * LETTERS - pixel).abs() < 0.01, "{far}");
            assert_eq!(plate.axes.map(|a| scale(a, 1.0 / length(a))), [view[1], view[2]]);
            assert!((plate.alpha - alpha).abs() < 0.01, "{far}: {}", plate.alpha);
            let (mark, radius) = talking::mark(head, 1.0, view[0]);
            assert_eq!((plate.at[0], plate.at[2]), (far, 0.0));
            assert!(
                plate.at[1] - HALF * length(plate.axes[1]) > mark[1] + radius,
                "over the mark"
            );
        }
        assert!(Plate::over([20.5, 1.5, 0.0], 1.0, view, laid).is_none());
    }

    #[test]
    fn only_the_nearest_are_named() {
        let mut all: Vec<Near> = (0..40)
            .map(|i| Near {
                far: (40 - i) as f32 * 0.1,
                player: PlayerId(i),
                head: [0.0; 3],
                size: 1.0,
            })
            .collect();
        nearest(&mut all);
        let players: Vec<u16> = all.iter().map(|n| n.player.0).collect();
        assert_eq!(players, (8..40).collect::<Vec<_>>(), "from far to near");
    }

    #[test]
    fn a_name_is_laid_out_once() {
        let (mut kept, mut generation) = (HashMap::new(), 0);
        let mut text = Text::without_fonts();
        let first = lay(&mut kept, &mut generation, &mut text, "Ben");
        text.begin();
        assert!(Arc::ptr_eq(&first, &lay(&mut kept, &mut generation, &mut text, "Ben")));
        // Fonts arrived, or (the ui crate's test) the atlas was cleared: another generation.
        let mut text = Text::without_fonts();
        assert!(!Arc::ptr_eq(&first, &lay(&mut kept, &mut generation, &mut text, "Ben")));
    }
}
