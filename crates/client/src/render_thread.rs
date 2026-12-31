//! The render thread: owns the renderer and the GPU resources of what is shown, draws each snapshot it is handed
//! while the schedule simulates the next frame, and hands the snapshot back to be reused (design doc §5 step 10, ADR
//! 0103).

use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::thread::JoinHandle;
use std::time::Instant;

use civbb_render::{Renderer, Result};
use civbb_xr::xr::FrameState;

use crate::extract::Snapshot;
use crate::gpu::Raw;
use crate::gpu::shoot;
use crate::gpu::{Gpu, Scratch, draw};
use crate::view::Shot;

/// An XR runtime's frame: its state from `xrWaitFrame` and when the simulation thread sampled the head and hands
/// for it (ADR 0127).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pace {
    pub(crate) state: FrameState,
    pub(crate) sampled: Instant,
}

enum Message {
    Frame(Box<Snapshot>, Option<Pace>),
    Resize(u32, u32),
    /// Asks for the last frame's pixels; in order with the frames, so it is the one handed over last.
    Picture(Sender<Result<Vec<u8>>>),
    /// Asks for shots of the last frame, whose snapshot comes back with them.
    Shoot(Box<Snapshot>, Vec<Shot>, Sender<Shots>),
}

/// The snapshot shot, and its shots.
type Shots = (Box<Snapshot>, Result<Vec<Raw>>);

/// Where the render thread's frames go: the renderer's own target (a window, or offscreen) or a headset.
pub(crate) trait Present: Send {
    /// Draws `snapshot`, for an XR runtime's frame `pace` if it paces them: the draws and skinned meshes, or `None`
    /// when the frame was skipped.
    fn present(
        &mut self,
        renderer: &mut Renderer,
        gpu: &mut Gpu,
        snapshot: &Snapshot,
        pace: Option<Pace>,
        scratch: &mut Scratch,
    ) -> Result<Option<(usize, usize)>>;

    /// How long the last frame waited for the target's owner, in milliseconds: not CPU work.
    fn blocked_ms(&self) -> f32 {
        0.0
    }

    /// For the last frame paced by an XR runtime and shown, in milliseconds: from the simulation thread's sampling
    /// of the head to submitting, and from the render thread's location of the eyes to submitting (ADR 0127).
    fn latency_ms(&self) -> Option<(f32, f32)> {
        None
    }

    /// Destroys what it made on the renderer's device.
    ///
    /// # Safety
    ///
    /// The GPU is idle.
    unsafe fn destroy(&mut self, _renderer: &Renderer) {}
}

/// Frames into the renderer's own target, through [`draw`].
pub(crate) struct Own;

impl Present for Own {
    fn present(
        &mut self,
        renderer: &mut Renderer,
        gpu: &mut Gpu,
        snapshot: &Snapshot,
        _: Option<Pace>,
        scratch: &mut Scratch,
    ) -> Result<Option<(usize, usize)>> {
        draw(renderer, gpu, snapshot, scratch)
    }
}

/// What the render thread did with one snapshot.
pub(crate) struct Drawn {
    /// Draws and skinned meshes; `None` when the frame was skipped (a minimised window).
    pub(crate) counts: Option<(usize, usize)>,
    /// CPU time recording and submitting, waits for vsync and the GPU left out, in milliseconds.
    pub(crate) cpu_ms: f32,
    /// The GPU time of the last frame that has one.
    pub(crate) gpu_ms: Option<f32>,
    /// See [`Present::latency_ms`].
    pub(crate) latency_ms: Option<(f32, f32)>,
}

/// A snapshot handed back with what became of it.
pub(crate) type Handed = (Box<Snapshot>, Result<Drawn>);

/// The render thread and its two channels: snapshots in (at most one waiting), drawn snapshots out.
pub(crate) struct RenderThread {
    to: Option<SyncSender<Message>>,
    from: Receiver<Handed>,
    thread: Option<JoinHandle<u32>>,
}

impl RenderThread {
    /// Starts the thread presenting through `present`. After an error it hands back it skips every frame, and only ends
    /// with [`RenderThread::end`] or when dropped, destroying `present`, `gpu` and `renderer`: a headset's session has to go
    /// before the device.
    pub(crate) fn spawn(renderer: Renderer, gpu: Gpu, present: Box<dyn Present>) -> Self {
        let (to, inbox) = sync_channel(1);
        let (outbox, from) = channel();
        let thread = std::thread::Builder::new()
            .name("render".into())
            .spawn(move || run(renderer, gpu, present, &inbox, &outbox))
            .expect("the OS starts a thread");
        Self {
            to: Some(to),
            from,
            thread: Some(thread),
        }
    }

    /// Hands `snapshot` over to be drawn, for the XR runtime's frame `pace` if it paces them.
    pub(crate) fn draw(&mut self, snapshot: Box<Snapshot>, pace: Option<Pace>) {
        self.send(Message::Frame(snapshot, pace));
    }

    /// Resizes the window's swapchain before the next snapshot.
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        self.send(Message::Resize(width, height));
    }

    fn send(&mut self, m: Message) {
        if self.to.as_ref().is_none_or(|to| to.send(m).is_err()) {
            self.gone();
        }
    }

    /// The next snapshot drawn, waiting for it.
    pub(crate) fn drawn(&mut self) -> Handed {
        match self.from.recv() {
            Ok(h) => h,
            Err(_) => self.gone(),
        }
    }

    /// The thread stopped early: it panicked, which is passed on here.
    fn gone(&mut self) -> ! {
        if let Some(Err(panic)) = self.thread.take().map(JoinHandle::join) {
            std::panic::resume_unwind(panic);
        }
        panic!("the render thread ended early");
    }

    /// The last frame's pixels as the target has them. Only for an offscreen renderer, after a frame.
    pub(crate) fn picture(&self) -> Result<Vec<u8>> {
        let (to, pixels) = channel();
        if let Some(thread) = &self.to {
            let _ = thread.send(Message::Picture(to));
        }
        let gone = |_| Err(civbb_render::Error::Target("the render thread is gone".into()));
        pixels.recv().unwrap_or_else(gone)
    }

    /// Shots of `snapshot`, the last one drawn and handed back. Only for an offscreen renderer.
    pub(crate) fn shoot(&mut self, snapshot: Box<Snapshot>, shots: Vec<Shot>) -> Shots {
        let (to, taken) = channel();
        if let Some(thread) = &self.to {
            let _ = thread.send(Message::Shoot(snapshot, shots, to));
        }
        match taken.recv() {
            Ok(t) => t,
            Err(_) => self.gone(),
        }
    }

    /// Ends the thread after the snapshots already handed over; returns the validation errors reported, or the
    /// error one of those snapshots failed with.
    pub(crate) fn end(mut self) -> Result<u32> {
        self.to = None;
        let thread = self.thread.take().expect("joined only here and in drop");
        let errors = thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        match self.from.try_iter().find_map(|(_, drawn)| drawn.err()) {
            Some(e) => Err(e),
            None => Ok(errors),
        }
    }
}

impl Drop for RenderThread {
    /// Joins the thread, so the renderer is gone before the window it presents to.
    fn drop(&mut self) {
        self.to = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The thread's loop; returns the validation errors reported.
fn run(
    mut renderer: Renderer,
    mut gpu: Gpu,
    mut present: Box<dyn Present>,
    inbox: &Receiver<Message>,
    outbox: &Sender<Handed>,
) -> u32 {
    let mut scratch = Scratch::default();
    let mut failed = false;
    while let Ok(m) = inbox.recv() {
        match m {
            Message::Resize(width, height) => renderer.resize(width, height),
            // Nobody may be waiting any more.
            Message::Picture(to) => _ = to.send(renderer.read_last()),
            Message::Shoot(snapshot, shots, to) => {
                let taken = match failed {
                    true => Err(civbb_render::Error::Target("a frame before failed".into())),
                    false => shoot(&mut renderer, &mut gpu, &snapshot, &shots, &mut scratch),
                };
                _ = to.send((snapshot, taken));
            }
            Message::Frame(snapshot, pace) => {
                let start = Instant::now();
                let zone = civbb_core::profile::zone("render");
                let counts = match failed {
                    true => Ok(None),
                    false => present.present(&mut renderer, &mut gpu, &snapshot, pace, &mut scratch),
                };
                failed |= counts.is_err();
                let drawn = counts.map(|counts| {
                    let blocked = renderer.blocked_ms() + present.blocked_ms();
                    Drawn {
                        counts,
                        cpu_ms: start.elapsed().as_secs_f32() * 1000.0 - blocked,
                        gpu_ms: renderer.gpu_ms(),
                        latency_ms: present.latency_ms(),
                    }
                });
                drop(zone);
                if outbox.send((snapshot, drawn)).is_err() {
                    break;
                }
            }
        }
    }
    let errors = renderer.context().validation_errors();
    // SAFETY: after the wait nothing is in flight.
    unsafe {
        let _ = renderer.context().device().device_wait_idle();
        present.destroy(&renderer);
        gpu.destroy(&renderer);
    }
    // Before the renderer: a headset's swapchain goes before the device it was made on.
    drop(present);
    errors
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use civbb_render::{Context, Error, HEADLESS_FORMAT};

    use super::*;
    use crate::package::{self, Package};
    use crate::view::{Config, Viewer};

    /// `None` without a device.
    fn renderer() -> Option<Renderer> {
        match Context::headless(cfg!(debug_assertions)) {
            Ok(ctx) => Some(Renderer::external(ctx, HEADLESS_FORMAT, 64, 64).unwrap()),
            Err(e @ (Error::Load(_) | Error::NoDevice)) => {
                eprintln!("skipped: {e}");
                None
            }
            Err(e) => panic!("{e}"),
        }
    }

    fn viewer() -> Viewer {
        let lean = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
        Viewer::new(Config {
            packages: vec![package::spawn(move || Ok(lean))],
            copies: 1,
            frames: None,
            warmup: 0,
            world: None,
            mirror: None,
            trackers: None,
            walk: None,
            turning: crate::gamepad::Turning::default(),
            steer: crate::vr::Steer::Head,
            vignette: 0.0,
            seated: false,
            one_handed: None,
            msaa: 1,
            keys: false,
            connect: None,
            sounds: None,
            talk: crate::voice::Talk::Off,
            find: None,
            people: None,
            items: None,
            kept: None,
        })
    }

    type Log = Arc<Mutex<Vec<&'static str>>>;

    /// Notes when it is dropped.
    struct Notes(&'static str, Log);

    impl Drop for Notes {
        fn drop(&mut self) {
            self.1.lock().unwrap().push(self.0);
        }
    }

    /// The headset's runtime fails a call, as after `XR_ERROR_SESSION_LOST`.
    struct Lost(#[allow(dead_code)] Notes);

    impl Present for Lost {
        fn present(
            &mut self,
            _: &mut Renderer,
            _: &mut Gpu,
            _: &Snapshot,
            _: Option<Pace>,
            _: &mut Scratch,
        ) -> Result<Option<(usize, usize)>> {
            Err(Error::Target("the session is lost".into()))
        }
    }

    /// The end of [`crate::xr::run`] after an error while drawing: the error comes out of the frame loop, and the session
    /// goes before what the render thread owns. Skips without a device.
    #[test]
    fn after_an_error_the_session_goes_before_the_device() {
        let Some(renderer) = renderer() else { return };
        let log = Log::default();
        let session = Notes("session", Arc::clone(&log));
        let mut viewer = viewer();
        viewer.start_on(renderer, 2, Box::new(Lost(Notes("swapchain", Arc::clone(&log)))));
        let error = (0..3).find_map(|_| viewer.frame().err());
        assert!(error.is_some_and(|e| e.to_string().contains("the session is lost")));
        viewer.settle().unwrap();
        drop(session);
        viewer.shutdown().unwrap();
        assert_eq!(*log.lock().unwrap(), ["session", "swapchain"]);
    }

    /// A window resized between the error and the next frame. Skips without a device.
    #[test]
    fn a_resize_after_an_error_keeps_the_error() {
        let Some(renderer) = renderer() else { return };
        let gpu = Gpu::new(&renderer, 1, 1);
        let mut thread = RenderThread::spawn(renderer, gpu, Box::new(Lost(Notes("", Log::default()))));
        thread.draw(Box::default(), None);
        for size in 1..10 {
            thread.resize(size, size);
        }
        assert!(thread.drawn().1.is_err());
        thread.draw(Box::default(), None);
        assert!(
            thread.drawn().1.is_ok_and(|d| d.counts.is_none()),
            "later frames are skipped"
        );
    }

    /// What drawing to a minimised window does: nothing, at once.
    struct Minimised;

    impl Present for Minimised {
        fn present(
            &mut self,
            _: &mut Renderer,
            _: &mut Gpu,
            _: &Snapshot,
            _: Option<Pace>,
            _: &mut Scratch,
        ) -> Result<Option<(usize, usize)>> {
            Ok(None)
        }
    }

    /// Frames go on at a low rate: they carry the network's events and the microphone's button. Held by the time that a number
    /// of frames takes, not by the frames of a second: a busy machine only makes them slower (#282). Skips without a device.
    #[test]
    fn a_minimised_window_gets_few_frames() {
        let Some(renderer) = renderer() else { return };
        let mut viewer = viewer();
        viewer.start_on(renderer, 1, Box::new(Minimised));
        // The first ones are not known to be skipped yet.
        for _ in 0..4 {
            viewer.frame().unwrap();
            viewer.rest();
        }
        let interval = Duration::from_secs_f32(crate::net::INTERVAL);
        let start = Instant::now();
        let mut rests: Vec<Duration> = (0..30)
            .map(|_| {
                viewer.frame().unwrap();
                let rest = Instant::now();
                viewer.rest();
                rest.elapsed()
            })
            .collect();
        let took = start.elapsed();
        assert!(took >= interval * 27, "30 frames in {took:?}");
        rests.sort();
        assert!(rests[15] < interval * 5, "it rests for {:?}", rests[15]);
    }
}
