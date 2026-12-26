//! The viewer with the start screen in front (ADR 0229): it changes the world for the one of the instance that the player goes into,
//! keeping window and renderer, and gives keyboard and mouse to the screen while that shows.

use civbb_render::Result;
use civbb_ui::form::Key as Edit;
use winit::event::{ElementState, KeyEvent, Modifiers, MouseButton, WindowEvent};
use winit::keyboard::{Key, NamedKey};

use super::{Config, Summary, Viewer};
use crate::frame::Runtime;
use crate::menu::ExpressionMenu;
use crate::net::Status;
use crate::player::WorldRules;
use crate::settings::Kept;
use crate::start::screen::{Screen, Way};
use crate::vr::Vr;
use crate::xr::{self, Pacing};

/// The window's title, before what the network has to say.
pub(super) const TITLE: &str = "CIVBB";

/// Opens the window with the start screen `screen` and runs until it closes.
pub fn run(screen: Screen) -> std::result::Result<Summary, String> {
    super::show(Viewer::starting(screen))
}

/// [`run`] in the headset.
pub fn run_xr(mut screen: Screen) -> std::result::Result<(Summary, Pacing), String> {
    let cfg = screen.nowhere();
    xr::show(headset(&cfg), || Viewer::starting(screen))
}

/// [`run`] without a window, as [`super::run_watched`], for as long as `watch` returns `true`.
pub fn run_watched(
    screen: Screen,
    size: [u32; 2],
    watch: impl FnMut(&mut Runtime) -> bool,
) -> Result<(Summary, String)> {
    super::watched(Viewer::starting(screen), u32::MAX, size, watch)
}

/// The VR player as `cfg` has it.
fn headset(cfg: &Config) -> Vr {
    let mut vr = Vr::new(cfg.turning, cfg.steer);
    (vr.seated, vr.one_handed) = (cfg.seated, cfg.one_handed);
    vr
}

impl Viewer {
    fn starting(mut screen: Screen) -> Viewer {
        let mut cfg = screen.nowhere();
        cfg.kept = screen.kept.take();
        let mut viewer = Viewer::new(cfg);
        viewer.runtime.add_start(screen);
        viewer
    }

    /// Between frames: goes where the start screen says, if it does. What the player leaves is gone with its world, the connection too.
    pub(super) fn turn(&mut self) {
        let screen = self.runtime.world.get_resource_mut::<Screen>();
        let Some(way) = screen.and_then(|mut s| s.way.take()) else {
            return;
        };
        self.capture(false);
        let mut screen = (self.runtime.world.remove_resource::<Screen>()).expect("it was there above");
        screen.kept = (self.runtime.world.remove_resource::<Kept>()).map(Kept::moved);
        let (mut cfg, link) = match way {
            Way::In(ready) => {
                let (cfg, link) = screen.instance(*ready);
                (cfg, Some(link))
            }
            Way::Out => (screen.nowhere(), None),
        };
        if let Some(Err(e)) = &link {
            screen.start.connected(&Status::Ended(e.to_string()));
        }
        cfg.kept = screen.kept.take();
        let vr = (self.runtime.world.contains_resource::<Vr>()).then(|| headset(&cfg));
        let mut next = Viewer::linked(cfg, link);
        // Nodes take flying for cheating unless their host allows it, and nothing says whether.
        next.runtime.world.resource_mut::<WorldRules>().flight = false;
        next.runtime.add_start(screen);
        if let Some(vr) = vr {
            next.add_headset(vr);
        }
        (next.render, next.window) = (self.render.take(), self.window.take());
        (next.free, next.cursor) = (self.free.take(), self.cursor);
        next.device = std::mem::take(&mut self.device);
        *self = next;
    }

    /// Gives `event` to the start screen; whether it was for that alone.
    pub(super) fn start_takes(&mut self, event: &WindowEvent) -> bool {
        let world = &mut self.runtime.world;
        let menu = world.resource::<ExpressionMenu>().radial.is_open();
        let Some(mut screen) = world.get_resource_mut::<Screen>() else {
            return false;
        };
        if let WindowEvent::ModifiersChanged(now) = event {
            screen.control = control(now);
        }
        let shows = screen.start.shows();
        match event {
            WindowEvent::KeyboardInput { event, .. } if shows => {
                if event.state == ElementState::Pressed {
                    typed(&mut screen, event);
                }
                true
            }
            // Escape is the menu's first.
            WindowEvent::KeyboardInput { event, .. } if !menu => {
                let escape = event.logical_key == Key::Named(NamedKey::Escape);
                let asked = escape && event.state == ElementState::Pressed && !event.repeat;
                if asked {
                    screen.start.open(true);
                }
                asked
            }
            WindowEvent::MouseInput { state, button, .. } if shows => {
                screen.press |= *button == MouseButton::Left && *state == ElementState::Pressed;
                true
            }
            WindowEvent::MouseWheel { .. } => shows,
            _ => false,
        }
    }
}

/// Whether the control key is down, and not as a part of AltGr, with which people write.
fn control(now: &Modifiers) -> bool {
    now.state().control_key() && !now.state().alt_key()
}

/// Does what a pressed key does on the start screen.
fn typed(screen: &mut Screen, event: &KeyEvent) {
    let start = &mut screen.start;
    match &event.logical_key {
        Key::Named(NamedKey::Enter) if !event.repeat => start.enter(),
        Key::Named(NamedKey::Tab) => start.next_field(),
        Key::Named(NamedKey::Escape) if !event.repeat => start.escape(),
        Key::Named(NamedKey::Backspace) => start.key(Edit::Backspace),
        Key::Named(NamedKey::Delete) => start.key(Edit::Delete),
        Key::Named(NamedKey::ArrowLeft) => start.key(Edit::Left),
        Key::Named(NamedKey::ArrowRight) => start.key(Edit::Right),
        Key::Named(NamedKey::Home) => start.key(Edit::Home),
        Key::Named(NamedKey::End) => start.key(Edit::End),
        Key::Character(c) if screen.control => {
            if c.eq_ignore_ascii_case("v") {
                screen.paste();
            }
        }
        _ => {
            if let Some(text) = &event.text {
                start.write(text);
            }
        }
    }
}
