//! The menu's voice page (ADR 0172): talking and muting without a button for it, the volumes, earmuffs, every other
//! player's volume and mute, which microphone and speakers are used, and what is done to the microphone's sound (ADR 0187).

use std::thread::JoinHandle;

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;
use civbb_audio::device::Device;
use civbb_audio::process::Parts;
use civbb_format::expressions::{Control, ControlKind, Menu};
use civbb_format::state::EntryIndex;
use civbb_protocol::{Identity, PlayerId};

use super::control;
use crate::hearing::{Devices, Hearing, LOUDEST};
use crate::net::names::Names;
use crate::net::{Network, Status};
use crate::player::Input;
use crate::safety::Safety;
use crate::sounds::AvatarSounds;
use crate::voice::{Talk, Voice};

/// Players on one page; the rest are a page further.
pub const PLAYERS: usize = 7;

// The page's entries, after the ones before it; each player has [`EACH`] more: its mute, its volume, its avatar hidden, its block.
const TALK: EntryIndex = 0;
const MUTE: EntryIndex = 1;
const VOLUME: EntryIndex = 2;
const SOUNDS: EntryIndex = 3;
const EARMUFFS: EntryIndex = 4;
const MODE: EntryIndex = 5;
const MICROPHONE: EntryIndex = 6;
const SPEAKERS: EntryIndex = 7;
const ECHO: EntryIndex = 8;
const NOISE: EntryIndex = 9;
const GAIN: EntryIndex = 10;
const OTHERS: EntryIndex = 11;
const EACH: EntryIndex = 4;

/// The talk modes as the page numbers them, from 1.
const MODES: [(Talk, &str); 3] = [
    (Talk::Off, "Off"),
    (Talk::Push, "Push to talk"),
    (Talk::Open, "Always on"),
];

/// What the page sets.
#[derive(SystemParam)]
pub(crate) struct Controls<'w> {
    pub input: ResMut<'w, Input>,
    hearing: Option<ResMut<'w, Hearing>>,
    voice: Option<ResMut<'w, Voice>>,
    sounds: Option<ResMut<'w, AvatarSounds>>,
    devices: Option<ResMut<'w, Devices>>,
    pub net: Option<Res<'w, Network>>,
    pub names: Option<Res<'w, Names>>,
    pub safety: Option<ResMut<'w, Safety>>,
}

impl Controls<'_> {
    /// Whether nobody hears the player, whatever it sets here.
    fn silenced(&self) -> bool {
        self.voice.as_ref().is_some_and(|v| v.silenced())
    }

    /// The page's name, which also says when there is nobody to talk to.
    fn name(&self) -> &'static str {
        match self.net.as_ref().map(|n| &n.status) {
            Some(Status::Lost(_)) => "Voice (reconnecting)",
            Some(Status::Ended(_)) => "Voice (disconnected)",
            _ if self.silenced() => "Voice (muted by a moderator)",
            _ => "Voice",
        }
    }
}

/// Another player as the page lists it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Other {
    player: PlayerId,
    /// Who it is, as it was when the menu opened: it may leave while that is open.
    who: Option<Identity>,
    /// Whether its name is known.
    named: bool,
    /// Metres away when the menu was opened.
    away: f32,
    talking: bool,
    muted: bool,
    /// Its avatar is hidden, or all of it by "Friends only".
    hidden: bool,
    /// Its block is out, or has failed.
    blocking: bool,
    refused: bool,
    /// Not in the instance any more; it stays listed until the menu closes.
    gone: bool,
}

/// The page's state. Who and what it lists stays as it was when the menu opened, so that no control moves away under the
/// pointer.
#[derive(Default)]
pub(super) struct Page {
    others: Vec<Other>,
    /// The [`Hearing::numbering`] they were listed at. After it, a number is somebody else's: what is set here sets nothing.
    numbering: u32,
    outputs: Vec<Device>,
    inputs: Vec<Device>,
    /// The devices, being looked for.
    looking: Option<JoinHandle<[Vec<Device>; 2]>>,
    /// The talk control is held.
    talk: bool,
    /// The talk mode, whether that counts for nothing as the player is muted for everybody, and whether there are avatars' sounds.
    built: Option<(Option<Talk>, bool, bool)>,
    /// The page's name as it was built.
    name: &'static str,
}

impl Page {
    /// Makes the lists for a menu that opens now: `others` with how far away each is.
    pub fn open(&mut self, controls: &Controls, others: impl Iterator<Item = (PlayerId, f32)>) {
        self.others.clear();
        self.numbering = controls.hearing.as_ref().map_or(0, |h| h.numbering());
        self.others.extend(others.map(|(player, away)| Other {
            player,
            who: (controls.net.as_ref()).and_then(|n| Some(n.players.get(&player)?.who)),
            named: false,
            away,
            talking: false,
            muted: false,
            hidden: false,
            blocking: false,
            refused: false,
            gone: false,
        }));
        (self.others).sort_by(|a, b| a.away.total_cmp(&b.away).then(a.player.cmp(&b.player)));
        self.looking = controls.devices.as_ref().map(|d| std::thread::spawn(d.list()));
        self.built = None;
    }

    /// Lets go of the talk control.
    pub fn release(&mut self) {
        self.talk = false;
    }

    /// The menu is closed: nobody is listed until it opens again.
    pub fn close(&mut self) {
        self.release();
        self.others.clear();
    }

    /// Notes what the page depends on; whether it has to be built again. Talks while the control for it is held.
    pub fn refresh(&mut self, controls: &mut Controls) -> bool {
        controls.input.talk |= self.talk;
        let mut changed = false;
        if self.looking.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(Ok([outputs, inputs])) = self.looking.take().map(JoinHandle::join)
        {
            changed = (&outputs, &inputs) != (&self.outputs, &self.inputs);
            (self.outputs, self.inputs) = (outputs, inputs);
        }
        for other in &mut self.others {
            let mut now = *other;
            if let (Some(voice), Some(hearing)) = (&controls.voice, &controls.hearing)
                && hearing.numbering() == self.numbering
            {
                now.talking = voice.speaking(now.player).is_some_and(|s| s.talking);
                now.muted = hearing.other(now.player).muted;
                now.hidden = (controls.safety.as_ref())
                    .is_some_and(|s| s.unseen(now.player) || now.who.is_some_and(|w| s.hides(w)));
                now.named = (controls.names.as_ref()).is_some_and(|n| now.who.is_some_and(|w| n.of(w).is_some()));
            }
            // By who it is, so also without a voice and after the node numbered anew.
            if let Some(who) = now.who {
                let safety = controls.safety.as_ref();
                now.blocking = safety.is_some_and(|s| s.blocking(who));
                now.refused = safety.is_some_and(|s| s.refused(who));
                now.gone = (controls.net.as_ref()).is_some_and(|n| n.players.values().all(|r| r.who != who));
            }
            changed |= now != *other;
            *other = now;
        }
        let name = controls.name();
        changed |= std::mem::replace(&mut self.name, name) != name;
        let talk = controls.voice.as_ref().map(|v| v.talk());
        let built = Some((talk, controls.silenced(), controls.sounds.is_some()));
        if self.built != built {
            self.built = built;
            self.talk = false;
            changed = true;
        }
        changed
    }

    /// The page's control for the root, its entries from `first` on; `None` in a client that plays nothing.
    pub fn build(&self, first: EntryIndex, controls: &Controls) -> Option<Control> {
        controls.hearing.as_ref()?;
        let toggle =
            |name: &str, entry, value: usize| control(name, ControlKind::Toggle, Some(first + entry), value as f32);
        let dial = |name: &str, entry| Control {
            sub_parameters: vec![Some(first + entry)],
            ..control(name, ControlKind::RadialPuppet, None, 0.0)
        };
        let sub = |name: &str, controls| control(name, ControlKind::SubMenu(Menu { controls }), None, 0.0);
        let devices = |entry, devices: &[Device]| {
            let names = std::iter::once("Default").chain(devices.iter().map(|d| d.name.as_str()));
            (names.zip(1..).map(|(name, i)| toggle(name, entry, i))).collect::<Vec<_>>()
        };
        // Pages of players, the last first, as each holds the next.
        let others: Vec<Control> = (self.others.iter().zip((OTHERS..).step_by(EACH as usize)))
            .map(|(o, entry)| {
                let talking = if o.talking { ", talking" } else { "" };
                let muted = if o.muted { ", muted" } else { "" };
                let known = o.who.and_then(|w| controls.names.as_ref()?.of(w));
                let who = known.map_or_else(|| format!("Player {}", o.player.0), String::from);
                let hidden = if o.hidden { ", hidden" } else { "" };
                let gone = if o.gone { ", gone" } else { "" };
                let name = format!("{who}, {:.0} m{talking}{muted}{hidden}{gone}", o.away);
                let mut set = vec![toggle("Mute", entry, 1), dial("Volume", entry + 1)];
                if o.who.is_some() && controls.safety.is_some() {
                    set.push(toggle("Hide avatar", entry + 2, 1));
                }
                if o.who.is_some() && controls.safety.as_ref().is_some_and(|s| s.can_block()) {
                    // Last, and behind a second button, so that one press blocks nobody.
                    let yes = control("Yes, block", ControlKind::Button, Some(first + entry + 3), 1.0);
                    let name = match (o.blocking, o.refused) {
                        (true, _) => "Blocking ...",
                        (false, true) => "Block (failed)",
                        (false, false) => "Block",
                    };
                    set.push(sub(name, vec![yes]));
                }
                sub(&name, set)
            })
            .collect();
        let players = others.chunks(PLAYERS).rev().fold(Vec::new(), |further, page| {
            let more = (!further.is_empty()).then(|| sub("More", further));
            page.iter().cloned().chain(more).collect()
        });
        let talk = controls.voice.as_ref().map(|v| v.talk());
        let mut page = Vec::new();
        if !players.is_empty() {
            page.push(sub("Players", players));
        }
        if talk.is_some() {
            let modes = MODES.iter().zip(1..).map(|((_, name), i)| toggle(name, MODE, i));
            let microphones = devices(MICROPHONE, &self.inputs);
            let parts = [
                sub("Which one", microphones),
                toggle("Echo cancellation", ECHO, 1),
                toggle("Noise suppression", NOISE, 1),
                toggle("Automatic gain", GAIN, 1),
            ];
            page.push(sub("Microphone", modes.chain(parts).collect()));
        }
        if controls.devices.is_some() {
            page.push(sub("Speakers", devices(SPEAKERS, &self.outputs)));
        }
        page.push(dial("Volume", VOLUME));
        if controls.sounds.is_some() {
            page.push(dial("Avatar sounds", SOUNDS));
        }
        page.push(toggle("Earmuffs", EARMUFFS, 1));
        // Last, as they come and go with the talk mode while the pages before are open.
        match talk.filter(|_| !controls.silenced()) {
            Some(Talk::Push) => page.push(control("Talk", ControlKind::Button, Some(first + TALK), 1.0)),
            Some(Talk::Open) => page.push(toggle("Mute me", MUTE, 1)),
            Some(Talk::Off) | None => {}
        }
        Some(sub(controls.name(), page))
    }

    /// Appends the values of the page's entries.
    pub fn fill(&self, params: &mut Vec<f32>, controls: &Controls) {
        let Some(hearing) = &controls.hearing else {
            return;
        };
        let flag = |b: bool| f32::from(u8::from(b));
        // 1 is the default device; one that is not in the list is not marked.
        let chosen = |device: Option<&Device>, list: &[Device]| match device {
            None => 1.0,
            Some(d) => list.iter().position(|l| l.id == d.id).map_or(0.0, |i| i as f32 + 2.0),
        };
        let voice = controls.voice.as_ref();
        let parts = voice.map_or(Parts::NONE, |v| v.parts());
        let mode = voice.and_then(|v| MODES.iter().position(|m| m.0 == v.talk()));
        params.extend([
            flag(self.talk),
            flag(voice.is_some_and(|v| v.muted())),
            hearing.volume(),
            controls.sounds.as_ref().map_or(0.0, |s| s.volume),
            flag(hearing.earmuffs),
            mode.map_or(0.0, |i| i as f32 + 1.0),
            chosen(voice.and_then(|v| v.device()), &self.inputs),
            chosen(controls.devices.as_ref().and_then(|d| d.chosen()), &self.outputs),
            flag(parts.echo),
            flag(parts.noise),
            flag(parts.gain),
        ]);
        for listed in &self.others {
            let other = hearing.other(listed.player);
            let safety = controls.safety.as_ref();
            let hides = safety.is_some_and(|s| listed.who.is_some_and(|w| s.hides(w)));
            params.extend([flag(other.muted), other.volume / LOUDEST, flag(hides), 0.0]);
        }
    }

    /// Sets entry `entry` of the page to `v`.
    pub fn apply(&mut self, entry: EntryIndex, v: f32, controls: &mut Controls) {
        let on = v != 0.0;
        // Of several of which one is on, pressing that one again gives 0: it stays.
        let picked = (v as usize).checked_sub(1);
        let device = |list: &[Device]| match picked? {
            0 => Some(None),
            i => list.get(i - 1).cloned().map(Some),
        };
        match entry {
            TALK => self.talk = on,
            MUTE => controls.voice.iter_mut().for_each(|voice| voice.mute(on)),
            VOLUME => controls.hearing.iter_mut().for_each(|h| h.set_volume(v)),
            SOUNDS => controls.sounds.iter_mut().for_each(|s| s.volume = v),
            EARMUFFS => controls.hearing.iter_mut().for_each(|h| h.earmuffs = on),
            MODE => {
                if let (Some(voice), Some((mode, _))) = (&mut controls.voice, picked.and_then(|i| MODES.get(i))) {
                    voice.set_talk(*mode);
                }
            }
            MICROPHONE => {
                if let (Some(voice), Some(device)) = (&mut controls.voice, device(&self.inputs)) {
                    voice.choose(device);
                }
            }
            ECHO | NOISE | GAIN => {
                if let Some(voice) = &mut controls.voice {
                    let mut parts = voice.parts();
                    match entry {
                        ECHO => parts.echo = on,
                        NOISE => parts.noise = on,
                        _ => parts.gain = on,
                    }
                    voice.process(parts);
                }
            }
            SPEAKERS => {
                if let (Some(devices), Some(device)) = (&mut controls.devices, device(&self.outputs)) {
                    devices.choose(device);
                }
            }
            _ => {
                let (k, which) = ((entry - OTHERS) / EACH, (entry - OTHERS) % EACH);
                let Some(listed) = self.others.get(k as usize) else {
                    return;
                };
                if which >= 2 {
                    // By who it is, so also after the node numbered anew.
                    if let (Some(safety), Some(who)) = (&mut controls.safety, listed.who) {
                        if which == 2 {
                            safety.hide(who, on);
                        } else if on {
                            safety.block(who);
                        }
                    }
                } else if let Some(hearing) = &mut controls.hearing
                    && hearing.numbering() == self.numbering
                {
                    let other = hearing.other_mut(listed.player);
                    if which == 1 {
                        other.volume = v * LOUDEST;
                    } else {
                        other.muted = on;
                    }
                }
            }
        }
    }
}
