//! The expression menu (ADR 0117): the player avatar's radial menu, driven by the mouse or a stick (#158), or in VR
//! on a panel in the play space by a controller's ray (ADR 0130), writing the player island's parameters and drawn
//! into the [`Overlay`] that the extract step hands to the renderer. The client appends its own locomotion page (ADR
//! 0121): floor poses and flight, set on the [`Player`], and the comfort settings (ADR 0131). In VR the pointing
//! controller ticks when the pointer moves onto another sector and pulses on a press (ADR 0133).

use std::sync::Arc;
use std::thread::JoinHandle;

use bevy_ecs::prelude::*;
use civbb_anim::defaults::POSE;
use civbb_core::math::{Pose, add, conj, dot, mul, rotate, scale, sub};
use civbb_format::expressions::{Control, ControlKind, Menu};
use civbb_format::math::{Mat4, Quat, Vec3};
use civbb_format::state::EntryIndex;
use civbb_ui::draw::DrawList;
use civbb_ui::radial::{Hover, Pointer, Radial, Ring, Writes};
use civbb_ui::text::{Atlas, Text};
use civbb_xr::Pulse;

use crate::comfort::Comfort;
use crate::frame::Shows;
use crate::island::Island;
use crate::player::{FloorPose, Player, RESIZE, WorldRules};
use crate::vr::{CURLED, Haptics, HeadsetPoses, Vr};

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
    /// Open or close at the next frame (Tab, a pad's Start).
    pub toggle: bool,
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
    /// The avatar's menu with the locomotion page, and what it was built for: package id, floor poses, flight, VR.
    menu: Option<Menu>,
    built: Option<(u64, bool, bool, bool)>,
    /// The island's parameters followed by the locomotion page's [`LOCOMOTION`] entries.
    params: Vec<f32>,
}

impl ExpressionMenu {
    /// Scans the system's fonts on a thread of its own (over a second, ADR 0116); labels show once it is done.
    pub fn load_fonts(&mut self) {
        self.fonts = Some(std::thread::spawn(Text::new));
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
}

/// The menu system of [`civbb_core::schedule::Step::PosesIn`]: opens, closes and drives the player avatar's menu
/// from the window's input, or the headset's where there is one, applies its writes to the player's island (or the
/// player's settings) before it steps, and draws it into the [`Overlay`].
pub(crate) fn menu_system(
    mut menu: ResMut<ExpressionMenu>,
    (mut player, mut comfort, haptics): (ResMut<Player>, ResMut<Comfort>, Option<ResMut<Haptics>>),
    (rules, headset, mut vr): (Res<WorldRules>, Option<Res<HeadsetPoses>>, Option<ResMut<Vr>>),
    mut q: Query<(&Shows, &mut Island)>,
    mut overlay: ResMut<Overlay>,
) {
    let m = &mut *menu;
    if m.fonts.as_ref().is_some_and(JoinHandle::is_finished) {
        m.text = m.fonts.take().and_then(|f| f.join().ok());
    }
    overlay.list.clear();
    let mut pointer = m.pointer;
    m.pointer = Pointer {
        pos: pointer.pos,
        ..Default::default()
    };
    if let Some(s) = m.stick {
        pointer.pos = Ring::new(m.screen).stick(s);
    }
    let mut toggle = std::mem::take(&mut m.toggle);
    let mut screen = m.screen;
    if let Some(h) = &headset {
        (pointer, toggle) = m.headset(&h.0, vr.as_ref().and_then(|v| v.one_handed));
        (m.pointer.pos, screen) = (pointer.pos, [PANEL; 2]);
    }
    let Some((e, (shows, mut island))) = player.island.and_then(|e| Some((e, q.get_mut(e).ok()?))) else {
        return;
    };
    // The locomotion page's entries come after the island's own.
    let first = island.params().len() as EntryIndex;
    let poses = island.model().controller().and_then(|c| c.state.find(POSE)).is_some();
    let built = Some((shows.0.id, poses, rules.flight, vr.is_some()));
    if m.built != built {
        let own = (shows.0.avatar.avatar()).and_then(|r| r.expressions.as_ref());
        let page = with_locomotion(own.map(|x| &x.menu), first, poses, rules.flight, vr.is_some());
        (m.menu, m.built) = (Some(page), built);
    }
    let Some(page) = &m.menu else {
        m.radial = Radial::default();
        return;
    };
    let mut vr = vr.as_deref_mut();
    fill(&mut m.params, &island, &player, &comfort, vr.as_deref());
    m.writes.clear();
    if toggle {
        m.radial.toggle(page, &mut m.writes);
    }
    let open = m.radial.is_open();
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
            Some(_) => match v as u8 {
                1 | 2 => {
                    let own = shows.0.avatar.avatar().map_or(0.0, |a| a.viewpoint[1]);
                    player.rescale(Some(if v == 1.0 { RESIZE } else { 1.0 / RESIZE }), own);
                }
                3 => {
                    let head = headset.as_ref().and_then(|h| h.0.head);
                    vr.iter_mut()
                        .for_each(|vr| vr.height = head.map(|p| p.position.y).or(vr.height));
                }
                _ => {}
            },
        }
    }
    let text = m.text.get_or_insert_with(Text::without_fonts);
    text.begin();
    fill(&mut m.params, &island, &player, &comfort, vr.as_deref());
    m.radial.draw(page, &m.params, text, &mut overlay.list, screen);
    overlay.atlas = Some(Arc::clone(text.atlas()));
    overlay.icons = Some(e.to_bits());
    overlay.panel = m.panel;
}

/// Entries of the locomotion page after the island's own: floor pose, flight, vignette, seated, one-handed, sizes.
pub const LOCOMOTION: usize = 6;

/// The parameters the menu reads: the island's, then the locomotion page's [`LOCOMOTION`] entries.
fn fill(params: &mut Vec<f32>, island: &Island, player: &Player, comfort: &Comfort, vr: Option<&Vr>) {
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
    ]);
}

/// The avatar's root menu (`own`) with a locomotion page appended: stand, sit and lie on entry `first` (values 0, 1,
/// 2 as [`FloorPose::value`]) when the avatar has [`POSE`], fly on `first + 1` where the world allows it (ADR 0121),
/// the vignette's strength as a dial on `first + 2`, and in VR seated mode on `first + 3` and one-handed mode on
/// `first + 4` (1 left, 2 right; ADR 0131), and buttons on `first + 5` making the avatar bigger (1) or smaller (2) and
/// taking the head's height as the user's standing eye height (3; ADR 0144).
fn with_locomotion(own: Option<&Menu>, first: EntryIndex, poses: bool, flight: bool, vr: bool) -> Menu {
    let control = |name: &str, kind, parameter, value| Control {
        name: name.into(),
        icon: None,
        kind,
        parameter,
        value,
        sub_parameters: Vec::new(),
    };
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
    if vr {
        page.push(control("Seated", ControlKind::Toggle, Some(first + 3), 1.0));
        page.push(control("Left hand only", ControlKind::Toggle, Some(first + 4), 1.0));
        page.push(control("Right hand only", ControlKind::Toggle, Some(first + 4), 2.0));
        page.push(control("Bigger", ControlKind::Button, Some(first + 5), 1.0));
        page.push(control("Smaller", ControlKind::Button, Some(first + 5), 2.0));
        page.push(control("My height", ControlKind::Button, Some(first + 5), 3.0));
    }
    let mut menu = own.cloned().unwrap_or_default();
    let page = ControlKind::SubMenu(Menu { controls: page });
    menu.controls.push(control("Locomotion", page, None, 0.0));
    menu
}
