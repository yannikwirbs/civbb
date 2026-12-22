//! The output device (ADR 0158): a thread keeps a stream open on the system's default device, opens it again when the
//! default changes or the device goes, and steps the mixer by the clock while there is none, so sources always drain.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, StreamConfig};

use crate::mixer::Mixer;
use crate::{CHANNELS, RATE};

/// How long the mixer runs without a device before the default one is tried again.
const RETRY: Duration = Duration::from_secs(1);
/// The step without a device.
const STEP: Duration = Duration::from_millis(10);

/// What the output thread waits for.
enum Note {
    Stop,
    /// The stream opened as this one ended.
    Ended(u32, String),
}

/// Plays a mixer until dropped.
pub struct Output {
    notes: Sender<Note>,
    latency: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
}

impl Output {
    /// Starts the thread. `report` gets a line whenever a device opens, ends or cannot be opened (once per cause).
    pub fn start(mixer: Mixer, report: impl FnMut(&str) + Send + 'static) -> std::io::Result<Output> {
        let (notes, waiting) = channel();
        let latency = Arc::new(AtomicU32::new(0));
        let (sender, measured) = (notes.clone(), latency.clone());
        let thread = std::thread::Builder::new()
            .name("civbb-audio".into())
            .spawn(move || run(mixer, sender, &waiting, &measured, report))?;
        Ok(Output {
            notes,
            latency,
            thread: Some(thread),
        })
    }

    /// From the callback to the speaker as the device reports it, for the last callback; `None` without a device.
    pub fn latency(&self) -> Option<Duration> {
        match self.latency.load(Ordering::Relaxed) {
            0 => None,
            us => Some(Duration::from_micros(us.into())),
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        let _ = self.notes.send(Note::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The mixer inside a stream's callback; goes home when cpal drops the callback, which is after its last call.
struct Lent {
    mixer: Option<Mixer>,
    home: Sender<Mixer>,
}

impl Drop for Lent {
    fn drop(&mut self) {
        if let Some(mixer) = self.mixer.take() {
            let _ = self.home.send(mixer);
        }
    }
}

fn run(
    mut mixer: Mixer,
    notes: Sender<Note>,
    waiting: &Receiver<Note>,
    latency: &Arc<AtomicU32>,
    mut report: impl FnMut(&str),
) {
    let (home, back) = channel();
    let mut failed = String::new();
    for stream in 0.. {
        let lent = Lent {
            mixer: Some(mixer),
            home: home.clone(),
        };
        let opened = Instant::now();
        match open(lent, stream, notes.clone(), latency.clone()) {
            Ok((playing, device)) => {
                report(&format!("playing on {device}"));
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
                report(&format!("no output: {why}"));
                failed = why;
            }
            Err(_) => {}
        }
        latency.store(0, Ordering::Relaxed);
        let Ok(returned) = back.recv_timeout(Duration::from_secs(5)) else {
            report("no output: the device did not let go of the mixer");
            return;
        };
        mixer = returned;
        // A stream that played for a while is replaced at once: usually the default device changed.
        if opened.elapsed() < RETRY && !idle(&mut mixer, waiting) {
            return;
        }
    }
}

/// Steps the mixer by the clock for [`RETRY`]; false when told to stop.
fn idle(mixer: &mut Mixer, waiting: &Receiver<Note>) -> bool {
    let mut silence = [0.0; RATE as usize / 100 * CHANNELS];
    let start = Instant::now();
    let mut next = start;
    while next < start + RETRY {
        mixer.render(&mut silence);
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

/// A playing stream on the default device, and the device's name.
fn open(
    mut lent: Lent,
    stream: u32,
    notes: Sender<Note>,
    latency: Arc<AtomicU32>,
) -> Result<(cpal::Stream, String), String> {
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
                if let Some(mixer) = &mut lent.mixer {
                    mixer.render(out);
                }
                let t = info.timestamp();
                let us = t.playback.duration_since(t.callback).as_micros();
                latency.store(u32::try_from(us).unwrap_or(u32::MAX).max(1), Ordering::Relaxed);
            },
            move |e: cpal::Error| match e.kind() {
                // The stream goes on.
                ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
                _ => _ = notes.send(Note::Ended(stream, e.to_string())),
            },
            None,
        )
        .map_err(|e| e.to_string())?;
    playing.play().map_err(|e| e.to_string())?;
    Ok((playing, device.to_string()))
}

/// Puts the calling thread, cpal's audio thread, in Windows' class for audio (design doc §5 Threads).
fn prioritise() {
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
