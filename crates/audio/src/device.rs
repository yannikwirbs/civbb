//! The output device (ADR 0158) and the microphone (ADR 0161): for each a thread keeps a stream open on the system's
//! default device and opens it again when the default changes or the device goes. Without an output device it steps the
//! mixer by the clock, so sources always drain.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, StreamConfig};

use crate::capture::Framer;
use crate::mixer::Mixer;
use crate::{CHANNELS, RATE};

/// How long to wait without a device before the default one is tried again.
const RETRY: Duration = Duration::from_secs(1);
/// The step without a device.
const STEP: Duration = Duration::from_millis(10);

/// What a device's thread waits for.
enum Note {
    Stop,
    /// The stream opened as this one ended.
    Ended(u32, String),
}

/// Plays a mixer until dropped.
pub struct Output(Kept);

impl Output {
    /// Starts the thread. `report` gets a line whenever a device opens, ends or cannot be opened (once per cause).
    pub fn start(mixer: Mixer, report: impl FnMut(&str) + Send + 'static) -> std::io::Result<Output> {
        let silence = |mixer: &mut Mixer| mixer.render(&mut [0.0; RATE as usize / 100 * CHANNELS]);
        Kept::start("civbb-audio", ["playing on", "no output"], mixer, silence, play, report).map(Output)
    }

    /// From the callback to the speaker as the device reports it, for the last callback; `None` without a device.
    pub fn latency(&self) -> Option<Duration> {
        self.0.latency()
    }
}

/// Records the default microphone until dropped.
pub struct Microphone(Kept);

impl Microphone {
    /// Starts the thread, which hands what it records to `framer`. `report` as for [`Output::start`].
    pub fn start(framer: Framer, report: impl FnMut(&str) + Send + 'static) -> std::io::Result<Microphone> {
        let words = ["recording from", "no microphone"];
        Kept::start("civbb-mic", words, framer, |_| {}, record, report).map(Microphone)
    }

    /// From the microphone to the callback as the device reports it, for the last callback; `None` without a device.
    pub fn latency(&self) -> Option<Duration> {
        self.0.latency()
    }
}

/// A thread that keeps a stream open.
struct Kept {
    notes: Sender<Note>,
    latency: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
}

/// Opens a stream whose callback works on what it is lent; the stream and its device's name.
type Open<T> = fn(Lent<T>, Ending, Arc<AtomicU32>) -> Result<(cpal::Stream, String), String>;

impl Kept {
    /// `words`: what the thread reports before a device's name and before why there is none. `idle` is called every
    /// [`STEP`] without a device.
    fn start<T: Send + 'static>(
        name: &str,
        words: [&'static str; 2],
        item: T,
        idle: fn(&mut T),
        open: Open<T>,
        report: impl FnMut(&str) + Send + 'static,
    ) -> std::io::Result<Kept> {
        let (notes, waiting) = channel();
        let latency = Arc::new(AtomicU32::new(0));
        let (sender, measured) = (notes.clone(), latency.clone());
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || run(item, words, (idle, open), sender, &waiting, &measured, report))?;
        Ok(Kept {
            notes,
            latency,
            thread: Some(thread),
        })
    }

    fn latency(&self) -> Option<Duration> {
        match self.latency.load(Ordering::Relaxed) {
            0 => None,
            us => Some(Duration::from_micros(us.into())),
        }
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = self.notes.send(Note::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The mixer or framer inside a stream's callback; goes home when cpal drops the callback, which is after its last call.
struct Lent<T> {
    item: Option<T>,
    home: Sender<T>,
}

impl<T> Drop for Lent<T> {
    fn drop(&mut self) {
        if let Some(item) = self.item.take() {
            let _ = self.home.send(item);
        }
    }
}

/// Tells the thread that a stream ended.
struct Ending {
    stream: u32,
    notes: Sender<Note>,
}

impl Ending {
    fn on_error(&self, e: &cpal::Error) {
        match e.kind() {
            // The stream goes on.
            ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
            _ => _ = self.notes.send(Note::Ended(self.stream, e.to_string())),
        }
    }
}

fn run<T>(
    mut item: T,
    [opened_on, none]: [&str; 2],
    (idle, open): (fn(&mut T), Open<T>),
    notes: Sender<Note>,
    waiting: &Receiver<Note>,
    latency: &Arc<AtomicU32>,
    mut report: impl FnMut(&str),
) {
    let (home, back) = channel();
    let mut failed = String::new();
    for stream in 0.. {
        let lent = Lent {
            item: Some(item),
            home: home.clone(),
        };
        let ending = Ending {
            stream,
            notes: notes.clone(),
        };
        let opened = Instant::now();
        match open(lent, ending, latency.clone()) {
            Ok((playing, device)) => {
                report(&format!("{opened_on} {device}"));
                failed.clear();
                let why = loop {
                    match waiting.recv() {
                        Ok(Note::Ended(of, why)) if of == stream => break why,
                        // An earlier stream's last words.
                        Ok(Note::Ended(..)) => {}
                        Ok(Note::Stop) | Err(_) => return,
                    }
                };
                drop(playing);
                report(&format!("{device} ended: {why}"));
            }
            Err(why) if why != failed => {
                report(&format!("{none}: {why}"));
                failed = why;
            }
            Err(_) => {}
        }
        latency.store(0, Ordering::Relaxed);
        let Ok(returned) = back.recv_timeout(Duration::from_secs(5)) else {
            report(&format!("{none}: the device did not let go of its stream"));
            return;
        };
        item = returned;
        // A stream that went on for a while is replaced at once: usually the default device changed.
        if opened.elapsed() < RETRY && !wait(&mut item, idle, waiting) {
            return;
        }
    }
}

/// Calls `idle` by the clock for [`RETRY`]; false when told to stop.
fn wait<T>(item: &mut T, idle: fn(&mut T), waiting: &Receiver<Note>) -> bool {
    let start = Instant::now();
    let mut next = start;
    while next < start + RETRY {
        idle(item);
        next += STEP;
        loop {
            match waiting.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(Note::Stop) | Err(RecvTimeoutError::Disconnected) => return false,
                Ok(Note::Ended(..)) => {}
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
    }
    true
}

/// Stores a latency for [`Kept::latency`], where 0 stands for no device.
fn note(latency: &AtomicU32, took: Duration) {
    latency.store(
        u32::try_from(took.as_micros()).unwrap_or(u32::MAX).max(1),
        Ordering::Relaxed,
    );
}

/// A mixer playing on the default output.
fn play(mut lent: Lent<Mixer>, ending: Ending, latency: Arc<AtomicU32>) -> Result<(cpal::Stream, String), String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("there is no output device")?;
    let config = StreamConfig {
        channels: CHANNELS as u16,
        sample_rate: RATE,
        buffer_size: BufferSize::Default,
    };
    let mut first = true;
    let playing = device
        .build_output_stream(
            config,
            move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                if std::mem::take(&mut first) {
                    prioritise();
                }
                if let Some(mixer) = &mut lent.item {
                    mixer.render(out);
                }
                let t = info.timestamp();
                note(&latency, t.playback.duration_since(t.callback));
            },
            move |e: cpal::Error| ending.on_error(&e),
            None,
        )
        .map_err(|e| e.to_string())?;
    playing.play().map_err(|e| e.to_string())?;
    Ok((playing, device.to_string()))
}

/// The default microphone, in the format it has: Windows converts what is played, not what is recorded.
fn record(mut lent: Lent<Framer>, ending: Ending, latency: Arc<AtomicU32>) -> Result<(cpal::Stream, String), String> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("there is no input device")?;
    let config = device.default_input_config().map_err(|e| e.to_string())?.config();
    if let Some(framer) = &mut lent.item {
        framer.set_format(config.channels, config.sample_rate);
    }
    let mut first = true;
    let recording = device
        .build_input_stream(
            config,
            move |samples: &[f32], info: &cpal::InputCallbackInfo| {
                if std::mem::take(&mut first) {
                    prioritise();
                }
                let t = info.timestamp();
                let took = t.callback.duration_since(t.capture);
                note(&latency, took);
                if let Some(framer) = &mut lent.item {
                    let now = Instant::now();
                    framer.push(samples, now.checked_sub(took).unwrap_or(now));
                }
            },
            move |e: cpal::Error| ending.on_error(&e),
            None,
        )
        .map_err(|e| e.to_string())?;
    recording.play().map_err(|e| e.to_string())?;
    Ok((recording, device.to_string()))
}

/// Puts the calling thread in Windows' class for audio (design doc §5 Threads): cpal's callback threads and the one that
/// fills the sources.
pub fn prioritise() {
    #[cfg(windows)]
    {
        let mut task = 0;
        // SAFETY: the name is a NUL-terminated UTF-16 literal and `task` outlives the call. The handle returned is only
        // needed to leave the class, which the thread does by ending.
        unsafe {
            windows_sys::Win32::System::Threading::AvSetMmThreadCharacteristicsW(
                windows_sys::core::w!("Pro Audio"),
                &mut task,
            )
        };
    }
}
