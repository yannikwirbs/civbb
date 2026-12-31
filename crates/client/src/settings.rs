//! What the player set is there again at the next start (ADR 0230): [`Kept`] gives the kept values to what they belong to as
//! that appears, looks after every frame what changed, and has that written ([`file`]). `avatars` does the same for the
//! `saved` parameters of the avatar worn.

mod avatars;
pub mod file;
mod items;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;
use civbb_audio::device::Device;
use civbb_protocol::message::AvatarId;
use serde::{Deserialize, Serialize};

use self::avatars::Worn;
pub use self::avatars::{Avatar, Tracker};
use self::file::Writer;
pub use self::items::Item;
use crate::comfort::Comfort;
use crate::frame::Shows;
use crate::gamepad::{SMOOTH, SNAP, Turning};
use crate::hearing::{Devices, Hearing};
use crate::island::Island;
use crate::nameplates::Nameplates;
use crate::net::remote::hex;
use crate::player::{EYE_MAX, EYE_MIN, Player};
use crate::safety::{SPACE_MAX, Safety, Who};
use crate::sounds::AvatarSounds;
use crate::toys::Toys;
use crate::tracking::{Scripted, Trackers};
use crate::voice::{Talk, Voice};
use crate::vr::{Steer, Vr};

/// What [`Settings::avatar`] says for the plain avatar.
const PLAIN: &str = "plain";

/// Standing eye heights of people, in metres, with room to spare.
const HEIGHTS: std::ops::RangeInclusive<f32> = 0.3..=3.0;

/// What is kept, as it is in the file; `None`: never set. The same type holds changes on their way there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Of everything, 0 to 1.
    pub volume: Option<f32>,
    /// Of the avatars' sounds, 0 to 1.
    pub avatar_sounds: Option<f32>,
    /// Where sound is played.
    pub speakers: Option<Pick>,
    /// What records the player.
    pub microphone: Option<Pick>,
    /// When the microphone is sent.
    pub talk: Option<Talk>,
    /// Whether an always open microphone was muted: a new start must not let it be heard.
    pub muted: Option<bool>,
    /// The parts of the microphone's processing.
    pub echo_cancellation: Option<bool>,
    #[allow(missing_docs)]
    pub noise_suppression: Option<bool>,
    #[allow(missing_docs)]
    pub automatic_gain: Option<bool>,
    /// The avatar chosen on the start screen, by content id in hex, or `plain`.
    pub avatar: Option<String>,
    /// The avatar's eye height in metres, whichever is worn. 0 is each avatar's own: a change cannot take a key away.
    pub eye_height: Option<f32>,
    /// The vignette's strength on the desktop, 0 to 1.
    pub vignette: Option<f32>,
    /// How a gamepad turns on the desktop.
    pub turning: Option<Turn>,
    /// Who may touch the contacts of the own avatar (ADR 0246).
    pub contacts: Option<Who>,
    /// Whether names are shown over the others (ADR 0247).
    pub nameplates: Option<bool>,
    /// The personal space in metres (ADR 0248).
    pub space: Option<f32>,
    /// Whether friends fade out in it too.
    pub space_friends: Option<bool>,
    /// How strong items change the view (ADR 0255).
    pub effects: Option<f32>,
    /// How worn items sit, by content id in hex.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub items: BTreeMap<String, Item>,
    /// What holds in the headset only.
    #[serde(skip_serializing_if = "Headset::is_empty")]
    pub headset: Headset,
    /// Avatars and their `saved` parameters, by content id in hex.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub avatars: BTreeMap<String, Avatar>,
}

/// The part of [`Settings`] for the headset.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Headset {
    /// The user's standing eye height in metres.
    pub height: Option<f32>,
    /// How the stick turns.
    pub turning: Option<Turn>,
    /// What the stick's forward is.
    pub steering: Option<Steer>,
    /// The vignette's strength, 0 to 1; its default is another than on the desktop.
    pub vignette: Option<f32>,
    /// Seated mode.
    pub seated: Option<bool>,
    /// Which controllers are used.
    pub hands: Option<Hands>,
}

impl Headset {
    fn is_empty(&self) -> bool {
        *self == Headset::default()
    }
}

/// A device or the system's default one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum Pick {
    Default,
    Device { id: String, name: String },
}

/// [`Turning`] without its speeds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum Turn {
    Smooth,
    Snap,
}

/// One-handed mode, or both hands.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum Hands {
    Both,
    Left,
    Right,
}

impl From<Turning> for Turn {
    fn from(turning: Turning) -> Self {
        match turning {
            Turning::Smooth(_) => Turn::Smooth,
            Turning::Snap(_) => Turn::Snap,
        }
    }
}

impl From<Turn> for Turning {
    fn from(turn: Turn) -> Self {
        match turn {
            Turn::Smooth => Turning::Smooth(SMOOTH),
            Turn::Snap => Turning::Snap(SNAP),
        }
    }
}

impl From<Option<&Device>> for Pick {
    fn from(device: Option<&Device>) -> Self {
        device.map_or(Pick::Default, |d| Pick::Device {
            id: d.id.to_string(),
            name: d.name.clone(),
        })
    }
}

impl Pick {
    /// The device chosen, there or not; the default one if this system has none so called.
    fn device(&self) -> Option<Device> {
        match self {
            Pick::Default => None,
            Pick::Device { id, name } => Some(Device {
                id: id.parse().ok()?,
                name: name.clone(),
            }),
        }
    }
}

impl Settings {
    /// Without the values that nobody could have set.
    fn checked(mut self) -> Settings {
        let share = |v: &f32| (0.0..=1.0).contains(v);
        for v in [
            &mut self.volume,
            &mut self.avatar_sounds,
            &mut self.vignette,
            &mut self.headset.vignette,
            &mut self.effects,
        ] {
            *v = v.filter(share);
        }
        self.eye_height = self.eye_height.filter(|v| (EYE_MIN..=EYE_MAX).contains(v));
        self.headset.height = self.headset.height.filter(|v| HEIGHTS.contains(v));
        self.space = self.space.filter(|v| (0.0..=SPACE_MAX).contains(v));
        self
    }
}

/// What the command line says of what is also kept; `None`: nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(missing_docs)] // Named as in `view::Config`.
pub struct Flags {
    pub turning: Option<Turning>,
    pub steer: Option<Steer>,
    pub vignette: Option<f32>,
    pub seated: Option<bool>,
    /// The hand of one-handed mode.
    pub one_handed: Option<Option<usize>>,
    pub talk: Option<Talk>,
    pub sounds: Option<f32>,
}

impl Flags {
    /// These, and what is `kept` where they say nothing, for the headset or the desktop.
    pub fn over(self, kept: Option<&mut Kept>, headset: bool) -> Flags {
        let Some(kept) = kept else { return self };
        if self.talk.is_some() {
            kept.now.muted = None;
        }
        let s = &kept.now;
        // A stick in the headset and a gamepad on the desktop turn as each was set: in the headset it is for comfort.
        let turning = if headset { s.headset.turning } else { s.turning };
        let h = if headset { s.headset.clone() } else { Headset::default() };
        let hands = h.hands.map(|hands| match hands {
            Hands::Both => None,
            Hands::Left => Some(0),
            Hands::Right => Some(1),
        });
        Flags {
            turning: self.turning.or(turning.map(Into::into)),
            steer: self.steer.or(h.steering),
            vignette: self.vignette.or(if headset { h.vignette } else { s.vignette }),
            seated: self.seated.or(h.seated),
            one_handed: self.one_handed.or(hands),
            talk: self.talk.or(s.talk),
            sounds: self.sounds.or(s.avatar_sounds),
        }
    }
}

/// The settings as they were after the last frame. `None`: what they belong to was not there. What differs from them after
/// the next frame was changed by the player: neither what the file nor what a flag said does.
#[derive(Default)]
struct Seen {
    volume: Option<f32>,
    avatar_sounds: Option<f32>,
    speakers: Option<Option<Device>>,
    microphone: Option<Option<Device>>,
    talk: Option<Talk>,
    muted: Option<bool>,
    parts: Option<[bool; 3]>,
    eye_height: Option<Option<f32>>,
    vignette: Option<f32>,
    height: Option<Option<f32>>,
    turning: Option<Turn>,
    steering: Option<Steer>,
    seated: Option<bool>,
    one_handed: Option<Option<usize>>,
    /// The desktop's.
    pad_turning: Option<Turn>,
    contacts: Option<Who>,
    nameplates: Option<bool>,
    space: Option<f32>,
    space_friends: Option<bool>,
    effects: Option<f32>,
    /// Whether the world's toys have what is kept for them.
    toys: bool,
}

/// The settings that are kept from one start to the next. Dropped, it writes the last changes.
#[derive(Resource)]
pub struct Kept {
    /// What was kept at the start, with what changed since.
    now: Settings,
    seen: Seen,
    worn: Option<Worn>,
    /// `None`: changes are gone with the run.
    writer: Option<Writer>,
}

impl Kept {
    /// What `folder` keeps; it is made with the first change. A file that can't be read is put aside.
    pub fn open(folder: PathBuf) -> Kept {
        let (settings, writer) = Writer::open(folder);
        Kept {
            now: settings.checked(),
            seen: Seen::default(),
            worn: None,
            writer: Some(writer),
        }
    }

    /// `settings` as if a folder kept them, for a run that leaves nothing behind.
    pub(crate) fn given(settings: Settings) -> Kept {
        Kept {
            now: settings.checked(),
            seen: Seen::default(),
            worn: None,
            writer: None,
        }
    }

    /// For the next world: all that is there gets its values anew, the avatar worn too.
    pub(crate) fn moved(self) -> Kept {
        Kept {
            seen: Seen::default(),
            worn: None,
            ..self
        }
    }

    /// What is kept now.
    pub fn settings(&self) -> &Settings {
        &self.now
    }

    /// Keeps which avatar the player chose to wear; `None`: the plain one.
    pub(crate) fn choose(&mut self, what: Option<AvatarId>) {
        // A word of its own, as nothing at all says "unchanged" to the file.
        let word = what.map_or_else(|| PLAIN.to_owned(), hex);
        self.set(move |s| s.avatar = Some(word.clone()));
    }

    /// The avatar that the player chose; `None`: the plain one.
    pub(crate) fn chosen(&self) -> Option<AvatarId> {
        let kept = self.now.avatar.as_deref()?;
        civbb_protocol::hex::array(kept).map(AvatarId)
    }

    fn set(&mut self, change: impl Fn(&mut Settings)) {
        change(&mut self.now);
        if let Some(writer) = &mut self.writer {
            writer.change(change);
        }
    }

    /// Gives what appeared since the last frame its values, but for those `view::Config` has ([`Flags::over`]).
    fn give(&mut self, live: &mut Live) {
        if let (false, Some(toys)) = (self.seen.toys, live.toys.as_mut()) {
            self.give_items(toys);
            self.seen.toys = true;
        }
        let (now, seen) = (&self.now, &self.seen);
        if let (None, Some(strength), Some(toys)) = (seen.effects, now.effects, &mut live.toys) {
            toys.set_effect_strength(strength);
        }
        if seen.eye_height.is_none() && now.eye_height.is_some() {
            live.player.eye_height = now.eye_height;
        }
        if let (None, Some(volume), Some(hearing)) = (seen.volume, now.volume, &mut live.hearing) {
            hearing.set_volume(volume);
        }
        if let (None, Some(pick), Some(devices)) = (&seen.speakers, &now.speakers, &mut live.devices) {
            devices.choose(pick.device());
        }
        if let (None, Some(vr)) = (seen.height, &mut live.vr) {
            vr.height = now.headset.height.or(vr.height);
        }
        if let (None, Some(who), Some(safety)) = (seen.contacts, now.contacts, &mut live.safety) {
            safety.contacts = who;
        }
        if let (None, Some(space), Some(safety)) = (seen.space, now.space, &mut live.safety) {
            safety.space = space;
        }
        if let (None, Some(too), Some(safety)) = (seen.space_friends, now.space_friends, &mut live.safety) {
            safety.friends_too = too;
        }
        if let (None, Some(on), Some(plates)) = (seen.nameplates, now.nameplates, &mut live.nameplates) {
            plates.on = on;
        }
        let Some(voice) = live.voice.as_mut().filter(|_| seen.talk.is_none()) else {
            return;
        };
        if voice.talk() == Talk::Open && now.muted == Some(true) {
            voice.mute(true);
        }
        let mut parts = voice.parts();
        parts.echo = now.echo_cancellation.unwrap_or(parts.echo);
        parts.noise = now.noise_suppression.unwrap_or(parts.noise);
        parts.gain = now.automatic_gain.unwrap_or(parts.gain);
        if parts != voice.parts() {
            voice.process(parts);
        }
        if let Some(pick) = &now.microphone {
            voice.choose(pick.device());
        }
    }

    /// Keeps what changed since the last frame.
    fn notice(&mut self, live: &Live) {
        let volume = live.hearing.as_ref().map(|h| h.volume());
        if changed(&mut self.seen.volume, volume) {
            self.set(|s| s.volume = volume);
        }
        let sounds = live.sounds.as_ref().map(|s| s.volume);
        if changed(&mut self.seen.avatar_sounds, sounds) {
            self.set(|s| s.avatar_sounds = sounds);
        }
        let speakers = live.devices.as_ref().map(|d| d.chosen());
        if device_changed(&mut self.seen.speakers, speakers) {
            self.set(|s| s.speakers = speakers.map(Pick::from));
        }
        let voice = live.voice.as_deref();
        let microphone = voice.map(|v| v.device());
        if device_changed(&mut self.seen.microphone, microphone) {
            self.set(|s| s.microphone = microphone.map(Pick::from));
        }
        let talk = voice.map(|v| v.talk());
        if changed(&mut self.seen.talk, talk) {
            self.set(|s| s.talk = talk);
        }
        let muted = voice.map(|v| v.muted());
        if changed(&mut self.seen.muted, muted) {
            self.set(|s| s.muted = muted);
        }
        let was = self.seen.parts;
        let parts = voice.map(|v| v.parts()).map(|p| [p.echo, p.noise, p.gain]);
        if changed(&mut self.seen.parts, parts)
            && let (Some(was), Some(is)) = (was, parts)
        {
            let new = |i: usize| (was[i] != is[i]).then_some(is[i]);
            self.set(|s| {
                s.echo_cancellation = new(0).or(s.echo_cancellation);
                s.noise_suppression = new(1).or(s.noise_suppression);
                s.automatic_gain = new(2).or(s.automatic_gain);
            });
        }
        let eye_height = live.player.eye_height;
        if changed(&mut self.seen.eye_height, Some(eye_height)) {
            self.set(|s| s.eye_height = Some(eye_height.unwrap_or(0.0)));
        }
        let vr = live.vr.as_deref();
        let vignette = live.comfort.vignette;
        if changed(&mut self.seen.vignette, Some(vignette)) {
            let headset = vr.is_some();
            self.set(|s| {
                let kept = if headset {
                    &mut s.headset.vignette
                } else {
                    &mut s.vignette
                };
                *kept = Some(vignette);
            });
        }
        let height = vr.map(|v| v.height);
        if changed(&mut self.seen.height, height) {
            self.set(|s| s.headset.height = height.flatten());
        }
        let turning = vr.map(|v| v.pad.turning.into());
        if changed(&mut self.seen.turning, turning) {
            self.set(|s| s.headset.turning = turning);
        }
        let pad = vr.is_none().then(|| live.player.turning.into());
        if changed(&mut self.seen.pad_turning, pad) {
            self.set(|s| s.turning = pad);
        }
        let contacts = live.safety.as_ref().map(|s| s.contacts);
        if changed(&mut self.seen.contacts, contacts) {
            self.set(|s| s.contacts = contacts);
        }
        let effects = live.toys.as_ref().map(|t| t.effect_strength());
        if changed(&mut self.seen.effects, effects) {
            self.set(|s| s.effects = effects);
        }
        let space = live.safety.as_ref().map(|s| s.space);
        if changed(&mut self.seen.space, space) {
            self.set(|s| s.space = space);
        }
        let friends_too = live.safety.as_ref().map(|s| s.friends_too);
        if changed(&mut self.seen.space_friends, friends_too) {
            self.set(|s| s.space_friends = friends_too);
        }
        let nameplates = live.nameplates.as_ref().map(|p| p.on);
        if changed(&mut self.seen.nameplates, nameplates) {
            self.set(|s| s.nameplates = nameplates);
        }
        let steering = vr.map(|v| v.steer);
        if changed(&mut self.seen.steering, steering) {
            self.set(|s| s.headset.steering = steering);
        }
        let seated = vr.map(|v| v.seated);
        if changed(&mut self.seen.seated, seated) {
            self.set(|s| s.headset.seated = seated);
        }
        let one_handed = vr.map(|v| v.one_handed);
        if changed(&mut self.seen.one_handed, one_handed) {
            let hands = one_handed.map(|h| match h {
                None => Hands::Both,
                Some(0) => Hands::Left,
                Some(_) => Hands::Right,
            });
            self.set(|s| s.headset.hands = hands);
        }
    }
}

/// Now, in seconds since 1970.
fn seconds() -> u64 {
    (SystemTime::UNIX_EPOCH.elapsed()).map_or(0, |d| d.as_secs())
}

/// Whether somebody changed what was `seen` to `now`: it was there before and still is.
fn changed<T: Copy + PartialEq>(seen: &mut Option<T>, now: Option<T>) -> bool {
    let was = std::mem::replace(seen, now);
    was != now && was.is_some() && now.is_some()
}

/// [`changed`] for a device, which takes memory only when it did.
fn device_changed(seen: &mut Option<Option<Device>>, now: Option<Option<&Device>>) -> bool {
    if seen.as_ref().map(Option::as_ref) == now {
        return false;
    }
    let was = std::mem::replace(seen, now.map(Option::<&Device>::cloned));
    was.is_some() && now.is_some()
}

/// Everything that has settings.
#[derive(SystemParam)]
pub(crate) struct Live<'w> {
    player: ResMut<'w, Player>,
    comfort: Res<'w, Comfort>,
    hearing: Option<ResMut<'w, Hearing>>,
    sounds: Option<Res<'w, AvatarSounds>>,
    voice: Option<ResMut<'w, Voice>>,
    devices: Option<ResMut<'w, Devices>>,
    vr: Option<ResMut<'w, Vr>>,
    toys: Option<ResMut<'w, Toys>>,
    safety: Option<ResMut<'w, Safety>>,
    nameplates: Option<ResMut<'w, Nameplates>>,
    trackers: Option<ResMut<'w, Trackers>>,
    /// The script calibrates by itself: nothing is given or kept.
    scripted: Option<Res<'w, Scripted>>,
}

/// The system of `PosesIn` before all that reads settings: what is new, the avatar worn too, gets what is kept for it.
pub(crate) fn give_system(mut kept: ResMut<Kept>, mut live: Live, mut islands: Query<(&mut Island, &Shows)>) {
    kept.give(&mut live);
    let island = live.player.island;
    match island.and_then(|e| Some((e, islands.get_mut(e).ok()?))) {
        Some((e, (mut island, shows))) => {
            let trackers = live.trackers.as_deref_mut().filter(|_| live.scripted.is_none());
            kept.wear(e, &shows.0, &mut island, trackers);
        }
        None => kept.worn = None,
    }
}

/// The system of `Extract`, at the frame's end, so that what the last frame changed is kept too.
pub(crate) fn notice_system(mut kept: ResMut<Kept>, mut live: Live, islands: Query<&Island>) {
    kept.notice(&live);
    if let Some(toys) = &mut live.toys {
        kept.notice_items(toys);
    }
    if let Some(island) = live.player.island.and_then(|e| islands.get(e).ok()) {
        let trackers = live.trackers.as_deref().filter(|_| live.scripted.is_none());
        kept.notice_avatar(island, trackers);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_avatar_chosen_is_kept_also_going_back_to_the_plain_one() {
        let folder = std::env::temp_dir().join(format!("civbb-chosen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let mut kept = Kept::open(folder.clone());
        assert_eq!(kept.chosen(), None);
        for what in [Some(AvatarId([0xab; 32])), None] {
            kept.choose(what);
            assert_eq!(kept.chosen(), what);
            // Dropped, it writes.
            drop(kept);
            kept = Kept::open(folder.clone());
            assert_eq!(kept.chosen(), what);
        }
        assert_eq!(kept.settings().avatar.as_deref(), Some(PLAIN));
        drop(kept);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
