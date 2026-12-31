//! The headset (ADRs 0122 to 0124): the OpenXR runtime creates the Vulkan instance and device through
//! [`civbb_render::Create`], and `view --xr` runs the viewer in the headset: frames paced by `xrWaitFrame` on the
//! simulation thread, which samples the head and hands for the player's trackers, both eyes drawn by multiview into
//! the swapchain on the render thread.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use civbb_core::math::{Pose, mul};
use civbb_render::ash::vk::Handle as _;
use civbb_render::{Context, DEPTH, Error, External, Monitor, Renderer, Use, View, vk};
use civbb_xr::{DEPTH_FORMAT, Frames, Session, Status, Xr, xr};

use crate::extract::{Camera, Snapshot};
use crate::gpu::{Gpu, NEAR, Scratch, draw_views};
use crate::quests::Quests;
use crate::recording::Recorder;
use crate::render_thread::{Pace, Present};
use crate::view::{Config, Summary, Viewer};
use crate::vr::Vr;

#[cfg(windows)]
mod desktop;
mod runtime;

pub use runtime::ByRuntime;

/// Where the headset's play space sits in the world without a VR player placing it (ADR 0125): on the ground below
/// the camera, its forward (-Z) along the camera's look (ADR 0123).
pub fn stage(camera: &Camera) -> Pose {
    let [x, _, z] = camera.eye;
    let (dx, dz) = (camera.target[0] - x, camera.target[2] - z);
    // A turn by `yaw` about +Y takes -Z to (-sin, 0, -cos).
    let half = (-dx).atan2(-dz) / 2.0;
    Pose {
        pos: [x, 0.0, z],
        rot: [0.0, half.sin(), 0.0, half.cos()],
        scale: 1.0,
    }
}

/// Each eye's view in the world: `located` (in the play space) placed by `stage`. The near plane is [`NEAR`] of the
/// user's metres away, whatever the avatar's size: hands stay visible, and depth is `NEAR` over the user's distance, as
/// the runtime is told (ADR 0134).
pub fn eye_views(stage: &Pose, located: &[xr::View]) -> [View; 2] {
    std::array::from_fn(|k| {
        let (o, p, f) = (located[k].pose.orientation, located[k].pose.position, located[k].fov);
        View::eye(
            stage.point([p.x, p.y, p.z]),
            mul(stage.rot, [o.x, o.y, o.z, o.w]),
            [f.angle_left, f.angle_right, f.angle_up, f.angle_down],
            NEAR * stage.scale,
        )
    })
}

/// Display periods that passed without a new frame between frames predicted `gap` nanoseconds apart, `period`
/// apart when none is missed; jitter under half a period is not a miss.
pub fn missed(gap: i64, period: i64) -> u32 {
    if period <= 0 {
        return 0;
    }
    ((gap as f64 / period as f64).round() as i64 - 1).max(0) as u32
}

/// How the runtime paced a run, past the viewer's warm-up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pacing {
    /// Frames waited for.
    pub frames: u32,
    /// Of those, frames the runtime said not to render (`shouldRender` false).
    pub unrendered: u32,
    /// Display periods without a new frame (see [`missed`]).
    pub missed: u32,
    /// The last display period in milliseconds.
    pub period_ms: f32,
}

/// The render thread's half of the session as [`Headset`] uses it: [`Frames`], or a fake in tests (ADR 0127).
trait Swapchain: Send {
    fn begin(&mut self) -> civbb_xr::Result<()>;
    fn views(&self, time: xr::Time) -> civbb_xr::Result<Option<Vec<xr::View>>>;
    fn acquire(&mut self) -> civbb_xr::Result<(u32, Option<u32>)>;
    fn release(&mut self) -> civbb_xr::Result<()>;
    fn end(&mut self, time: xr::Time, views: Option<&[xr::View]>) -> civbb_xr::Result<()>;
}

impl Swapchain for Frames {
    fn begin(&mut self) -> civbb_xr::Result<()> {
        Frames::begin(self)
    }

    fn views(&self, time: xr::Time) -> civbb_xr::Result<Option<Vec<xr::View>>> {
        Frames::views(self, time)
    }

    fn acquire(&mut self) -> civbb_xr::Result<(u32, Option<u32>)> {
        Frames::acquire(self)
    }

    fn release(&mut self) -> civbb_xr::Result<()> {
        Frames::release(self)
    }

    fn end(&mut self, time: xr::Time, views: Option<&[xr::View]>) -> civbb_xr::Result<()> {
        Frames::end(self, time, views)
    }
}

/// Frames into the headset: begins each frame, acquires a swapchain image, locates the eyes for the frame's display
/// time once the image can be written (late latching, ADR 0127), draws both into its layers by multiview and ends
/// the frame with the projection layer of the poses drawn with (ADR 0123), and their depth where the runtime takes
/// it (ADR 0134).
struct Headset<S = Frames> {
    frames: S,
    /// Per swapchain image: the image and an array view of both its layers.
    targets: Vec<External>,
    /// The same per depth swapchain image; none without depth.
    depths: Vec<External>,
    blocked_ms: f32,
    latency_ms: Option<(f32, f32)>,
    /// Shows the left eye on the desktop, if there is a window (ADR 0320).
    monitor: Option<Monitor>,
    /// Showing failed: no more of it.
    broken: bool,
}

fn target(e: civbb_xr::Error) -> Error {
    Error::Target(e.to_string())
}

impl<S: Swapchain> Present for Headset<S> {
    fn present(
        &mut self,
        renderer: &mut Renderer,
        gpu: &mut Gpu,
        snapshot: &Snapshot,
        pace: Option<Pace>,
        scratch: &mut Scratch,
    ) -> civbb_render::Result<Option<(usize, usize)>> {
        let Pace { state, sampled } = pace.expect("the XR loop hands every frame with its state");
        let time = state.predicted_display_time;
        (self.blocked_ms, self.latency_ms) = (0.0, None);
        self.frames.begin().map_err(target)?;
        if !state.should_render {
            self.frames.end(time, None).map_err(target)?;
            return Ok(None);
        }
        let wait = Instant::now();
        let (i, d) = self.frames.acquire().map_err(target)?;
        self.blocked_ms = wait.elapsed().as_secs_f32() * 1000.0;
        // The eyes are located now, not when the simulation sampled the head: that pose only moved the avatar.
        let located_at = Instant::now();
        let located = self.frames.views(time).map_err(target);
        let drawn = match &located {
            Ok(Some(located)) => {
                let camera = &snapshot.camera;
                let eyes = eye_views(&camera.stage.unwrap_or_else(|| stage(camera)), located);
                let depth = d.map(|d| self.depths[d as usize]);
                let into = self.targets[i as usize];
                let drawn = draw_views(renderer, gpu, snapshot, scratch, &eyes, Some(into), depth);
                if let (Ok(Some(_)), Some(monitor), Some(size), false) =
                    (&drawn, &mut self.monitor, renderer.extent(), self.broken)
                {
                    // SAFETY: the renderer's context, whose queue this thread alone uses; the image was just drawn to, can be
                    // copied from and is not released yet.
                    if let Err(e) = unsafe { monitor.show(renderer.context(), into, size) } {
                        // The headset goes on without it; what it made goes with the rest.
                        eprintln!("civbb-client: the window on the desktop: {e}");
                        self.broken = true;
                    }
                }
                drawn
            }
            _ => Ok(None),
        };
        // The image goes back even when locating or drawing failed, so the runtime's swapchain stays consistent.
        self.frames.release().map_err(target)?;
        let (located, counts) = (located?, drawn?);
        let submitted = Instant::now();
        self.frames.end(time, located.as_deref()).map_err(target)?;
        let ms = |from: Instant| submitted.duration_since(from).as_secs_f32() * 1000.0;
        self.latency_ms = located.is_some().then(|| (ms(sampled), ms(located_at)));
        Ok(counts)
    }

    fn blocked_ms(&self) -> f32 {
        self.blocked_ms
    }

    fn latency_ms(&self) -> Option<(f32, f32)> {
        self.latency_ms
    }

    unsafe fn destroy(&mut self, renderer: &Renderer) {
        if let Some(mut monitor) = self.monitor.take() {
            // SAFETY: the GPU is idle per the contract; the context is the one it showed with.
            unsafe { monitor.destroy(renderer.context()) };
        }
        for External { view, .. } in self.targets.drain(..).chain(self.depths.drain(..)) {
            // SAFETY: the GPU is idle per the contract; each view is destroyed once.
            unsafe { renderer.context().device().destroy_image_view(view, None) };
        }
    }
}

/// Opens a session and runs the viewer of `cfg` in the headset until the runtime ends the session, or for
/// `cfg.frames` frames past the warm-up: what the viewer measured and how the runtime paced it. The session is written by
/// `recorder`, and `quests` hang beside the player (ADR 0319).
pub fn run(cfg: Config, recorder: Option<Recorder>, quests: Option<Quests>) -> Result<(Summary, Pacing), String> {
    if cfg.trackers.is_some() {
        return Err("scripted trackers and the headset both drive the player: use one".into());
    }
    let mut vr = Vr::new(cfg.turning, cfg.steer);
    (vr.seated, vr.one_handed) = (cfg.seated, cfg.one_handed);
    show(vr, recorder, quests, || Viewer::new(cfg))
}

/// [`run`] of the viewer that `make` returns, once there is a headset.
pub(crate) fn show(
    vr: Vr,
    mut recorder: Option<Recorder>,
    quests: Option<Quests>,
    make: impl FnOnce() -> Viewer,
) -> Result<(Summary, Pacing), String> {
    // Before the headset, which may take a while: something opens at once. Dropped last, after the device that draws to it.
    #[cfg(windows)]
    let desktop = (desktop::Desktop::open())
        .inspect_err(|e| eprintln!("civbb-client: no window on the desktop: {e}"))
        .ok();
    #[cfg(windows)]
    let (window, closed) = (desktop.as_ref().map(desktop::Desktop::window), || {
        desktop.as_ref().is_some_and(desktop::Desktop::closed)
    });
    #[cfg(not(windows))]
    let (window, closed) = (None, || false);
    let xr = Xr::new().map_err(|e| e.to_string())?;
    println!(
        "OpenXR: {}, {} x {} per eye",
        xr.runtime().map_err(|e| e.to_string())?,
        xr.views[0].recommended_image_rect_width,
        xr.views[0].recommended_image_rect_height
    );
    if xr.vulkan.0 > vk::API_VERSION_1_3 {
        return Err(format!(
            "the OpenXR runtime needs Vulkan {:#x}, the renderer uses 1.3",
            xr.vulkan.0
        ));
    }
    // SAFETY: the window outlives the context; the runtime creates from the infos it is given.
    let ctx = unsafe { Context::create(cfg!(debug_assertions), window, &mut ByRuntime::new(&xr)) }
        .map_err(|e| e.to_string())?;
    let formats = [vk::Format::R8G8B8A8_SRGB, vk::Format::B8G8R8A8_SRGB].map(|f| f.as_raw() as u32);
    // Owns the device from here, declared first so that whatever fails below drops the session before it.
    let mut renderer = Renderer::external(ctx, vk::Format::UNDEFINED, 1, 1).map_err(|e| e.to_string())?;
    let ctx = renderer.context();
    // SAFETY: the context's handles came from this runtime; the queue is used only by the render thread, which owns
    // the frames and drops them before the renderer; the session half is dropped before the render thread ends, which it
    // only does when told to, also after an error.
    let (mut session, frames) = unsafe {
        Session::new(
            &xr,
            ctx.instance().handle().as_raw() as *const c_void,
            ctx.physical().as_raw() as *const c_void,
            ctx.device().handle().as_raw() as *const c_void,
            ctx.queue_family(),
            &formats,
            Some(NEAR),
        )
    }
    .map_err(|e| e.to_string())?;
    let format = vk::Format::from_raw(frames.format as i32);
    renderer.retarget(format, frames.size[0], frames.size[1]);
    let mut headset = Headset {
        targets: Vec::new(),
        depths: Vec::new(),
        blocked_ms: 0.0,
        latency_ms: None,
        monitor: window.is_some().then(Monitor::default),
        broken: false,
        frames,
    };
    let colors = (headset.frames.images.iter()).map(|&i| (i, format, vk::ImageAspectFlags::COLOR));
    debug_assert_eq!(DEPTH.as_raw() as u32, DEPTH_FORMAT);
    let depths = (headset.frames.depth_images.iter()).map(|&i| (i, DEPTH, vk::ImageAspectFlags::DEPTH));
    for (image, format, aspect) in colors.chain(depths) {
        let image = vk::Image::from_raw(image);
        let info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
            .format(format)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: aspect,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 2,
            });
        // SAFETY: the image is the runtime's swapchain image on this device, with two layers.
        match unsafe { renderer.context().device().create_image_view(&info, None) } {
            // Released in the layout the runtime hands images out in.
            Ok(view) if aspect == vk::ImageAspectFlags::COLOR => headset.targets.push(External {
                image,
                view,
                layers: 2,
                last: Use::ColorAttachment,
            }),
            Ok(view) => headset.depths.push(External {
                image,
                view,
                layers: 2,
                last: Use::DepthAttachment,
            }),
            Err(e) => {
                // SAFETY: the views were never used.
                unsafe { headset.destroy(&renderer) };
                return Err(e.to_string());
            }
        }
    }
    let mut viewer = make();
    viewer.add_headset(vr);
    if let Some(quests) = quests {
        viewer.add_quests(quests);
    }
    let mut pacing = Pacing::default();
    viewer.start_on(renderer, 2, Box::new(headset));
    let mut result = frame_loop(&mut session, &mut viewer, &mut pacing, recorder.as_mut(), closed);
    // No frame may be in flight when the session goes; then the render thread ends, dropping the swapchain before
    // the device.
    let settled = viewer.settle();
    drop(session);
    let ended = viewer.shutdown();
    if result.is_ok() {
        result = settled.and(ended).map_err(Into::into);
    }
    result.map_err(|e| e.to_string())?;
    Ok((viewer.summary(), pacing))
}

/// Polls the session and hands each frame the runtime waits for to the viewer with the head and hands at its
/// predicted display time, then sends the controller vibrations the frame asked for, until the session exits; asks
/// it to once the viewer's frames are done or the window on the desktop is `closed`.
fn frame_loop(
    session: &mut Session,
    viewer: &mut Viewer,
    pacing: &mut Pacing,
    mut recorder: Option<&mut Recorder>,
    closed: impl Fn() -> bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut asked = false;
    let mut last: Option<i64> = None;
    loop {
        if let Some(e) = viewer.error.take() {
            return Err(e.into());
        }
        match session.poll()? {
            Status::Exit => return Ok(()),
            Status::Stopping => {
                viewer.settle()?;
                session.end()?;
                continue;
            }
            // Nothing is shown that would have to be stopped first.
            Status::Idle if closed() => return Ok(()),
            Status::Idle => {
                viewer.pause();
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            Status::Running => {}
        }
        if (viewer.done() || closed()) && !asked {
            session.request_exit()?;
            asked = true;
        }
        let state = session.wait()?;
        let (time, period) = (
            state.predicted_display_time.as_nanos(),
            state.predicted_display_period.as_nanos(),
        );
        if viewer.warm() {
            pacing.frames += 1;
            pacing.unrendered += u32::from(!state.should_render);
            pacing.missed += last.map_or(0, |l| missed(time - l, period));
            pacing.period_ms = period as f32 / 1e6;
        }
        last = Some(time);
        let sampled = Instant::now();
        let poses = session.poses(state.predicted_display_time)?;
        if let Some(recorder) = &mut recorder {
            recorder.frame(sampled, &poses)?;
        }
        viewer.headset(poses);
        viewer.pace = Some(Pace { state, sampled });
        viewer.frame()?;
        for name in viewer.ticked() {
            println!("done: {name}");
            if let Some(recorder) = &mut recorder {
                recorder.done(&name)?;
            }
        }
        for (hand, pulse) in viewer.pulses().into_iter().enumerate() {
            if let Some(p) = pulse {
                session.pulse(hand, p)?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use civbb_render::HEADLESS_FORMAT;

    use super::*;
    use crate::frame::Runtime;
    use crate::package::Package;

    fn located(x: f32, y: f32, tan: f32) -> xr::View {
        let a = tan.atan();
        xr::View {
            pose: xr::Posef {
                orientation: xr::Quaternionf::IDENTITY,
                position: xr::Vector3f { x, y, z: 0.0 },
            },
            fov: xr::Fovf {
                angle_left: -a,
                angle_right: a,
                angle_up: a,
                angle_down: -a,
            },
        }
    }

    #[test]
    fn the_stage_is_on_the_ground_below_the_camera_facing_its_look() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-5);
        let ahead = |camera: &Camera| civbb_core::math::rotate(stage(camera).rot, [0.0, 0.0, -1.0]);
        let mut camera = Camera {
            eye: [1.0, 1.4, 3.0],
            target: [1.0, 1.0, 0.0],
            ..Camera::default()
        };
        assert!(close(stage(&camera).pos, [1.0, 0.0, 3.0]));
        assert!(close(ahead(&camera), [0.0, 0.0, -1.0]));
        camera.target = [5.0, 1.0, 3.0];
        assert!(close(ahead(&camera), [1.0, 0.0, 0.0]));
        // An eye 1.6 m up in the play space, the stage turned to face +X: the eye is above the stage's origin.
        let eyes = eye_views(&stage(&camera), &[located(0.0, 1.6, 1.0), located(0.0, 1.6, 1.0)]);
        assert!(close(eyes[0].eye, [1.0, 1.6, 3.0]));
    }

    #[test]
    fn missed_periods_round_away_jitter() {
        let p = 11_111_111;
        assert_eq!(missed(p, p), 0);
        assert_eq!(missed(p * 14 / 10, p), 0);
        assert_eq!(missed(2 * p, p), 1);
        assert_eq!(missed(p * 26 / 10, p), 2);
        assert_eq!(missed(p, 0), 0);
    }

    const SIZE: u32 = 256;
    /// How far in front of the avatar the play space stands.
    const DISTANCE: f32 = 1.5;

    /// The headset's drawing without a headset: a headless renderer drawing two views by multiview into a two-layer
    /// image as the swapchain's, the lean avatar stepped once into the snapshot, the play space `DISTANCE` in front
    /// of it facing it (the snapshot's stage) and `height` its middle's height.
    struct Stereo {
        renderer: Renderer,
        gpu: Gpu,
        image: civbb_render::Image,
        runtime: Runtime,
        place: Pose,
        height: f32,
    }

    impl Stereo {
        /// `None` without a device.
        fn new(msaa: u32) -> Option<Self> {
            let ctx = match Context::headless(cfg!(debug_assertions)) {
                Ok(c) => c,
                Err(e @ (Error::Load(_) | Error::NoDevice)) => {
                    eprintln!("skipped: {e}");
                    return None;
                }
                Err(e) => panic!("{e}"),
            };
            // Mesa's software device ends the process there (#334).
            if msaa == 1 && ctx.device_name().starts_with("llvmpipe") {
                eprintln!("skipped: lavapipe crashes without multisampling");
                return None;
            }
            let renderer = Renderer::external(ctx, HEADLESS_FORMAT, SIZE, SIZE).unwrap();
            let gpu = Gpu::new(&renderer, msaa, 2);
            let info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(HEADLESS_FORMAT)
                .extent(vk::Extent3D {
                    width: SIZE,
                    height: SIZE,
                    depth: 1,
                })
                .mip_levels(1)
                .array_layers(2)
                .samples(vk::SampleCountFlags::TYPE_1)
                .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC);
            let image = (renderer.context())
                .create_image("eyes", &info, vk::ImageAspectFlags::COLOR)
                .unwrap();

            let lean = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
            let (lo, hi) = crate::view::bounds(&lean.avatar);
            let mut runtime = Runtime::default();
            runtime.extract_to_snapshot();
            runtime.spawn_package(&lean, 0, true, Pose::IDENTITY);
            runtime.step(1.0 / 60.0);
            let place = Pose {
                pos: [(lo[0] + hi[0]) / 2.0, 0.0, (lo[2] + hi[2]) / 2.0 + DISTANCE],
                ..Pose::IDENTITY
            };
            runtime.world.resource_mut::<Snapshot>().camera.stage = Some(place);
            let height = (lo[1] + hi[1]) / 2.0;
            Some(Self {
                renderer,
                gpu,
                image,
                runtime,
                place,
                height,
            })
        }

        /// The image as a draw target, left readable.
        fn target(&self) -> External {
            External {
                image: self.image.handle,
                view: self.image.view,
                layers: 2,
                last: Use::TransferSrc,
            }
        }

        /// Each layer's mean column of the pixels the avatar covers (anything brighter than the clear).
        fn centroids(&self) -> [f64; 2] {
            let ctx = self.renderer.context();
            let texels = ctx.read_image(self.image.handle, SIZE, SIZE, 2).unwrap();
            let layer = SIZE as usize * SIZE as usize * 4;
            std::array::from_fn(|l| {
                let (mut sum, mut n) = (0.0, 0.0);
                for (i, px) in texels[l * layer..][..layer].as_chunks::<4>().0.iter().enumerate() {
                    if px[..3].iter().any(|&c| c > 8) {
                        sum += (i % SIZE as usize) as f64;
                        n += 1.0;
                    }
                }
                assert!(n > 500.0, "layer {l} shows the avatar ({n} pixels)");
                sum / n
            })
        }

        fn destroy(self) {
            // SAFETY: after the wait nothing is in flight.
            unsafe {
                self.renderer.context().device().device_wait_idle().unwrap();
                self.gpu.destroy(&self.renderer);
                self.renderer.context().destroy_image(self.image);
            }
            assert_eq!(self.renderer.context().validation_errors(), 0);
        }
    }

    /// Eyes `ipd` apart, at `x` across the play space and `height` up, 90 degrees across (the focal length is half
    /// the image).
    fn eyes(x: f32, height: f32, ipd: f32) -> Vec<xr::View> {
        vec![located(x - ipd / 2.0, height, 1.0), located(x + ipd / 2.0, height, 1.0)]
    }

    /// Eyes 64 mm apart as the runtime locates them. The avatar sits further right in the left eye's layer than in
    /// the right eye's, by the disparity `focal * ipd / distance`. Skips without a device.
    #[test]
    fn stereo_layers_differ_by_the_eye_offset() {
        let Some(mut s) = Stereo::new(1) else { return };
        let ipd = 0.064;
        let views = eyes(0.0, s.height, ipd);
        let into = s.target();
        let snapshot = s.runtime.world.resource::<Snapshot>();
        let counts = draw_views(
            &mut s.renderer,
            &mut s.gpu,
            snapshot,
            &mut Scratch::default(),
            &eye_views(&s.place, &views),
            Some(into),
            None,
        )
        .unwrap();
        assert!(counts.is_some_and(|(draws, _)| draws > 0));
        let [left, right] = s.centroids();
        let disparity = left - right;
        let expected = f64::from(SIZE / 2) * f64::from(ipd / DISTANCE);
        assert!(
            (disparity - expected).abs() < expected * 0.25,
            "disparity {disparity:.2} px, expected about {expected:.2}"
        );
        s.destroy();
    }

    /// The microphone's icon (ADR 0170) is at one place a metre ahead of the head for both eyes, on displays turned
    /// outwards by 5 degrees as on flat ones, and as large to a big avatar's player. Skips without a device.
    #[test]
    fn the_microphone_icon_is_one_place_for_both_eyes() {
        use crate::microphone::{PLACE, RADIUS};
        let Some(mut s) = Stereo::new(1) else { return };
        let ipd = 0.064;
        for (size, cant) in [(1.0, 0.0), (1.0, 5.0f32), (2.0, 5.0)] {
            let cant = cant.to_radians();
            s.place.scale = size;
            let mut views = eyes(0.0, s.height, ipd);
            for (v, sign) in views.iter_mut().zip([1.0, -1.0]) {
                (v.pose.orientation.y, v.pose.orientation.w) = ((sign * cant / 2.0).sin(), (cant / 2.0).cos());
            }
            let into = s.target();
            let shown = [None, Some(true)].map(|on| {
                let mut snapshot = s.runtime.world.resource_mut::<Snapshot>();
                snapshot.overlay.microphone = on;
                snapshot.camera.stage = Some(s.place);
                let views = eye_views(&s.place, &views);
                let scratch = &mut Scratch::default();
                draw_views(
                    &mut s.renderer,
                    &mut s.gpu,
                    &snapshot,
                    scratch,
                    &views,
                    Some(into),
                    None,
                )
                .unwrap();
                let ctx = s.renderer.context();
                ctx.read_image(s.image.handle, SIZE, SIZE, 2).unwrap()
            });
            let layer = (SIZE * SIZE) as usize;
            for (l, sign) in [(0, 1.0f32), (1, -1.0)] {
                // What the icon changed: its middle and its area.
                let (mut at, mut n) = ([0.0f32; 2], 0.0);
                for i in 0..layer {
                    let px = |k: usize| &shown[k][(l * layer + i) * 4..][..3];
                    if px(0) != px(1) {
                        at = [at[0] + (i as u32 % SIZE) as f32, at[1] + (i as u32 / SIZE) as f32];
                        n += 1.0;
                    }
                }
                // From the eye, half the IPD off the head, turned outwards.
                let (x, (sin, cos)) = (PLACE[0] + sign * ipd / 2.0, (sign * cant).sin_cos());
                let (x, z) = (x * cos + sin, cos - x * sin);
                let half = SIZE as f32 / 2.0;
                let want = [half * (1.0 + x / z), half * (1.0 + PLACE[1] / z)];
                let off = (at[0] / n + 0.5 - want[0]).hypot(at[1] / n + 0.5 - want[1]);
                assert!(off < 1.0, "layer {l}, size {size}, cant {cant}: {off} px off {want:?}");
                let area = std::f32::consts::PI * (RADIUS * half).powi(2);
                assert!((n / area - 1.0).abs() < 0.3, "{n} pixels, expected about {area}");
            }
        }
        s.destroy();
    }

    /// The depth kept for the runtime (ADR 0134), drawn into a depth image of a layer per eye or resolved into it
    /// from sample zero: reverse Z as submitted, the avatar's pixels at about `NEAR` over its distance in the user's
    /// metres, whatever the avatar's size, nearer than the cleared background's 0 (infinitely far). Skips without a
    /// device.
    #[test]
    fn the_depth_layers_hold_each_eyes_depth() {
        // One device for all cases: the driver sometimes crashes under load when one goes (#385).
        let Some(mut s) = Stereo::new(1) else { return };
        for (msaa, scale) in [(1, 1.0), (1, 0.25), (1, 2.0), (4, 1.0)] {
            if msaa != 1 {
                // SAFETY: after the wait nothing uses the old one.
                unsafe {
                    s.renderer.context().device().device_wait_idle().unwrap();
                    std::mem::replace(&mut s.gpu, Gpu::new(&s.renderer, msaa, 2)).destroy(&s.renderer);
                }
            }
            s.place.scale = scale;
            let info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(DEPTH)
                .extent(vk::Extent3D {
                    width: SIZE,
                    height: SIZE,
                    depth: 1,
                })
                .mip_levels(1)
                .array_layers(2)
                .samples(vk::SampleCountFlags::TYPE_1)
                .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC);
            let ctx = s.renderer.context();
            let depth = ctx.create_image("depth", &info, vk::ImageAspectFlags::DEPTH).unwrap();
            let kept = External {
                image: depth.handle,
                view: depth.view,
                layers: 2,
                last: Use::TransferSrc,
            };
            let views = eye_views(&s.place, &eyes(0.0, s.height / scale, 0.064));
            let into = s.target();
            let snapshot = s.runtime.world.resource::<Snapshot>();
            let scratch = &mut Scratch::default();
            let counts = draw_views(
                &mut s.renderer,
                &mut s.gpu,
                snapshot,
                scratch,
                &views,
                Some(into),
                Some(kept),
            );
            assert!(counts.unwrap().is_some_and(|(draws, _)| draws > 0));
            let ctx = s.renderer.context();
            let texels = ctx.read_depth(depth.handle, SIZE, SIZE, 2).unwrap();
            let layer = SIZE as usize * SIZE as usize;
            for l in 0..2 {
                let covered: Vec<f32> = (texels[l * layer..][..layer].iter().copied())
                    .filter(|&d| d > 0.0)
                    .collect();
                assert!(
                    covered.len() > 500,
                    "{msaa}x, layer {l}: {} pixels nearer than the clear",
                    covered.len()
                );
                let (far, near) = covered
                    .iter()
                    .fold((1.0f32, 0.0f32), |(lo, hi), &d| (lo.min(d), hi.max(d)));
                // The avatar stands DISTANCE away, give or take its own depth.
                let (lo, hi) = (NEAR * scale / (DISTANCE + 0.5), NEAR * scale / (DISTANCE - 0.5));
                assert!(
                    lo < far && near < hi,
                    "{msaa}x, scale {scale}, layer {l}: depths {far}..{near}, expected within {lo}..{hi}"
                );
            }
            // SAFETY: after the wait nothing is in flight.
            unsafe {
                ctx.device().device_wait_idle().unwrap();
                ctx.destroy_image(depth);
            }
        }
        s.destroy();
    }

    /// A hand's length before the eyes is in front of the near plane for the smallest avatar's player too.
    #[test]
    fn the_near_plane_is_as_near_for_small_avatars() {
        for eye_height in [1.6, crate::player::EYE_MIN] {
            let place = Pose {
                scale: eye_height / 1.6,
                ..Pose::IDENTITY
            };
            let m = eye_views(&place, &eyes(0.0, 1.6, 0.0))[0].view_proj;
            let shown = |ahead: f32| {
                let p = place.point([0.0, 1.6, -ahead]);
                let clip = |r: usize| (0..3).map(|c| m[c * 4 + r] * p[c]).sum::<f32>() + m[12 + r];
                clip(2) <= clip(3)
            };
            assert!(shown(NEAR * 1.1) && !shown(NEAR * 0.9), "eye height {eye_height} m");
        }
    }

    /// The render thread's half of a session whose eyes are wherever the test puts them; keeps what was submitted.
    struct Fake {
        eyes: Vec<xr::View>,
        submitted: Option<Vec<xr::View>>,
    }

    impl Swapchain for Fake {
        fn begin(&mut self) -> civbb_xr::Result<()> {
            Ok(())
        }

        fn views(&self, _: xr::Time) -> civbb_xr::Result<Option<Vec<xr::View>>> {
            Ok(Some(self.eyes.clone()))
        }

        fn acquire(&mut self) -> civbb_xr::Result<(u32, Option<u32>)> {
            Ok((0, None))
        }

        fn release(&mut self) -> civbb_xr::Result<()> {
            Ok(())
        }

        fn end(&mut self, _: xr::Time, views: Option<&[xr::View]>) -> civbb_xr::Result<()> {
            self.submitted = views.map(<[_]>::to_vec);
            Ok(())
        }
    }

    /// A frame to render at 90 Hz, its head sampled now.
    fn pace() -> Pace {
        Pace {
            state: xr::FrameState {
                predicted_display_time: xr::Time::from_nanos(1),
                predicted_display_period: xr::Duration::from_nanos(11_111_111),
                should_render: true,
            },
            sampled: Instant::now(),
        }
    }

    /// Late latching (ADR 0127): one snapshot, simulated and extracted with the head where it was sampled, drawn
    /// twice by the headset: once with the eyes still there, once after the head moved 10 cm to the right between
    /// the simulation's read and the render thread's. The second frame shows the avatar further left in both layers
    /// by `focal * shift / distance` and is submitted with the moved eyes. Skips without a device.
    #[test]
    fn the_eyes_are_located_again_before_drawing() {
        let Some(mut s) = Stereo::new(1) else { return };
        let (ipd, shift, height) = (0.064, 0.1, s.height);
        let mut headset = Headset {
            monitor: None,
            broken: false,
            frames: Fake {
                eyes: eyes(0.0, height, ipd),
                submitted: None,
            },
            targets: vec![s.target()],
            depths: Vec::new(),
            blocked_ms: 0.0,
            latency_ms: None,
        };
        let mut scratch = Scratch::default();
        let mut draw = |s: &mut Stereo, headset: &mut Headset<Fake>| {
            let snapshot = s.runtime.world.resource::<Snapshot>();
            let counts = (headset.present(&mut s.renderer, &mut s.gpu, snapshot, Some(pace()), &mut scratch)).unwrap();
            assert!(counts.is_some_and(|(draws, _)| draws > 0));
            s.centroids()
        };
        let still = draw(&mut s, &mut headset);
        headset.frames.eyes = eyes(shift, height, ipd);
        let moved = draw(&mut s, &mut headset);
        let expected = f64::from(SIZE / 2) * f64::from(shift / DISTANCE);
        for l in 0..2 {
            let moved_left = still[l] - moved[l];
            assert!(
                (moved_left - expected).abs() < expected * 0.25,
                "layer {l}: the avatar moved {moved_left:.2} px left, expected about {expected:.2}"
            );
        }
        let submitted = headset
            .frames
            .submitted
            .take()
            .expect("the frame was submitted with its eyes");
        assert!((submitted[0].pose.position.x - (shift - ipd / 2.0)).abs() < 1e-6);
        let (sampled, located) = headset.latency_ms.expect("a shown frame has its latency");
        assert!(0.0 <= located && located <= sampled);
        s.destroy();
    }

    /// The fake headset with the image it draws into, destroyed with it.
    struct Owned(Headset<Fake>, Option<civbb_render::Image>);

    impl Present for Owned {
        fn present(
            &mut self,
            renderer: &mut Renderer,
            gpu: &mut Gpu,
            snapshot: &Snapshot,
            pace: Option<Pace>,
            scratch: &mut Scratch,
        ) -> civbb_render::Result<Option<(usize, usize)>> {
            self.0.present(renderer, gpu, snapshot, pace, scratch)
        }

        fn latency_ms(&self) -> Option<(f32, f32)> {
            self.0.latency_ms()
        }

        unsafe fn destroy(&mut self, renderer: &Renderer) {
            if let Some(image) = self.1.take() {
                // SAFETY: the GPU is idle per the contract.
                unsafe { renderer.context().destroy_image(image) };
            }
        }
    }

    /// The latency late latching saves (ADR 0127), measured through the viewer's two threads as `view --xr --world`
    /// runs them, with the runtime's calls faked: frames paced at 90 Hz, the head sampled after each wait, the eyes
    /// located on the render thread. Prints the means; needs a release build:
    /// `cargo test --release -p civbb-client --lib xr::tests::late_latching_latency -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement for a release build"]
    fn late_latching_latency() {
        const SIZE: u32 = 2016;
        for copies in [1, 100] {
            let ctx = match Context::headless(false) {
                Ok(c) => c,
                Err(e @ (Error::Load(_) | Error::NoDevice)) => return eprintln!("skipped: {e}"),
                Err(e) => panic!("{e}"),
            };
            let renderer = Renderer::external(ctx, HEADLESS_FORMAT, SIZE, SIZE).unwrap();
            let info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(HEADLESS_FORMAT)
                .extent(vk::Extent3D {
                    width: SIZE,
                    height: SIZE,
                    depth: 1,
                })
                .mip_levels(1)
                .array_layers(2)
                .samples(vk::SampleCountFlags::TYPE_1)
                .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT);
            let image = (renderer.context())
                .create_image("eyes", &info, vk::ImageAspectFlags::COLOR)
                .unwrap();
            // The player is the grid's front copy, facing +Z: the head turns round to the crowd.
            let back = xr::Quaternionf {
                x: 0.0,
                y: 1.0,
                z: 0.0,
                w: 0.0,
            };
            let mut views = eyes(0.0, 1.6, 0.064);
            views.iter_mut().for_each(|v| v.pose.orientation = back);
            let headset = Headset {
                monitor: None,
                broken: false,
                frames: Fake {
                    eyes: views,
                    submitted: None,
                },
                targets: vec![External {
                    image: image.handle,
                    view: image.view,
                    layers: 2,
                    last: Use::ColorAttachment,
                }],
                depths: Vec::new(),
                blocked_ms: 0.0,
                latency_ms: None,
            };
            let lean = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
            let cfg = Config {
                packages: vec![crate::package::spawn(move || Ok(lean))],
                copies,
                frames: Some(900),
                warmup: 90,
                world: Some(crate::scripts::test_world(None)),
                mirror: None,
                trackers: None,
                walk: None,
                turning: crate::gamepad::Turning::default(),
                steer: crate::vr::Steer::Head,
                vignette: 0.0,
                seated: false,
                one_handed: None,
                msaa: crate::view::MSAA,
                keys: false,
                connect: None,
                sounds: None,
                talk: crate::voice::Talk::Off,
                find: None,
                people: None,
                items: None,
                kept: None,
            };
            let mut viewer = Viewer::new(cfg);
            viewer.add_headset(Vr::new(crate::gamepad::Turning::default(), crate::vr::Steer::Head));
            viewer.start_on(renderer, 2, Box::new(Owned(headset, Some(image))));
            let head = xr::Posef {
                orientation: back,
                position: xr::Vector3f { x: 0.0, y: 1.6, z: 0.0 },
            };
            let period = Duration::from_nanos(11_111_111);
            let mut next = Instant::now();
            while !viewer.done() {
                // `xrWaitFrame`'s pacing.
                next += period;
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                let mut pace = pace();
                pace.sampled = Instant::now();
                viewer.headset(civbb_xr::Poses {
                    head: Some(head),
                    ..Default::default()
                });
                viewer.pace = Some(pace);
                viewer.frame().unwrap();
            }
            viewer.settle().unwrap();
            viewer.shutdown().unwrap();
            let s = viewer.summary();
            let (sampled, located) = s.latency_ms.unwrap();
            println!(
                "{copies} copies, {} frames: sampled to submit {sampled:.3} ms, located to submit {located:.3} ms; simulation {:.3} ms, render thread {:.3} ms, GPU {:?} ms, {} draws, {} skinned",
                s.frames, s.main_ms, s.render_ms, s.gpu_ms, s.draws, s.skinned
            );
        }
    }
}
