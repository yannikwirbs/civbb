//! Voice from the microphone to the node and from the node to the mixer (design doc §13, ADR 0161), on a thread of its own:
//! it cleans what the microphone gave (ADR 0187), encodes and sends it while the player talks, and keeps every speaker's
//! source filled. Each frame says where the listener hears each speaker from (ADR 0165) and how loud, and moves the
//! speakers' mouths (ADR 0172).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy_ecs::prelude::*;
use civbb_audio::capture::{self, Frames};
use civbb_audio::device::{Device, Microphone, prioritise};
use civbb_audio::lips::{Lips, Mouth};
use civbb_audio::mixer::{Control, SOURCES};
use civbb_audio::opus::{Encoder, MAX_PACKET};
use civbb_audio::process::{Parts, Processor};
use civbb_audio::spatial::Place;
use civbb_audio::speaker::{Speaker, WAKE};
use civbb_core::math::{cross, dot, normalize, rotate, sub, unit};
use civbb_format::face::Viseme;
use civbb_format::math::Vec3;
use civbb_protocol::PlayerId;
use civbb_protocol::message::MAX_VOICE;
use serde::{Deserialize, Serialize};

use crate::extract::Camera;
use crate::frame::Shows;
use crate::hearing::Hearing;
use crate::island::Island;
use crate::menu::Overlay;
use crate::net::Network;
use crate::net::link::Line;
use crate::net::remote::RemotePlayer;
use crate::player::{Input, Player, WorldRules};
use crate::safety::Safety;
use crate::sounds;
use crate::talking::Talker;
use crate::vr::{HeadsetPoses, from_play_space};

const _: () = assert!(MAX_PACKET <= MAX_VOICE);

/// A speaker not heard for this long gives its source back.
const FORGET: Duration = Duration::from_secs(60);
/// Speakers with a source at once: the avatars' sounds have the rest of the mixer's.
const VOICES: usize = SOURCES - sounds::MIXED;
/// Without a frame from the microphone for this long the level is 0.
const QUIET: Duration = Duration::from_millis(100);
/// Whoever moved the mouth this long ago still talks: longer than the pauses between words.
const TALKING: Duration = Duration::from_millis(400);

/// When the microphone is sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Talk {
    /// Never; the microphone is not opened.
    #[default]
    Off,
    /// While the talk key is held.
    Push,
    /// Always, but the talk key mutes and unmutes.
    Open,
}

/// How a speaker is to be heard: from where, and how loud on top of the distance.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// Where it is and what distance leaves of it.
    pub place: Place,
    /// The listener's volume for it, 0 when muted.
    pub gain: f32,
}

impl From<Place> for Spot {
    fn from(place: Place) -> Self {
        Spot { place, gain: 1.0 }
    }
}

/// What a speaker is doing, heard or not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speaking {
    /// Its mouth now.
    pub mouth: Mouth,
    /// Whether it talks, short pauses included.
    pub talking: bool,
}

/// What the player's side and the voice thread share. The thread only tries the locks, so it never waits for a frame.
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    open: AtomicBool,
    /// The player's own mouth: the bits of its level, and its viseme's place in [`Viseme::ALL`].
    level: AtomicU32,
    viseme: AtomicU8,
    /// How each speaker is heard, and whether the voice thread has not seen that yet.
    spots: Mutex<(bool, Vec<(PlayerId, Spot)>)>,
    /// What each speaker is doing.
    speaking: Mutex<Vec<(PlayerId, Speaking)>>,
    /// The frames of a microphone opened since the thread last looked.
    frames: Mutex<Option<Frames>>,
    /// The parts of the microphone's processing, if they changed since then.
    parts: Mutex<Option<Parts>>,
}

/// The voice thread and the microphone it uses, until dropped.
#[derive(Resource)]
pub struct Voice {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    microphone: Option<Microphone>,
    /// The microphone chosen; `None`: the default one.
    device: Option<Device>,
    /// The frames come from the caller: no microphone is opened.
    given: bool,
    parts: Parts,
    talk: Talk,
    muted: bool,
    /// The talk key is down.
    held: bool,
    /// The node passes on nothing ([`Network::muted`]).
    silenced: bool,
}

impl Voice {
    /// Starts the thread between `line` and the mixer behind `control`. `microphone` is where captured frames arrive.
    /// They are sent as they are until [`Voice::process`].
    pub fn start(line: Line, control: Control, microphone: Option<Frames>, talk: Talk) -> std::io::Result<Voice> {
        let shared = Arc::new(Shared::default());
        let given = microphone.is_some();
        *lock(&shared.frames) = microphone;
        let theirs = shared.clone();
        let thread = std::thread::Builder::new()
            .name("civbb-voice".into())
            .spawn(move || run(line, control, &theirs))?;
        let mut voice = Voice {
            shared,
            thread: Some(thread),
            microphone: None,
            device: None,
            given,
            parts: Parts::NONE,
            talk,
            muted: false,
            held: false,
            silenced: false,
        };
        voice.press(false);
        Ok(voice)
    }

    /// [`Voice::start`] with, unless `talk` is off, the default microphone, and all of its processing.
    pub fn on_microphone(line: Line, control: Control, talk: Talk) -> std::io::Result<Voice> {
        let mut voice = Voice::start(line, control, None, talk)?;
        voice.process(Parts::default());
        voice.open_microphone()?;
        Ok(voice)
    }

    /// Opens the chosen microphone unless `talk` is off or something records already.
    fn open_microphone(&mut self) -> std::io::Result<()> {
        if self.talk == Talk::Off || self.given || self.microphone.is_some() {
            return Ok(());
        }
        let (framer, frames) = capture::frames();
        let report = |line: &str| eprintln!("civbb-client: audio: {line}");
        let device = self.device.as_ref().map(|d| d.id.clone());
        self.microphone = Some(Microphone::start(framer, device, report)?);
        *lock(&self.shared.frames) = Some(frames);
        Ok(())
    }

    /// What is done to the microphone's sound.
    pub fn parts(&self) -> Parts {
        self.parts
    }

    /// Does `parts` to the microphone's sound from now on, before it is sent or moves the player's mouth.
    pub fn process(&mut self, parts: Parts) {
        self.parts = parts;
        *lock(&self.shared.parts) = Some(parts);
    }

    /// When the microphone is sent.
    pub fn talk(&self) -> Talk {
        self.talk
    }

    /// Changes when the microphone is sent, unmuted: opens it, or closes it for [`Talk::Off`].
    pub fn set_talk(&mut self, talk: Talk) {
        (self.talk, self.muted) = (talk, false);
        if talk == Talk::Off
            && let Some(microphone) = self.microphone.take()
        {
            // Closing a device takes longer than a frame has.
            std::thread::spawn(move || drop(microphone));
        }
        if let Err(e) = self.open_microphone() {
            eprintln!("civbb-client: audio: no microphone: {e}");
        }
        self.press(self.held);
    }

    /// The microphone chosen; `None`: the default one.
    pub fn device(&self) -> Option<&Device> {
        self.device.as_ref()
    }

    /// Records with `device`, or the default one, from now on.
    pub fn choose(&mut self, device: Option<Device>) {
        if let Some(microphone) = &self.microphone {
            microphone.choose(device.as_ref().map(|d| d.id.clone()));
        }
        self.device = device;
    }

    /// Whether an open microphone is muted.
    pub fn muted(&self) -> bool {
        self.muted
    }

    /// Mutes an open microphone or lets it be heard, as the talk key does.
    pub fn mute(&mut self, muted: bool) {
        self.muted = muted;
        self.press(self.held);
    }

    /// Whether the node passes on nothing of the player's voice (ADR 0233).
    pub fn silenced(&self) -> bool {
        self.silenced
    }

    /// Sends nothing while `silenced`, whatever the key and the menu say. An open microphone is muted when that ends, or somebody else
    /// would turn it on.
    pub fn silence(&mut self, silenced: bool) {
        self.silenced = silenced;
        self.muted |= silenced && self.talk == Talk::Open;
        self.press(self.held);
    }

    /// Whether the talk key is `down` now.
    pub fn press(&mut self, down: bool) {
        self.muted ^= self.talk == Talk::Open && down && !self.held && !self.silenced;
        self.held = down;
        let open = match self.talk {
            _ if self.silenced => false,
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

    /// Says how each player is heard from now on, in place of what was said before. Who has never been placed is not heard.
    pub fn place<S: Into<Spot>>(&self, players: impl IntoIterator<Item = (PlayerId, S)>) {
        let mut spots = lock(&self.shared.spots);
        spots.0 = true;
        spots.1.clear();
        spots
            .1
            .extend(players.into_iter().map(|(player, spot)| (player, spot.into())));
    }

    /// The player's own mouth now; at rest while nothing is sent.
    pub fn mouth(&self) -> Mouth {
        Mouth {
            viseme: Viseme::ALL[usize::from(self.shared.viseme.load(Relaxed))],
            level: f32::from_bits(self.shared.level.load(Relaxed)),
        }
    }

    /// What `player` is doing, heard or not; `None` if nothing came from it lately.
    pub fn speaking(&self, player: PlayerId) -> Option<Speaking> {
        let speaking = lock(&self.shared.speaking);
        speaking.iter().find(|(p, _)| *p == player).map(|(_, s)| *s)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The system of `NetworkApply` before the network's: passes the talk key and the node's word on and gives the player its platform values.
pub(crate) fn voice_system(
    mut voice: ResMut<Voice>,
    (input, net): (Res<Input>, Option<Res<Network>>),
    mut player: ResMut<Player>,
) {
    voice.silence(net.is_some_and(|n| n.muted));
    voice.press(input.talk);
    (player.voice, player.muted) = (voice.mouth().level, !voice.open());
}

/// The system of `NetworkApply` after the remote players': every mouth moves as its voice does here (ADR 0172), the player's
/// own as it is sent. A muted player's moves too.
pub(crate) fn mouth_system(
    voice: Res<Voice>,
    player: Res<Player>,
    mut islands: Query<(Entity, &mut Island, Option<&RemotePlayer>)>,
) {
    for (e, mut island, remote) in &mut islands {
        if let Some(remote) = remote {
            island.speak(voice.speaking(remote.player).map_or(Mouth::REST, |s| s.mouth));
        } else if player.island == Some(e) {
            island.speak(voice.mouth());
        }
    }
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

/// Where the mouth of a remote player's island is: its head, else the avatar's viewpoint.
pub(crate) fn mouth(island: &Island, shows: &Shows) -> Vec3 {
    island.head().unwrap_or_else(|| {
        let viewpoint = shows.0.avatar.avatar().map_or([0.0; 3], |a| a.viewpoint);
        island.origin.point(viewpoint)
    })
}

/// The system of `Extract` that places each remote player's voice at its head as this frame shows it, heard from the camera
/// or headset, as far as the world lets voices carry and as loud as the player wants it; the overlay shows who talks.
pub(crate) fn place_system(
    voice: Res<Voice>,
    (camera, headset, rules): (Res<Camera>, Option<Res<HeadsetPoses>>, Res<WorldRules>),
    (hearing, player): (Res<Hearing>, Res<Player>),
    players: Query<(&Island, &Shows, &RemotePlayer)>,
    (net, safety): (Option<Res<Network>>, Option<Res<Safety>>),
    islands: Query<&Island>,
    mut overlay: Option<ResMut<Overlay>>,
) {
    let (ear, axes) = head(&camera, headset.as_deref());
    let own = player.island.and_then(|e| islands.get(e).ok()?.head());
    let mut talkers = overlay.as_mut().map(|o| &mut o.talkers);
    if let Some(talkers) = &mut talkers {
        talkers.clear();
    }
    let unseen = |player| safety.as_ref().is_some_and(|s| s.unseen(player));
    // Who is unseen is silent, island or not: a speaker keeps the last gain it was given.
    let silent = Spot {
        place: Place {
            towards: [0.0, 0.0, -1.0],
            gain: 0.0,
        },
        gain: 0.0,
    };
    let strangers = (net.iter().flat_map(|n| n.players.keys().copied()))
        .filter(|&p| unseen(p))
        .map(|p| (p, silent));
    let seen = players.iter().filter(|(.., r)| !unseen(r.player));
    let heard = seen.map(|(island, shows, remote)| {
        let mouth = mouth(island, shows);
        let way = sub(mouth, ear);
        let place = Place {
            towards: axes.map(|a| dot(a, way)),
            gain: hearing.distance(rules.voice, mouth, ear, own),
        };
        let gain = hearing.gain(remote.player);
        if let Some(talkers) = &mut talkers
            && voice.speaking(remote.player).is_some_and(|s| s.talking)
        {
            let heard = place.gain * gain > 0.0;
            talkers.push(Talker::above(
                mouth,
                island.origin.scale,
                [ear, axes[0], axes[1]],
                heard,
            ));
        }
        (remote.player, Spot { place, gain })
    });
    voice.place(heard.chain(strangers));
}

/// Someone heard: when its last packet came, and when its mouth last moved.
struct Heard {
    speaker: Speaker,
    at: Instant,
    talked: Option<Instant>,
}

fn run(mut line: Line, mut control: Control, shared: &Shared) {
    prioritise();
    let (mut encoder, mut seq) = (Encoder::default(), 0u16);
    let mut speakers: HashMap<PlayerId, Heard> = HashMap::new();
    let mut spots = Vec::new();
    let (mut microphone, mut lips): (Option<Frames>, _) = (None, Lips::default());
    let own = |mouth: Mouth| {
        shared.level.store(mouth.level.to_bits(), Relaxed);
        shared.viseme.store(mouth.viseme as u8, Relaxed);
    };
    let (mut processor, mut played, mut devices) = (Processor::default(), Vec::new(), (0, 0));
    let mut captured = Instant::now();
    let mut numbering = line.numbering();
    while !shared.stop.load(Relaxed) {
        std::thread::sleep(WAKE);
        if let Ok(mut new) = shared.frames.try_lock()
            && new.is_some()
        {
            // Its count of devices begins anew: whatever comes, the echo canceller starts afresh.
            (microphone, devices) = (new.take(), (0, 0));
        }
        if let Ok(mut new) = shared.parts.try_lock()
            && let Some(parts) = new.take()
        {
            processor.set(parts);
        }
        played.clear();
        control.played(&mut played);
        // Without a microphone there is no echo.
        if captured.elapsed() < QUIET {
            processor.played(&played);
        }
        while let Some(mut frame) = microphone.as_mut().and_then(Frames::pop) {
            captured = Instant::now();
            let now = (control.device(), frame.device);
            if std::mem::replace(&mut devices, now) != now {
                processor.restart();
            }
            // Also while nothing is sent, so that the first word already goes through settled parts.
            processor.process(&mut frame.samples);
            let open = shared.open.load(Relaxed);
            own(if open { lips.read(&frame.samples) } else { Mouth::REST });
            if open && let Some(packet) = encoder.encode(&frame.samples) {
                let time = line.server_time() - frame.at.elapsed().as_micros() as i64;
                // One that finds the queue full is counted, so the listeners conceal it.
                line.send(seq, time, packet.to_vec());
                seq = seq.wrapping_add(1);
            }
        }
        if captured.elapsed() > QUIET {
            own(Mouth::REST);
        }
        let now = line.numbering();
        if std::mem::replace(&mut numbering, now) != now {
            // The node counts its players and its time anew: these are others.
            speakers.clear();
        }
        while let Some(h) = line.poll() {
            let new = !speakers.contains_key(&h.player);
            if new && speakers.len() >= VOICES {
                // Whoever was heard longest ago gives way.
                let quiet = speakers.iter().min_by_key(|(_, s)| s.at).map(|(p, _)| *p);
                quiet.map(|p| speakers.remove(&p));
            }
            if new && let Some(speaker) = Speaker::new(&mut control) {
                let heard = Heard {
                    speaker,
                    at: Instant::now(),
                    talked: None,
                };
                speakers.insert(h.player, heard);
            }
            if let Some(heard) = speakers.get_mut(&h.player) {
                heard.speaker.push(h.seq, h.time, h.arrival, h.frame);
                heard.at = Instant::now();
            }
        }
        if let Ok(mut new) = shared.spots.try_lock()
            && std::mem::take(&mut new.0)
        {
            std::mem::swap(&mut spots, &mut new.1);
        }
        for (player, spot) in &spots {
            if let Some(Heard { speaker, .. }) = speakers.get(player) {
                speaker.set_gain(spot.gain);
                speaker.place(spot.place);
            }
        }
        let (now, callback) = (line.server_time(), control.callback());
        speakers.retain(|_, heard| {
            heard.speaker.fill(now, callback);
            if heard.speaker.mouth().viseme != Viseme::Sil {
                heard.talked = Some(Instant::now());
            }
            heard.at.elapsed() < FORGET
        });
        if let Ok(mut speaking) = shared.speaking.try_lock() {
            speaking.clear();
            speaking.extend(speakers.iter().map(|(player, heard)| {
                let doing = Speaking {
                    mouth: heard.speaker.mouth(),
                    talking: heard.talked.is_some_and(|t| t.elapsed() < TALKING),
                };
                (*player, doing)
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::link::Heard;
    use civbb_audio::mixer::mixer;
    use civbb_audio::opus::FRAME;
    use civbb_audio::{CHANNELS, RATE};
    use civbb_core::math::{Pose, length};
    use std::f32::consts::TAU;

    /// The node started anew (ADR 0190): its clock is far behind, and somebody else has the number of who talked before.
    #[test]
    fn a_player_is_heard_whose_number_another_had_before_the_node_started_anew() {
        let (line, put, clock) = Line::loose();
        let (control, mut mixer) = mixer();
        let voice = Voice::start(line, control, None, Talk::Off).expect("a thread");
        let (mut encoder, mut phase, mut seq, frame) = (Encoder::default(), 0.0f32, 0u16, Duration::from_millis(20));
        for hour in [2, 1] {
            clock.set(hour * 3_600_000_000);
            if hour == 1 {
                // What was said before has ended.
                std::thread::sleep(frame * 10);
                clock.renumber();
            }
            let (start, mut talked) = (Instant::now(), 0);
            for k in 1..=75u32 {
                let sound = std::array::from_fn::<f32, FRAME, _>(|i| {
                    let t = (usize::from(seq) * FRAME + i) as f32 / RATE as f32;
                    phase = (phase + (150.0 - 50.0 * (3.0 * TAU * t).cos()) / RATE as f32).fract();
                    0.16 * (1..=12).map(|k| (TAU * phase * k as f32).sin() / k as f32).sum::<f32>()
                });
                if let Some(packet) = encoder.encode(&sound) {
                    let (player, arrival) = (PlayerId(1), clock.now());
                    let _ = put.try_send(Heard {
                        player,
                        seq,
                        time: arrival,
                        arrival,
                        frame: packet.to_vec(),
                    });
                }
                seq += 1;
                mixer.render(&mut [0.0; FRAME * CHANNELS]);
                talked += u32::from(k > 25 && voice.speaking(PlayerId(1)).is_some_and(|s| s.talking));
                std::thread::sleep((start + frame * k).saturating_duration_since(Instant::now()));
            }
            assert!(talked > 25, "heard in {talked} of 50 frames at hour {hour}");
        }
    }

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
