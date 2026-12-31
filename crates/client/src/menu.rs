//! The expression menu (ADR 0117): the player avatar's radial menu, driven by the mouse or a stick (#158), or in VR
//! on a panel in the play space by a controller's ray (ADR 0130), writing the player island's parameters and drawn
//! into the [`Overlay`] that the extract step hands to the renderer. The client appends its own locomotion page (ADR
//! 0121): floor poses and flight, set on the [`Player`], and the comfort settings (ADR 0131). In VR the pointing
//! controller ticks when the pointer moves onto another sector and pulses on a press (ADR 0133); its ray and the hit
//! are drawn (ADR 0145). Pages after that one hold what concerns voices ([`voice`], ADR 0172), things ([`items`], ADR 0222) and, with a
//! network, safety ([`safety`], ADR 0246).

mod dressing;
mod items;
mod safety;
mod voice;

use std::f32::consts::TAU;
use std::sync::Arc;
use std::thread::JoinHandle;

use bevy_ecs::prelude::*;
use civbb_anim::defaults::POSE;
use civbb_core::math::{Pose, add, conj, cross, dot, length, mul, rotate, scale, sub, unit};
use civbb_format::expressions::{Control, ControlKind, Menu};
use civbb_format::math::{Mat4, Quat, Vec3};
use civbb_format::state::{EntryIndex, EntryKind};
use civbb_render::overlay::{NO_TEXTURE, Vertex};
use civbb_ui::draw::DrawList;
use civbb_ui::radial::{Hover, Pointer, Radial, Ring, Writes};
use civbb_ui::text::{Atlas, Text};
use civbb_xr::Pulse;

use crate::comfort::Comfort;
use crate::frame::Shows;
use crate::gamepad::{SMOOTH, SNAP, Turning};
use crate::hands::Headset;
use crate::island::Island;
use crate::mirror::Mirror;
use crate::nameplates::{Nameplates, Plate};
use crate::net::remote::RemotePlayer;
use crate::player::{FloorPose, Player, RESIZE, View, WorldRules};
use crate::safety::Safety;
use crate::talking::Talker;
use crate::toys::marks::Mark;
use crate::toys::{Picture, Toys};
use crate::vr::{CURLED, Haptics, Steer, Vr};

/// The VR panel's side in pixels: the size of the window the menu is laid out for (ADR 0130).
pub const PANEL: f32 = 1024.0;
/// The panel's width in the play space's metres.
pub const PANEL_WIDTH: f32 = 0.5;
/// How far in front of the head the panel opens, in metres.
pub const PANEL_DISTANCE: f32 = 0.45;
/// The pointing controller's tick when the pointer moves onto another sector or the centre (ADR 0133).
pub const HOVER_PULSE: Pulse = Pulse {
    seconds: 0.01,
    frequency: 0.0,
    amplitude: 0.25,
};
/// Its pulse when the trigger presses.
pub const PRESS_PULSE: Pulse = Pulse {
    seconds: 0.02,
    frequency: 0.0,
    amplitude: 0.6,
};

/// The menu's state and this frame's input.
#[derive(Resource, Default)]
pub struct ExpressionMenu {
    /// Open pages, held controls.
    pub radial: Radial,
    /// The mouse this frame; the viewer sets it, the system clears its presses after reading them.
    pub pointer: Pointer,
    /// A stick pointing instead of the mouse (a pad's right stick, later a controller's thumbstick): its
    /// deflection, x right and y up ([`Ring::stick`]); `None` points with [`ExpressionMenu::pointer`]'s position.
    pub stick: Option<[f32; 2]>,
    /// The window's size in pixels.
    pub screen: [f32; 2],
    /// Where the menu is in orbit view, so that it doesn't cover the avatar: left (-1), middle (0), right (1).
    side: i8,
    /// Open or close at the next frame (Tab, a pad's Start).
    pub toggle: bool,
    /// The start screen is shown, so the menu neither opens nor hears anything (ADR 0229).
    pub covered: bool,
    /// Whether the start screen's page on the instance was asked for; `None` without a start screen.
    pub instance: Option<bool>,
    /// Where the open menu is in VR; `None` on the desktop or while closed.
    panel: Option<Panel>,
    /// The pointing hand's trigger was down at the last frame.
    trigger: bool,
    /// The pointing hand (0 left, 1 right) and what it was last ticked for.
    hand: usize,
    felt: Option<Hover>,
    /// Labels; without fonts until [`ExpressionMenu::load_fonts`] is done.
    text: Option<Text>,
    fonts: Option<JoinHandle<Text>>,
    writes: Writes,
    voice: voice::Page,
    items: items::Page,
    /// The avatar's menu with the client's pages, and what it was built for: package id, floor poses, flight, VR, others.
    menu: Option<Menu>,
    built: Option<(u64, bool, bool, bool, bool)>,
    /// The island's parameters followed by the locomotion page's [`LOCOMOTION`] entries and the voice page's.
    params: Vec<f32>,
}

impl ExpressionMenu {
    /// Scans the system's fonts on a thread of its own (over a second, ADR 0116); labels show once it is done.
    pub fn load_fonts(&mut self) {
        self.fonts = Some(std::thread::spawn(Text::new));
    }

    /// Whether no scan is still running.
    pub(crate) fn fonts_loaded(&self) -> bool {
        self.fonts.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Moves the menu of the orbit view one place to the right (`by` 1) or left (-1).
    pub fn shift(&mut self, by: i8) {
        self.side = (self.side + by).clamp(-1, 1);
    }

    /// The avatar's menu with the client's pages, as last built.
    pub fn shown(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    /// What draws labels into the renderer's one atlas, once there is something.
    pub(crate) fn glyphs(&mut self) -> Option<&mut Text> {
        self.text.as_mut()
    }

    /// Where the open menu is in VR.
    pub fn panel(&self) -> Option<Panel> {
        self.panel
    }

    /// This frame's pointer from the headset (ADR 0130): the menu button opens the panel in front of the head or
    /// goes back, the right controller's ray (else the left's) points, its trigger presses. One-handed on `one` (ADR
    /// 0131), that hand's stick click is a menu button too, and that hand points. Returns the pointer and whether to
    /// open.
    fn headset(&mut self, poses: &civbb_xr::Poses, one: Option<usize>) -> (Pointer, bool) {
        let menu = poses.menu || one.is_some_and(|h| poses.clicks[h]);
        let open = menu && !self.radial.is_open();
        if open {
            self.panel = poses.head.as_ref().map(Panel::facing);
        }
        let hand = one.unwrap_or(usize::from(poses.aims[1].is_some()));
        self.hand = hand;
        let down = poses.fingers[hand].is_some_and(|f| f.trigger >= CURLED);
        let hit = (self.panel.zip(poses.aims[hand])).and_then(|(panel, aim)| panel.hit(&aim));
        let pointer = Pointer {
            pos: hit.unwrap_or(self.pointer.pos),
            press: down && !self.trigger,
            release: !down && self.trigger,
            back: menu && !open,
        };
        self.trigger = down;
        (pointer, open && self.panel.is_some())
    }
}

/// Where the VR menu's panel is (ADR 0130): a pose in the play space, its centre on the pose, facing +Z (the head it
/// opened for), +Y up; [`PANEL`] pixels across [`PANEL_WIDTH`] metres, origin top left as in a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel(pub Pose);

/// Metres per pixel of the panel.
const METRES: f32 = PANEL_WIDTH / PANEL;

fn position(p: &civbb_xr::xr::Posef) -> (Vec3, Quat) {
    let (o, q) = (p.position, p.orientation);
    ([o.x, o.y, o.z], [q.x, q.y, q.z, q.w])
}

impl Panel {
    /// [`PANEL_DISTANCE`] in front of `head` along its look, upright (no roll), facing it.
    pub fn facing(head: &civbb_xr::xr::Posef) -> Self {
        let (h, q) = position(head);
        let f = rotate(q, [0.0, 0.0, -1.0]);
        // A turn by `yaw` about +Y takes -Z to (-sin, 0, -cos); one by `pitch` about +X lifts it to (0, sin, -cos).
        let (yaw, pitch) = ((-f[0]).atan2(-f[2]), f[1].clamp(-1.0, 1.0).asin());
        let (y, x) = ((yaw / 2.0).sin_cos(), (pitch / 2.0).sin_cos());
        Panel(Pose {
            pos: add(h, scale(f, PANEL_DISTANCE)),
            rot: mul([0.0, y.0, 0.0, y.1], [x.0, 0.0, 0.0, x.1]),
            scale: 1.0,
        })
    }

    /// The point at `pixel` in the play space.
    pub fn point(&self, pixel: [f32; 2]) -> Vec3 {
        let half = PANEL / 2.0;
        self.0
            .point([(pixel[0] - half) * METRES, (half - pixel[1]) * METRES, 0.0])
    }

    /// A play-space point in the panel's pixels and its depth in pixels in front of the panel (towards the head).
    pub fn local(&self, p: Vec3) -> Vec3 {
        let [x, y, z] = scale(rotate(conj(self.0.rot), sub(p, self.0.pos)), 1.0 / METRES);
        [PANEL / 2.0 + x, PANEL / 2.0 - y, z]
    }

    /// The pointer's ray from `aim` (ADR 0145), seen from `head`: to its hit on the panel, else [`RAY_LENGTH`] long.
    pub fn ray(&self, aim: &civbb_xr::xr::Posef, head: &civbb_xr::xr::Posef) -> Ray {
        let (o, q) = position(aim);
        let hit = self.hit(aim);
        let to = hit.map_or_else(
            || self.local(add(o, rotate(q, [0.0, 0.0, -RAY_LENGTH]))),
            |[x, y]| [x, y, 0.0],
        );
        Ray {
            from: self.local(o),
            to,
            eye: self.local(position(head).0),
            hit: hit.is_some(),
        }
    }

    /// Where a ray from `aim` along its -Z meets the panel's front, in pixels; `None` pointing away or from behind.
    pub fn hit(&self, aim: &civbb_xr::xr::Posef) -> Option<[f32; 2]> {
        let (o, q) = position(aim);
        let (d, n) = (rotate(q, [0.0, 0.0, -1.0]), rotate(self.0.rot, [0.0, 0.0, 1.0]));
        let (towards, from) = (dot(d, n), dot(sub(o, self.0.pos), n));
        if towards >= -1e-6 || from <= 0.0 {
            return None;
        }
        let at = add(o, scale(d, -from / towards));
        let [x, y, _] = rotate(conj(self.0.rot), sub(at, self.0.pos));
        let half = PANEL / 2.0;
        Some([half + x / METRES, half - y / METRES])
    }

    /// Pixels to the world as a column-major matrix, the play space placed by `stage`.
    pub fn matrix(&self, stage: &Pose) -> Mat4 {
        let world = Pose {
            pos: stage.point(self.0.pos),
            rot: mul(stage.rot, self.0.rot),
            scale: stage.scale * self.0.scale,
        };
        let k = world.scale * METRES;
        let [x, y, z] = [[k, 0.0, 0.0], [0.0, -k, 0.0], [0.0, 0.0, k]].map(|a| rotate(world.rot, a));
        let o = world.point([-PANEL / 2.0 * METRES, PANEL / 2.0 * METRES, 0.0]);
        [
            x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, z[0], z[1], z[2], 0.0, o[0], o[1], o[2], 1.0,
        ]
    }
}

/// How far the pointer's ray reaches when it misses the panel, in the play space's metres; it fades out over it.
pub const RAY_LENGTH: f32 = 1.0;
/// The ray's width and the hit dot's radius, in panel pixels (2.5 and 5 mm); the dot has a dark rim of [`RIM`].
const RAY_WIDTH: f32 = 5.0;
const DOT: f32 = 10.0;
const RIM: f32 = 3.0;

/// The VR menu's pointer (ADR 0145), in the panel's pixels and depth ([`Panel::local`]): a ray from the pointing
/// controller and, where it hits the panel, a dot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    /// The controller's aim.
    pub from: Vec3,
    /// The hit on the panel (depth 0), else the ray's far end.
    pub to: Vec3,
    /// The head, which the ray's flat strip faces.
    pub eye: Vec3,
    /// Whether it meets the panel.
    pub hit: bool,
}

impl Ray {
    /// Appends the ray as a strip facing the eye, solid to a hit or fading out on a miss, then the hit's dot, all in
    /// the panel's matrices (space 0).
    pub fn draw(&self, out: &mut Vec<Vertex>) {
        let v = |p: Vec3, color: [f32; 4]| Vertex {
            pos: [p[0], p[1]],
            uv: [0.0; 2],
            color,
            texture: NO_TEXTURE,
            space: 0,
            depth: p[2],
            level: 0.0,
        };
        let (a, b) = (self.from, self.to);
        if let Some(side) = unit(cross(sub(b, a), sub(scale(add(a, b), 0.5), self.eye))) {
            let side = scale(side, RAY_WIDTH / 2.0);
            let (start, end) = ([1.0, 1.0, 1.0, 0.8], [1.0, 1.0, 1.0, if self.hit { 0.8 } else { 0.0 }]);
            let [a0, a1, b0, b1] = [add(a, side), sub(a, side), add(b, side), sub(b, side)];
            let (a0, a1, b0, b1) = (v(a0, start), v(a1, start), v(b0, end), v(b1, end));
            out.extend([a0, b0, b1, a0, b1, a1]);
        }
        if self.hit {
            const STEPS: usize = 16;
            let at = |r: f32, i: usize, color| {
                let (s, c) = (TAU * i as f32 / STEPS as f32).sin_cos();
                v([self.to[0] + r * c, self.to[1] + r * s, 0.0], color)
            };
            for (r, color) in [(DOT + RIM, [0.0, 0.0, 0.0, 0.6]), (DOT, [1.0; 4])] {
                for i in 0..STEPS {
                    out.extend([v(self.to, color), at(r, i, color), at(r, i + 1, color)]);
                }
            }
        }
    }
}

/// What the overlay pass draws, copied into the snapshot by the extract step.
#[derive(Resource, Clone, Debug, Default)]
pub struct Overlay {
    /// Triangles in window pixels.
    pub list: DrawList,
    /// The glyph atlas the labels sample.
    pub atlas: Option<Arc<Atlas>>,
    /// The island (by key) whose package's textures [`civbb_ui::draw::Texture::Icon`] indexes.
    pub icons: Option<u64>,
    /// Where the list's pixels are in VR; `None`: in window pixels.
    pub panel: Option<Panel>,
    /// How far the comfort vignette is closed, 0 to 1 (ADR 0131); drawn before the list, in front of the eyes.
    pub vignette: f32,
    /// The VR pointer, drawn on the panel after the list; `None` without a panel or a pointing controller.
    pub ray: Option<Ray>,
    /// Whether the microphone is on, shown in a corner of the view ([`crate::microphone`]); `None`: not shown.
    pub microphone: Option<bool>,
    /// Whether a moderator has the player muted for everybody: the icon says that instead.
    pub silenced: bool,
    /// The names over the other players ([`crate::nameplates`]).
    pub plates: Vec<Plate>,
    /// That the world's scripts do not run, drawn over names and marks.
    pub note: Option<Plate>,
    /// The board of things to do ([`crate::quests`]).
    pub quests: Option<Plate>,
    /// The marks above the heads of those who talk ([`crate::talking`]).
    pub talkers: Vec<Talker>,
    /// The marks on things ([`crate::toys::marks`]).
    pub marks: Vec<Mark>,
    /// The ring around what can be pressed and is meant ([`crate::press`]).
    pub presses: Vec<Mark>,
    /// An item's image over the view (ADR 0257), drawn under all of the above.
    pub image: Option<Picture>,
}

/// The menu system of [`civbb_core::schedule::Step::PosesIn`]: opens, closes and drives the player avatar's menu
/// from the window's input, or the headset's where there is one, applies its writes to the player's island (or the
/// player's settings) before it steps, and draws it into the [`Overlay`].
pub(crate) fn menu_system(
    mut menu: ResMut<ExpressionMenu>,
    (mut player, mut comfort, haptics): (ResMut<Player>, ResMut<Comfort>, Option<ResMut<Haptics>>),
    (rules, headset, mut vr): (Res<WorldRules>, Headset, Option<ResMut<Vr>>),
    mut q: Query<(&Shows, &mut Island, Option<&RemotePlayer>)>,
    mut controls: voice::Controls,
    (mut overlay, mut toys): (ResMut<Overlay>, Option<ResMut<Toys>>),
    (mut mirror, mut plates): (Option<ResMut<Mirror>>, Option<ResMut<Nameplates>>),
) {
    let m = &mut *menu;
    let headset = headset.felt();
    if m.fonts.as_ref().is_some_and(JoinHandle::is_finished) {
        m.text = m.fonts.take().and_then(|f| f.join().ok());
    }
    overlay.list.clear();
    overlay.ray = None;
    let mut pointer = m.pointer;
    m.pointer = Pointer {
        pos: pointer.pos,
        ..Default::default()
    };
    let orbit = player.view == View::Orbit && headset.is_none();
    let side = if orbit { m.side } else { 0 };
    if let Some(s) = m.stick {
        pointer.pos = Ring::beside(m.screen, side).stick(s);
    }
    let mut toggle = std::mem::take(&mut m.toggle) && !m.covered;
    let mut screen = m.screen;
    if let Some(h) = headset.as_ref().filter(|_| !m.covered) {
        (pointer, toggle) = m.headset(&h.0, vr.as_ref().and_then(|v| v.one_handed));
        (m.pointer.pos, screen) = (pointer.pos, [PANEL; 2]);
    }
    if toggle && !m.radial.is_open() {
        let own = player
            .island
            .and_then(|e| q.get(e).ok()?.1.head())
            .unwrap_or(player.pos);
        let away = |i: &Island| length(sub(i.head().unwrap_or(i.origin.pos), own));
        let others: Vec<_> = (q.iter())
            .filter_map(|(_, i, remote)| Some((remote?.player, away(i))))
            .collect();
        m.items.open(controls.net.as_deref(), &others);
        // Who is unseen has no island, and is still found on the voice page.
        let unseen = (controls.net.iter().zip(controls.safety.iter()))
            .flat_map(|(net, safety)| net.players.iter().filter(|&(&p, _)| safety.unseen(p)))
            .filter(|&(p, _)| others.iter().all(|(o, _)| o != p))
            .filter_map(|(&p, r)| Some((p, length(sub(r.buffer.newest()?.root_metres(), own)))));
        m.voice.open(&controls, others.iter().copied().chain(unseen));
    }
    let Some((e, (shows, mut island, _))) = player.island.and_then(|e| Some((e, q.get_mut(e).ok()?))) else {
        return;
    };
    // The locomotion page's entries come after the island's own.
    let first = island.params().len() as EntryIndex;
    let poses = island.model().controller().and_then(|c| c.state.find(POSE)).is_some();
    let safe = controls.net.is_some() && controls.safety.is_some();
    let built = Some((shows.0.id, poses, rules.flight, vr.is_some(), safe));
    if m.built != built {
        m.voice.release();
    }
    let names = controls.names.as_deref();
    let changed = m.items.refresh(toys.as_deref(), controls.net.as_deref(), names);
    if m.voice.refresh(&mut controls) || changed || m.built != built {
        let own = (shows.0.avatar.avatar()).and_then(|r| r.expressions.as_ref());
        let mut root = with_locomotion(
            own.map(|x| &x.menu),
            first,
            poses,
            rules.flight,
            vr.is_some(),
            mirror.is_some(),
        );
        root.controls
            .extend(m.voice.build(first + LOCOMOTION as EntryIndex, &controls));
        let (net, names) = (controls.net.as_deref(), controls.names.as_deref());
        let entries = (first + ITEMS, first + EFFECTS);
        let items = (m.items).build(entries, toys.as_deref(), net, names);
        root.controls.extend(items);
        if m.instance.is_some() {
            root.controls
                .push(control("Instance", ControlKind::Button, Some(first + 5), 5.0));
        }
        if safe {
            root.controls.push(safety::build(first + SAFETY));
        }
        (m.menu, m.built) = (Some(root), built);
    }
    let Some(page) = &m.menu else {
        m.radial = Radial::default();
        return;
    };
    let mut vr = vr.as_deref_mut();
    let safety = controls.safety.as_deref();
    let named = plates.as_ref().is_some_and(|p| p.on);
    fill(
        &mut m.params,
        &island,
        &player,
        &comfort,
        vr.as_deref(),
        (safety, named),
        toys.as_deref(),
    );
    items::fill(&mut m.params, toys.as_deref(), controls.net.as_deref());
    m.voice.fill(&mut m.params, &controls);
    m.writes.clear();
    if toggle {
        m.radial.toggle(page, &mut m.writes);
    }
    let open = m.radial.is_open();
    m.radial.side = side;
    m.radial.update(page, &m.params, &pointer, screen, &mut m.writes);
    if let Some(mut haptics) = haptics.filter(|_| headset.is_some()) {
        let hover = m.radial.hover();
        if open && pointer.press {
            haptics.pulse(m.hand, PRESS_PULSE);
        } else if hover.is_some() && hover != m.felt {
            haptics.pulse(m.hand, HOVER_PULSE);
        }
        m.felt = hover;
    }
    if !m.radial.is_open() {
        m.panel = None;
        m.voice.close();
        m.items.close();
    }
    for &(p, v) in &m.writes {
        match p.checked_sub(first) {
            None => island.set_param(p, v),
            Some(0) => {
                player.floor_pose = match v as u8 {
                    1 => Some(FloorPose::Sitting),
                    2 => Some(FloorPose::Lying),
                    _ => None,
                }
            }
            Some(1) => player.flying = v != 0.0,
            Some(2) => comfort.vignette = v,
            Some(3) => vr.iter_mut().for_each(|vr| vr.seated = v != 0.0),
            Some(4) => vr.iter_mut().for_each(|vr| vr.one_handed = (v as usize).checked_sub(1)),
            // Sizes (ADR 0144): the avatar's eye height as the desktop's keys change it, the user's standing eye
            // height from the head now.
            Some(5) => match v as u8 {
                1 => controls.input.resize = Some(RESIZE),
                2 => controls.input.resize = Some(1.0 / RESIZE),
                3 => {
                    let head = headset.as_ref().and_then(|h| h.0.head);
                    vr.iter_mut()
                        .for_each(|vr| vr.height = head.map(|p| p.position.y).or(vr.height));
                }
                4 => mirror.iter_mut().for_each(|m| m.toggle()),
                // Back to how the avatar is made: all that the menu could have changed (ADR 0235), and its size (ADR 0315).
                6 => {
                    player.eye_height = None;
                    for (e, i) in shows.0.avatar.state.entries.iter().zip(0..) {
                        if e.external && e.kind != EntryKind::Trigger {
                            island.set_param(i, e.default);
                        }
                    }
                }
                5 => {
                    m.instance = Some(true);
                    (m.radial, m.panel) = (Radial::default(), None);
                }
                _ => {}
            },
            Some(6) => {
                let turning = if v != 0.0 {
                    Turning::Snap(SNAP)
                } else {
                    Turning::Smooth(SMOOTH)
                };
                *vr.as_deref_mut().map_or(&mut player.turning, |vr| &mut vr.pad.turning) = turning;
            }
            Some(7) => {
                let steer = if v != 0.0 { Steer::Hand } else { Steer::Head };
                vr.iter_mut().for_each(|vr| vr.steer = steer);
            }
            Some(SAFETY) => controls.safety.iter_mut().for_each(|s| s.friends_only = v != 0.0),
            Some(TOUCH) => controls.safety.iter_mut().for_each(|s| safety::touch(s, v)),
            Some(NAMES) => plates.iter_mut().for_each(|p| p.on = v != 0.0),
            Some(SPACE) => controls.safety.iter_mut().for_each(|s| safety::space(s, v)),
            Some(FRIENDS_TOO) => controls.safety.iter_mut().for_each(|s| s.friends_too = v != 0.0),
            Some(EFFECTS) => toys.iter_mut().for_each(|toys| toys.set_effect_strength(v)),
            Some(ITEMS) => {
                let net = controls.net.as_deref();
                toys.iter_mut().for_each(|toys| m.items.apply(v, toys, net));
            }
            Some(p) if (p as usize) < LOCOMOTION => {
                let (i, net) = ((p - ITEMS - 1) as usize, controls.net.as_deref());
                toys.iter_mut().for_each(|toys| items::dial(i, v, toys, net));
            }
            Some(p) => m.voice.apply(p - LOCOMOTION as EntryIndex, v, &mut controls),
        }
    }
    let text = m.text.get_or_insert_with(Text::without_fonts);
    text.begin();
    let safety = controls.safety.as_deref();
    let named = plates.as_ref().is_some_and(|p| p.on);
    fill(
        &mut m.params,
        &island,
        &player,
        &comfort,
        vr.as_deref(),
        (safety, named),
        toys.as_deref(),
    );
    items::fill(&mut m.params, toys.as_deref(), controls.net.as_deref());
    m.voice.fill(&mut m.params, &controls);
    m.radial.draw(page, &m.params, text, &mut overlay.list, screen);
    overlay.atlas = Some(Arc::clone(text.atlas()));
    overlay.icons = Some(e.to_bits());
    overlay.panel = m.panel;
    overlay.ray = (m.panel.zip(headset.as_ref()))
        .and_then(|(panel, h)| Some(panel.ray(h.0.aims[m.hand].as_ref()?, h.0.head.as_ref()?)));
}

/// Entries after the island's own: the locomotion page's floor pose, flight, vignette, seated, one-handed, buttons (sizes,
/// mirror, instance, resetting the avatar), snap turning and steering by hand, then the safety page's five,
/// the strength of items' effects, [`ITEMS`] and what belongs to that.
pub const LOCOMOTION: usize = 15 + items::SITS;
/// Of them, the safety page's: "Friends only", who touches, whether names are shown, the personal space's distance and
/// whether it is for friends too.
const SAFETY: EntryIndex = 8;
const TOUCH: EntryIndex = 9;
const NAMES: EntryIndex = 10;
const SPACE: EntryIndex = 11;
const FRIENDS_TOO: EntryIndex = 12;
/// The dial of the items page's effects.
const EFFECTS: EntryIndex = 13;
/// The items page's; those after it are its dials.
const ITEMS: EntryIndex = 14;

/// The parameters the menu reads: the island's, then [`LOCOMOTION`] entries.
fn fill(
    params: &mut Vec<f32>,
    island: &Island,
    player: &Player,
    comfort: &Comfort,
    vr: Option<&Vr>,
    (safety, named): (Option<&Safety>, bool),
    toys: Option<&Toys>,
) {
    params.clear();
    params.extend_from_slice(island.params());
    let flag = |b: bool| f32::from(u8::from(b));
    params.extend([
        FloorPose::value(player.floor_pose),
        flag(player.flying),
        comfort.vignette,
        flag(vr.is_some_and(|v| v.seated)),
        vr.and_then(|v| v.one_handed).map_or(0.0, |h| h as f32 + 1.0),
        0.0,
        flag(matches!(vr.map_or(player.turning, |v| v.pad.turning), Turning::Snap(_))),
        flag(vr.is_some_and(|v| v.steer == Steer::Hand)),
    ]);
    params.extend(safety::values(safety, named));
    params.extend([toys.map_or(0.0, Toys::effect_strength), 0.0]);
}

/// A control without an icon.
fn control(name: &str, kind: ControlKind, parameter: Option<EntryIndex>, value: f32) -> Control {
    Control {
        name: name.into(),
        icon: None,
        kind,
        parameter,
        value,
        sub_parameters: Vec::new(),
    }
}

/// The avatar's root menu (`own`) with a locomotion page appended: stand, sit and lie on entry `first` (values 0, 1,
/// 2 as [`FloorPose::value`]) when the avatar has [`POSE`], fly on `first + 1` where the world allows it (ADR 0121),
/// the vignette's strength as a dial on `first + 2`, and in VR seated mode on `first + 3` and one-handed mode on
/// `first + 4` (1 left, 2 right; ADR 0131), and buttons on `first + 5` making the avatar bigger (1) or smaller (2) and
/// taking the head's height as the user's standing eye height (3; ADR 0144). In a world with a mirror, which it has from
/// the start or never, a button on the same entry switches that (4; ADR 0174). In VR a page for the sticks has snap turning on
/// `first + 6` and steering by the hand on `first + 7` (ADR 0230); without VR, snap turning is on the page itself. Last
/// comes a page whose one button on `first + 5` resets the avatar's parameters and size (6; ADRs 0235, 0315).
fn with_locomotion(own: Option<&Menu>, first: EntryIndex, poses: bool, flight: bool, vr: bool, mirror: bool) -> Menu {
    let mut page = Vec::new();
    if poses {
        page.push(control("Stand", ControlKind::Button, Some(first), 0.0));
        page.push(control("Sit", ControlKind::Toggle, Some(first), 1.0));
        page.push(control("Lie down", ControlKind::Toggle, Some(first), 2.0));
    }
    if flight {
        page.push(control("Fly", ControlKind::Toggle, Some(first + 1), 1.0));
    }
    page.push(Control {
        sub_parameters: vec![Some(first + 2)],
        ..control("Vignette", ControlKind::RadialPuppet, None, 0.0)
    });
    if mirror {
        page.push(control("Mirror", ControlKind::Button, Some(first + 5), 4.0));
    }
    if vr {
        page.push(control("Seated", ControlKind::Toggle, Some(first + 3), 1.0));
        page.push(control("Left hand only", ControlKind::Toggle, Some(first + 4), 1.0));
        page.push(control("Right hand only", ControlKind::Toggle, Some(first + 4), 2.0));
        page.push(control("Bigger", ControlKind::Button, Some(first + 5), 1.0));
        page.push(control("Smaller", ControlKind::Button, Some(first + 5), 2.0));
        page.push(control("My height", ControlKind::Button, Some(first + 5), 3.0));
        let sticks = vec![
            control("Snap turning", ControlKind::Toggle, Some(first + 6), 1.0),
            control("Steer by hand", ControlKind::Toggle, Some(first + 7), 1.0),
        ];
        let sticks = ControlKind::SubMenu(Menu { controls: sticks });
        page.push(control("Sticks", sticks, None, 0.0));
    } else {
        page.push(control("Snap turning", ControlKind::Toggle, Some(first + 6), 1.0));
    }
    // Behind a second button, so that one press does not undo everything.
    let reset = vec![control("Yes, reset", ControlKind::Button, Some(first + 5), 6.0)];
    let reset = ControlKind::SubMenu(Menu { controls: reset });
    page.push(control("Reset avatar", reset, None, 0.0));
    let mut menu = own.cloned().unwrap_or_default();
    let page = ControlKind::SubMenu(Menu { controls: page });
    menu.controls.push(control("Locomotion", page, None, 0.0));
    menu
}
