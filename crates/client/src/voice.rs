//! Voice from the microphone to the node and from the node to the mixer (design doc §13, ADR 0161), on a thread of its own:
//! it encodes and sends what the microphone gave while the player talks, and keeps every speaker's source filled. Each frame
//! says where the listener hears each speaker from (ADR 0165).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy_ecs::prelude::*;
use civbb_audio::capture::{self, Frames};
use civbb_audio::device::{Microphone, prioritise};
use civbb_audio::mixer::{Control, SOURCES};
use civbb_audio::opus::{Encoder, MAX_PACKET, power};
use civbb_audio::spatial::Place;
use civbb_audio::speaker::{Speaker, WAKE};
use civbb_core::math::{cross, dot, length, normalize, rotate, sub, unit};
use civbb_format::math::Vec3;
use civbb_protocol::PlayerId;
use civbb_protocol::message::MAX_VOICE;

use crate::extract::Camera;
use crate::frame::Shows;
use crate::island::Island;
use crate::net::link::Line;
use crate::net::remote::RemotePlayer;
use crate::player::{Input, Player, WorldRules};
use crate::sounds;
use crate::vr::{HeadsetPoses, from_play_space};

const _: () = assert!(MAX_PACKET <= MAX_VOICE);

/// A speaker not heard for this long gives its source back.
const FORGET: Duration = Duration::from_secs(60);
/// Speakers with a source at once: the avatars' sounds have the rest of the mixer's.
const VOICES: usize = SOURCES - sounds::MIXED;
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
    /// Where each speaker is heard from, and whether the voice thread has not seen that yet. It only tries the lock, so it
    /// never waits for a frame.
    places: Mutex<(bool, Vec<(PlayerId, Place)>)>,
}

/// The voice thread and the microphone it uses, until dropped.
#[derive(Resource)]
pub struct Voice {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    microphone: Option<Microphone>,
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
            microphone: None,
            talk,
            muted: false,
            held: false,
        };
        voice.press(false);
        Ok(voice)
    }

    /// [`Voice::start`] with, unless `talk` is off, the default microphone.
    pub fn on_microphone(line: Line, control: Control, talk: Talk) -> std::io::Result<Voice> {
        let report = |line: &str| eprintln!("civbb-client: audio: {line}");
        let (microphone, frames) = if talk == Talk::Off {
            (None, None)
        } else {
            let (framer, frames) = capture::frames();
            (Some(Microphone::start(framer, None, report)?), Some(frames))
        };
        let mut voice = Voice::start(line, control, frames, talk)?;
        voice.microphone = microphone;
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

    /// Whether what the player says is sent; `None` when the microphone was never opened (ADR 0170).
    pub fn microphone(&self) -> Option<bool> {
        (self.talk != Talk::Off).then(|| self.open())
    }

    /// Sends nothing until the next [`Voice::press`]: no frames run, so nobody sees whether the microphone is on.
    pub fn pause(&self) {
        self.shared.open.store(false, Relaxed);
    }

    /// Says where each player is heard from now, in place of what was said before. Who has never been placed is not heard.
    pub fn place(&self, players: impl IntoIterator<Item = (PlayerId, Place)>) {
        let mut places = self.shared.places.lock().unwrap_or_else(PoisonError::into_inner);
        places.0 = true;
        places.1.clear();
        places.1.extend(players);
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

/// The listener's head: where it is, and its right, up and back. The headset's while it is tracked, else the camera's.
pub(crate) fn head(camera: &Camera, headset: Option<&HeadsetPoses>) -> (Vec3, [Vec3; 3]) {
    if let (Some(stage), Some(head)) = (camera.stage, headset.and_then(|h| h.0.head)) {
        let head = from_play_space(&stage, &head);
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        return (head.pos, axes.map(|a| rotate(head.rot, a)));
    }
    let back = normalize(sub(camera.eye, camera.target));
    let right = unit(cross([0.0, 1.0, 0.0], back)).unwrap_or([1.0, 0.0, 0.0]);
    (camera.eye, [right, cross(back, right), back])
}

/// The system of `Extract` that places each remote player's voice at its head as this frame shows it, heard from the camera
/// or headset and as far as the world lets voices carry.
pub(crate) fn place_system(
    voice: Res<Voice>,
    (camera, headset, rules): (Res<Camera>, Option<Res<HeadsetPoses>>, Res<WorldRules>),
    players: Query<(&Island, &Shows, &RemotePlayer)>,
) {
    let (ear, axes) = head(&camera, headset.as_deref());
    voice.place(players.iter().map(|(island, shows, remote)| {
        let mouth = island.head().unwrap_or_else(|| {
            let viewpoint = shows.0.avatar.avatar().map_or([0.0; 3], |a| a.viewpoint);
            island.origin.point(viewpoint)
        });
        let way = sub(mouth, ear);
        let place = Place {
            towards: axes.map(|a| dot(a, way)),
            gain: rules.voice.gain(length(way)),
        };
        (remote.player, place)
    }));
}

fn run(mut line: Line, mut control: Control, mut microphone: Option<Frames>, shared: &Shared) {
    prioritise();
    let (mut encoder, mut seq) = (Encoder::default(), 0u16);
    let mut speakers: HashMap<PlayerId, (Speaker, Instant)> = HashMap::new();
    let mut places = Vec::new();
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
            let new = !speakers.contains_key(&h.player);
            if new && speakers.len() >= VOICES {
                // Whoever was heard longest ago gives way.
                let quiet = speakers.iter().min_by_key(|(_, (_, heard))| *heard).map(|(p, _)| *p);
                quiet.map(|p| speakers.remove(&p));
            }
            if new && let Some(speaker) = Speaker::new(&mut control) {
                speakers.insert(h.player, (speaker, Instant::now()));
            }
            if let Some((speaker, heard)) = speakers.get_mut(&h.player) {
                speaker.push(h.seq, h.time, h.arrival, h.frame);
                *heard = Instant::now();
            }
        }
        if let Ok(mut new) = shared.places.try_lock()
            && std::mem::take(&mut new.0)
        {
            std::mem::swap(&mut places, &mut new.1);
        }
        for (player, place) in &places {
            if let Some((speaker, _)) = speakers.get(player) {
                speaker.place(*place);
            }
        }
        let (now, callback) = (line.server_time(), control.callback());
        speakers.retain(|_, (speaker, heard)| {
            speaker.fill(now, callback);
            heard.elapsed() < FORGET
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use civbb_core::math::Pose;

    #[test]
    fn the_listener_is_the_camera_or_the_headset() {
        let close = |a: Vec3, b: Vec3| assert!(length(sub(a, b)) < 1e-5, "{a:?}, not {b:?}");
        let mut camera = Camera {
            eye: [1.0, 2.0, 3.0],
            target: [5.0, 2.0, 3.0],
            ..Camera::default()
        };
        // Looking along +X, +Z is to the right.
        let (at, [right, up, back]) = head(&camera, None);
        close(at, camera.eye);
        close(right, [0.0, 0.0, 1.0]);
        close(up, [0.0, 1.0, 0.0]);
        close(back, [-1.0, 0.0, 0.0]);
        // A play space turned to look along +X, the head in it tilted onto its right shoulder.
        let half = std::f32::consts::FRAC_1_SQRT_2;
        camera.stage = Some(Pose {
            pos: [10.0, 0.0, 0.0],
            rot: [0.0, -half, 0.0, half],
            scale: 2.0,
        });
        close(head(&camera, Some(&HeadsetPoses::default())).0, camera.eye);
        let mut poses = HeadsetPoses::default();
        let mut pose = civbb_xr::xr::Posef::IDENTITY;
        (pose.position.y, pose.position.z) = (1.5, -1.0);
        (pose.orientation.z, pose.orientation.w) = (-half, half);
        poses.0.head = Some(pose);
        let (at, [right, up, back]) = head(&camera, Some(&poses));
        close(at, [12.0, 3.0, 0.0]);
        close(right, [0.0, -1.0, 0.0]);
        close(up, [0.0, 0.0, 1.0]);
        close(back, [-1.0, 0.0, 0.0]);
    }
}
