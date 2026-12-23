//! Voice from the microphone to the node and from the node to the mixer (design doc §13, ADR 0161), on a thread of its own:
//! it encodes and sends what the microphone gave while the player talks, and keeps every speaker's source filled.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy_ecs::prelude::*;
use civbb_audio::capture::{self, Frames};
use civbb_audio::device::{Microphone, Output, prioritise};
use civbb_audio::mixer::{Control, SOURCES, mixer};
use civbb_audio::opus::{Encoder, MAX_PACKET, power};
use civbb_audio::speaker::{Speaker, WAKE};
use civbb_protocol::PlayerId;
use civbb_protocol::message::MAX_VOICE;

use crate::net::link::Line;
use crate::player::{Input, Player};

const _: () = assert!(MAX_PACKET <= MAX_VOICE);

/// A speaker not heard for this long gives its source back.
const FORGET: Duration = Duration::from_secs(60);
/// Without a frame from the microphone for this long the level is 0.
const QUIET: Duration = Duration::from_millis(100);
/// `Voice` per RMS: speech at -14 dBFS is 1.
const LEVEL: f32 = 5.0;

/// When the microphone is sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Talk {
    /// Never; the microphone is not opened.
    #[default]
    Off,
    /// While the talk key is held.
    Push,
    /// Always, but the talk key mutes and unmutes.
    Open,
}

/// What the player's side and the voice thread share.
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    open: AtomicBool,
    /// The bits of an `f32`.
    level: AtomicU32,
}

/// The voice thread and the devices it uses, until dropped.
#[derive(Resource)]
pub struct Voice {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    devices: Option<(Output, Option<Microphone>)>,
    talk: Talk,
    muted: bool,
    /// The talk key is down.
    held: bool,
}

impl Voice {
    /// Starts the thread between `line` and the mixer behind `control`. `microphone` is where captured frames arrive.
    pub fn start(line: Line, control: Control, microphone: Option<Frames>, talk: Talk) -> std::io::Result<Voice> {
        let shared = Arc::new(Shared::default());
        let theirs = shared.clone();
        let thread = std::thread::Builder::new()
            .name("civbb-voice".into())
            .spawn(move || run(line, control, microphone, &theirs))?;
        let mut voice = Voice {
            shared,
            thread: Some(thread),
            devices: None,
            talk,
            muted: false,
            held: false,
        };
        voice.press(false);
        Ok(voice)
    }

    /// [`Voice::start`] on the default output and, unless `talk` is off, the default microphone.
    pub fn on_devices(line: Line, talk: Talk) -> std::io::Result<Voice> {
        let report = |line: &str| eprintln!("civbb-client: audio: {line}");
        let (control, mixer) = mixer();
        let output = Output::start(mixer, report)?;
        let (microphone, frames) = if talk == Talk::Off {
            (None, None)
        } else {
            let (framer, frames) = capture::frames();
            (Some(Microphone::start(framer, report)?), Some(frames))
        };
        let mut voice = Voice::start(line, control, frames, talk)?;
        voice.devices = Some((output, microphone));
        Ok(voice)
    }

    /// Whether the talk key is `down` now.
    pub fn press(&mut self, down: bool) {
        self.muted ^= self.talk == Talk::Open && down && !self.held;
        self.held = down;
        let open = match self.talk {
            Talk::Off => false,
            Talk::Push => down,
            Talk::Open => !self.muted,
        };
        self.shared.open.store(open, Relaxed);
    }

    /// Whether what the player says is sent.
    pub fn open(&self) -> bool {
        self.shared.open.load(Relaxed)
    }

    /// How loud the player is being sent now, 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Relaxed))
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The system of `NetworkApply` before the network's: passes the talk key on and gives the player its platform values.
pub(crate) fn voice_system(mut voice: ResMut<Voice>, input: Res<Input>, mut player: ResMut<Player>) {
    voice.press(input.talk);
    (player.voice, player.muted) = (voice.level(), !voice.open());
}

fn run(mut line: Line, mut control: Control, mut microphone: Option<Frames>, shared: &Shared) {
    prioritise();
    let (mut encoder, mut seq) = (Encoder::default(), 0u16);
    let mut speakers: HashMap<PlayerId, (Speaker, Instant)> = HashMap::new();
    let mut captured = Instant::now();
    while !shared.stop.load(Relaxed) {
        std::thread::sleep(WAKE);
        while let Some(frame) = microphone.as_mut().and_then(Frames::pop) {
            captured = Instant::now();
            let open = shared.open.load(Relaxed);
            let level = if open {
                (power(&frame.samples).sqrt() * LEVEL).min(1.0)
            } else {
                0.0
            };
            shared.level.store(level.to_bits(), Relaxed);
            if open && let Some(packet) = encoder.encode(&frame.samples) {
                let time = line.server_time() - frame.at.elapsed().as_micros() as i64;
                // One that finds the queue full is counted, so the listeners conceal it.
                line.send(seq, time, packet.to_vec());
                seq = seq.wrapping_add(1);
            }
        }
        if captured.elapsed() > QUIET {
            shared.level.store(0, Relaxed);
        }
        while let Some(h) = line.poll() {
            if !speakers.contains_key(&h.player)
                && speakers.len() < SOURCES
                && let Some(speaker) = Speaker::new(&mut control)
            {
                speakers.insert(h.player, (speaker, Instant::now()));
            }
            if let Some((speaker, heard)) = speakers.get_mut(&h.player) {
                speaker.push(h.seq, h.time, h.arrival, h.frame);
                *heard = Instant::now();
            }
        }
        let (now, callback) = (line.server_time(), control.callback());
        speakers.retain(|_, (speaker, heard)| {
            speaker.fill(now, callback);
            heard.elapsed() < FORGET
        });
    }
}
