//! The viewer with the start screen in front (ADR 0229): it changes the world for the one of the instance that the player goes into,
//! keeping window and renderer, and gives keyboard and mouse to the screen while that shows.

use std::sync::Arc;
use std::time::Duration;

use civbb_core::math::Pose;
use civbb_render::Result;
use civbb_ui::form::Key as Edit;
use winit::event::{ElementState, KeyEvent, Modifiers, MouseButton, WindowEvent};
use winit::keyboard::{Key, NamedKey};

use super::{Config, Summary, Viewer};
use crate::frame::Runtime;
use crate::menu::ExpressionMenu;
use crate::net::{Network, Status};
use crate::package::{self, Handle};
use crate::player::{Player, WorldRules};
use crate::settings::Kept;
use crate::start::screen::{Screen, Way, Wear};
use crate::vr::Vr;
use crate::xr::{self, Pacing};

/// For so long a player waits without a body for the avatar chosen, then in the plain one.
const BARE: Duration = Duration::from_secs(10);

/// The window's title, before what the network has to say.
pub(super) const TITLE: &str = "CIVBB";

/// Opens the window with the start screen `screen` and runs until it closes.
pub fn run(screen: Screen) -> std::result::Result<Summary, String> {
    super::show(Viewer::starting(screen))
}

/// [`run`] in the headset.
pub fn run_xr(mut screen: Screen) -> std::result::Result<(Summary, Pacing), String> {
    let cfg = screen.nowhere();
    xr::show(headset(&cfg), None, None, || Viewer::starting(screen))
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
    pub(super) fn starting(mut screen: Screen) -> Viewer {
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
        let mut next = Viewer::linked(cfg, link, None);
        // The grid of an instance is the player alone, whose avatar [`Viewer::dress`] puts there.
        next.slots = next.copies;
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

    /// Puts on what the player wishes to wear, once it is here; the library that shows the others' avatars loads it.
    pub(super) fn dress(&mut self) {
        let world = &mut self.runtime.world;
        let Some(wear) = world.get_resource::<Screen>().and_then(|s| s.wear) else {
            return;
        };
        let bare = world.resource::<Player>().island.is_none();
        // Behind the start screen there is none.
        let Some(library) = self.runtime.library_mut() else {
            return;
        };
        let (mut found, mut lost) = (None, None);
        if let Some(id) = wear.what {
            library.wished = Some(id);
            found = library.get(id);
            if found.is_none() {
                lost = library.lost(id).map(|why| (id, why));
            }
        }
        let mut screen = self.runtime.world.resource_mut::<Screen>();
        let package = match found {
            Some(package) => {
                // The library doesn't, and until it is done the eye stays where it is.
                package::measure(&package);
                screen.wear = None;
                package
            }
            None => {
                if let Some((id, why)) = lost {
                    screen.start.undressed(id, &why);
                    screen.wear = bare.then(|| Wear::new(None));
                    return;
                }
                let plain = wear.what.is_none();
                // Nobody stays without a body for long.
                if !plain && !(bare && wear.since.elapsed() > BARE) {
                    return;
                }
                let Some(loaded) = screen.plain() else {
                    return;
                };
                if plain {
                    screen.wear = None;
                }
                match loaded {
                    Ok(package) => package,
                    Err(e) => {
                        screen.wear = None;
                        self.error.get_or_insert(e);
                        return;
                    }
                }
            }
        };
        self.put_on(package);
    }

    /// Makes `package` the player's avatar, where the player stands.
    fn put_on(&mut self, package: Handle) {
        let player = self.runtime.world.resource::<Player>();
        let Some(old) = player.island else {
            return self.show(package);
        };
        if self.shown.first().is_some_and(|worn| Arc::ptr_eq(worn, &package)) {
            return;
        }
        let origin = Pose {
            pos: player.pos,
            rot: player.rotation(),
            scale: player.scale,
        };
        let island = self.runtime.spawn_package(&package, 0, true, origin);
        self.runtime.world.resource_mut::<Player>().island = Some(island);
        if let (Some(net), Some(id)) = (self.runtime.world.get_resource::<Network>(), package.content) {
            net.set_avatar(id);
        }
        self.runtime.despawn(old);
        if let Some(library) = self.runtime.library_mut() {
            library.add(&package);
        }
        // Freeing a large one takes too long for a frame.
        if let Some(worn) = self.shown.first_mut() {
            package::free(std::mem::replace(worn, package));
        }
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
            // Several at once come one by one.
            WindowEvent::DroppedFile(path) => {
                screen.start.upload(path.clone());
                true
            }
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

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::net::remote::Library;
    use crate::package::Package;

    fn nothing() -> Config {
        Config {
            packages: Vec::new(),
            copies: 1,
            frames: None,
            warmup: 0,
            world: None,
            mirror: None,
            trackers: None,
            walk: None,
            turning: Default::default(),
            steer: Default::default(),
            vignette: 0.0,
            seated: false,
            one_handed: None,
            msaa: 1,
            keys: false,
            connect: None,
            talk: Default::default(),
            sounds: None,
            find: None,
            people: None,
            items: None,
            kept: None,
        }
    }

    #[test]
    fn an_avatar_that_comes_late_is_worn_at_once_and_measured_meanwhile() {
        let avatar = civbb_corpus::generate(&civbb_corpus::lean());
        let id = package::generated_id(&avatar);
        let package = Package::named(avatar, Vec::new(), Some(id));
        let mut viewer = Viewer::new(nothing());
        (viewer.slots, viewer.copies) = (1, 1);
        let folder = std::env::temp_dir().join(format!("civbb-dress-{}", std::process::id()));
        let mut screen = Screen::new(&folder, |_| nothing()).expect("a start screen");
        // Chosen longer ago than anybody waits without a body.
        screen.wear = Some(Wear {
            since: Instant::now().checked_sub(BARE).expect("the clock is older"),
            ..Wear::new(Some(id))
        });
        viewer.runtime.add_start(screen);
        let mut library = Library::new(Handle::clone(&package), None);
        library.add(&package);
        viewer.runtime.add_remotes(library);
        viewer.dress();
        assert!(viewer.runtime.world.resource::<Player>().island.is_some());
        let start = Instant::now();
        while package.model.leans_known().is_none() {
            assert!(start.elapsed() < Duration::from_secs(60), "measured in time");
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
