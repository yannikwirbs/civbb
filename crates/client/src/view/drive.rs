//! Runs the viewer on a fixed clock, driven from outside: offscreen, or in a window that takes no input (ADR 0312).

use std::time::{Duration, Instant};

use bevy_ecs::entity::Entity;
use civbb_render::{Error, Renderer};
use image::RgbaImage;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::WindowId;

use super::shot::rgba;
use super::{Config, Happened, Mask, Shot, Summary, Taken, Viewer};
use crate::frame::{Fixed, Runtime};
use crate::menu::ExpressionMenu;
use crate::net::Link;
use crate::player::{Player, View};
use crate::recording::desk::Recorder;
use crate::render_thread::Own;
use crate::scripts::Scripts;
use crate::vr::Vr;

/// How long loading may take.
const LOADS: Duration = Duration::from_secs(120);

/// Why a run ends whose world's scripts did not answer in time.
fn late(viewer: &Viewer) -> Option<String> {
    let scripts = viewer.runtime.world.get_resource::<Scripts>()?;
    scripts.late().map(|why| format!("the world's scripts: {why}"))
}

/// The viewer between two frames of a driven run.
pub struct Stage<'a> {
    viewer: &'a mut Viewer,
    frame: u32,
}

impl Stage<'_> {
    /// The frame schedule and its world.
    pub fn runtime(&mut self) -> &mut Runtime {
        &mut self.viewer.runtime
    }

    /// Frames made so far.
    pub fn frame(&self) -> u32 {
        self.frame
    }

    /// Why the run is about to fail, if it is.
    pub fn error(&self) -> Option<&str> {
        self.viewer.error.as_deref()
    }

    /// Walks `toward` (right and forward, as the keys give them) until told otherwise, running if `run`; `None` stops.
    pub fn walk(&mut self, toward: Option<[f32; 2]>, run: bool) {
        self.viewer.walk = toward.map(|way| (way, f32::MAX));
        self.viewer.running = run && toward.is_some();
    }

    /// Makes the player a VR player, whose headset tells `poses` each frame ([`Stage::headset`]).
    pub fn wear(&mut self) {
        self.viewer.add_headset(Vr::default());
    }

    /// What the headset tells for the next frame.
    pub fn headset(&mut self, poses: civbb_xr::Poses) {
        self.viewer.headset(poses);
    }

    /// Changes the camera mode, capturing the cursor outside orbit mode.
    pub fn view(&mut self, view: View) {
        self.viewer.runtime.world.resource_mut::<Player>().view = view;
        self.viewer.capture(view != View::Orbit);
    }

    /// Writes all that happens from now on, as [`super::run`] does.
    pub fn record(&mut self, recorder: Recorder) {
        self.viewer.record(recorder);
    }

    /// The next frames last `dt` seconds each.
    pub fn lasts(&mut self, dt: f32) {
        self.viewer.runtime.world.resource_mut::<Fixed>().step = dt;
    }

    /// The size of the target or window, in pixels.
    pub fn size(&self) -> [u32; 2] {
        self.viewer.size.expect("a driven run has one")
    }

    /// As the window would: a key, the mouse, the focus or the size.
    pub fn happens(&mut self, happened: Happened) {
        self.viewer.happens(happened);
    }

    /// The last frame as drawn; `None` in a window and before the first frame.
    pub fn picture(&mut self) -> civbb_render::Result<Option<RgbaImage>> {
        let Some(size) = self.shootable() else { return Ok(None) };
        // A failed frame comes out as its own error, and nothing is left for the picture to wait behind.
        self.viewer.settle()?;
        let Some(render) = &self.viewer.render else {
            return Ok(None);
        };
        rgba(render.picture()?, size).map(Some)
    }

    /// Pictures of the last frame as `shots` ask, in their order (ADR 0314); nothing steps, and [`Stage::picture`] is
    /// the frame's own afterwards. `None` in a window and before the first frame.
    pub fn shoot(&mut self, shots: &[Shot]) -> civbb_render::Result<Option<Vec<Taken>>> {
        let Some(size) = self.shootable() else { return Ok(None) };
        self.viewer.settle()?;
        let Some(render) = &mut self.viewer.render else {
            return Ok(None);
        };
        let snapshot = self.viewer.free.take().expect("settled");
        let (snapshot, taken) = render.shoot(snapshot, shots.to_vec());
        self.viewer.free = Some(snapshot);
        let runtime = &self.viewer.runtime;
        let place = |bits| runtime.place_of(Entity::from_bits(bits));
        let taken = taken?.into_iter().map(|raw| {
            Ok(Taken {
                picture: rgba(raw.pixels, size)?,
                mask: raw.mask.map(|mask| Mask::new(&mask, size[0], place)),
            })
        });
        taken.collect::<civbb_render::Result<_>>().map(Some)
    }

    /// The target's size, if it can be read back: offscreen and after a frame.
    fn shootable(&self) -> Option<[u32; 2]> {
        (self.viewer.size).filter(|_| self.viewer.window.is_none() && self.frame > 0)
    }
}

/// Waits for every package, shown in the order asked, and for the menu's fonts: the wall clock decides neither.
pub(super) fn load(viewer: &mut Viewer) -> Result<(), String> {
    let start = Instant::now();
    let wait = || match start.elapsed() < LOADS {
        true => {
            std::thread::sleep(Duration::from_millis(1));
            Ok(())
        }
        false => Err(format!("not loaded within {} s", LOADS.as_secs())),
    };
    while !viewer.loads.is_empty() {
        while !viewer.loads[0].is_finished() {
            wait()?;
        }
        let package = bevy_tasks::block_on(viewer.loads.remove(0))?;
        viewer.show(package);
    }
    while !viewer.runtime.world.resource::<ExpressionMenu>().fonts_loaded() {
        wait()?;
    }
    Ok(())
}

/// Runs the viewer on `fixed`'s clock; `each` is called once all is loaded, before the first frame, and after every
/// frame, until it returns false. Offscreen on a target of `size`, or with `show` in a window of that size at normal
/// speed that ignores mouse and keyboard.
pub fn drive(
    mut cfg: Config,
    fixed: Fixed,
    size: [u32; 2],
    show: bool,
    mut each: impl FnMut(&mut Stage) -> bool,
) -> civbb_render::Result<Summary> {
    let link = cfg.connect.take().map(Link::connect);
    let mut viewer = Viewer::linked(cfg, link, Some(fixed));
    viewer.size = Some(size);
    let result = match show {
        true => windowed(&mut viewer, &mut each),
        false => offscreen(&mut viewer, size, &mut each),
    };
    let ended = viewer.shutdown();
    let failed = viewer.error.take().map_or(Ok(()), |e| Err(Error::Target(e)));
    result.and(ended).and(failed).map(|()| viewer.summary())
}

fn offscreen(
    viewer: &mut Viewer,
    [width, height]: [u32; 2],
    each: &mut dyn FnMut(&mut Stage) -> bool,
) -> civbb_render::Result<()> {
    let renderer = Renderer::headless(cfg!(debug_assertions), width, height)?;
    viewer.start_on(renderer, 1, Box::new(Own));
    load(viewer).map_err(Error::Target)?;
    let mut frame = 0;
    while each(&mut Stage { viewer, frame }) && viewer.error.is_none() {
        viewer.frame()?;
        if let Some(why) = late(viewer) {
            return Err(Error::Target(why));
        }
        frame += 1;
        // An offscreen target skips a frame only after one failed, whose error a picture may have taken.
        if viewer.timing.skipped > 0 {
            return Err(Error::Target("a frame was skipped".into()));
        }
    }
    Ok(())
}

/// A driven run in a window.
struct Shown<'a> {
    viewer: &'a mut Viewer,
    each: &'a mut dyn FnMut(&mut Stage) -> bool,
    frame: u32,
    /// When the last frame is over, while the run goes on.
    until: Option<Instant>,
}

impl Shown<'_> {
    /// Asks for the next frame, or ends the run.
    fn after(&mut self, event_loop: &ActiveEventLoop) {
        let more = (self.each)(&mut Stage {
            viewer: self.viewer,
            frame: self.frame,
        });
        if !more || self.viewer.error.is_some() {
            self.until = None;
            return event_loop.exit();
        }
        if let Some(window) = &self.viewer.window {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler for Shown<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.viewer.window.is_some() {
            return;
        }
        self.viewer.resumed(event_loop);
        if self.viewer.window.is_none() {
            return;
        }
        if let Err(e) = load(self.viewer) {
            return self.viewer.fail(event_loop, e);
        }
        // Before `each`, which may end the run and so take it away again.
        self.until = Some(Instant::now());
        self.after(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.viewer.fail(event_loop, "closed"),
            WindowEvent::Resized(size) => {
                if let Some(r) = &mut self.viewer.render {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                let Some(until) = self.until else { return };
                let step = self.viewer.runtime.world.resource::<Fixed>().step;
                let until = until + Duration::from_secs_f32(step);
                self.until = Some(until);
                if let Err(e) = self.viewer.frame() {
                    return self.viewer.fail(event_loop, e);
                }
                if let Some(why) = late(self.viewer) {
                    return self.viewer.fail(event_loop, why);
                }
                self.frame += 1;
                self.after(event_loop);
                std::thread::sleep(until.saturating_duration_since(Instant::now()));
            }
            _ => {}
        }
    }
}

fn windowed(viewer: &mut Viewer, each: &mut dyn FnMut(&mut Stage) -> bool) -> civbb_render::Result<()> {
    let target = |e: winit::error::EventLoopError| Error::Target(e.to_string());
    let event_loop = EventLoop::new().map_err(target)?;
    let mut shown = Shown {
        viewer,
        each,
        frame: 0,
        until: None,
    };
    event_loop.run_app(&mut shown).map_err(target)
}
