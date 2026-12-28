//! Avatars' sounds (design doc §13, ADR 0169): each frame picks the ones the listener hears best, within the limits per avatar
//! and for all, and a thread of its own decodes those into the mixer.

mod doppler;
pub(crate) mod sources;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use bevy_ecs::prelude::*;
use civbb_audio::clip::{Clip, Player, Sound};
use civbb_audio::mixer::{Control, SOURCES, Source};
use civbb_audio::spatial::Place;
use civbb_core::math::{dot, length, sub};
use civbb_core::schedule::Dt;
use civbb_format::audio::{AudioSource, Rolloff};
use civbb_format::math::Vec3;

use crate::extract::Camera;
use crate::frame::Shows;
use crate::hearing::Hearing;
use crate::island::Island;
use crate::net::remote::RemotePlayer;
use crate::player::{self, WorldRules};
use crate::voice;
use crate::vr::HeadsetPoses;

/// Sounds of one avatar heard at once.
pub const PER_AVATAR: usize = 4;
/// Sounds of the world heard at once: it has the whole room.
pub const PER_WORLD: usize = 8;
/// Sounds of all avatars heard at once.
pub const TOTAL: usize = 16;
/// Mixer sources all avatars' sounds may hold: those heard, and what still fades out. The rest is for voices.
pub const MIXED: usize = 24;
const _: () = assert!(TOTAL < MIXED && MIXED < SOURCES);
/// How much louder than a sound heard already another has to be to take its place.
const HOLD: f32 = 1.5;
/// Closer than this to the ear, in metres, a sound comes more and more from straight ahead, as its direction means little.
const NEAR: f32 = 0.25;
/// How often the thread fills the mixer's sources.
const WAKE: Duration = Duration::from_millis(10);
/// A sound first seen by the thread less than this far in, 0.1 s, plays from its beginning.
const LATE: usize = civbb_audio::RATE as usize / 10;

/// The avatars' sounds of this client. Dropped, they end.
#[derive(Resource)]
pub struct AvatarSounds {
    /// The user's volume for all of them, 0 (off) to 1.
    pub volume: f32,
    heard: Arc<Mutex<List>>,
}

/// What is to be heard, and whether it is new.
#[derive(Default)]
struct List {
    new: bool,
    sounds: Vec<Heard>,
}

struct Heard {
    /// [`sources::Playing::id`].
    id: u64,
    clip: Arc<Clip>,
    at: usize,
    spatial: f32,
    sound: Sound,
}

impl AvatarSounds {
    /// Sounds at `volume` for the mixer behind `control`, and what plays them, to be stepped every few milliseconds.
    pub fn new(control: Control, volume: f32) -> (AvatarSounds, Band) {
        let heard = Arc::<Mutex<List>>::default();
        let band = Band {
            heard: Arc::downgrade(&heard),
            control,
            wanted: Vec::new(),
            players: HashMap::new(),
            ending: Vec::new(),
        };
        (AvatarSounds { volume, heard }, band)
    }

    /// [`AvatarSounds::new`], stepped on a thread of its own.
    pub fn start(control: Control, volume: f32) -> std::io::Result<AvatarSounds> {
        let (sounds, mut band) = AvatarSounds::new(control, volume);
        std::thread::Builder::new().name("civbb-sounds".into()).spawn(move || {
            while band.step() {
                std::thread::sleep(WAKE);
            }
        })?;
        Ok(sounds)
    }
}

/// What plays the sounds [`AvatarSounds`] picked.
pub struct Band {
    heard: Weak<Mutex<List>>,
    control: Control,
    wanted: Vec<Heard>,
    /// By id; `None` once all of the clip is queued.
    players: HashMap<u64, Option<Player>>,
    /// What still has something queued, faded out unless its clip came to its end.
    ending: Vec<Source>,
}

impl Band {
    /// Starts, changes, stops and feeds the players; false once the [`AvatarSounds`] are gone.
    pub fn step(&mut self) -> bool {
        let Some(heard) = self.heard.upgrade() else {
            return false;
        };
        if let Ok(mut list) = heard.try_lock()
            && std::mem::take(&mut list.new)
        {
            std::mem::swap(&mut self.wanted, &mut list.sounds);
        }
        let wanted = &self.wanted;
        for (_, player) in (self.players).extract_if(|id, _| wanted.iter().all(|w| w.id != *id)) {
            if let Some(source) = player.map(Player::into_source) {
                source.set_gain(0.0);
                self.ending.push(source);
            }
        }
        self.ending.retain(|source| source.queued() > 0);
        let callback = self.control.callback();
        for w in wanted {
            if !self.players.contains_key(&w.id) {
                if self.players.values().flatten().count() + self.ending.len() >= MIXED {
                    continue;
                }
                let at = if w.at < LATE { 0 } else { w.at };
                let Some(player) = Player::new(&mut self.control, w.clip.clone(), at, w.spatial, w.sound) else {
                    continue;
                };
                self.players.insert(w.id, Some(player));
            }
            let Some(player) = self.players.get_mut(&w.id) else {
                continue;
            };
            if let Some(p) = player {
                p.set(w.sound);
                if !p.fill(callback) {
                    self.ending.extend(player.take().map(Player::into_source));
                }
            }
        }
        true
    }

    /// Mixer sources it holds, at most [`MIXED`].
    pub fn held(&self) -> usize {
        self.players.values().flatten().count() + self.ending.len()
    }
}

/// What distance `d` leaves of `source` by its own settings.
fn rolloff(source: &AudioSource, d: f32) -> f32 {
    let (near, far) = (source.min_distance, source.max_distance);
    match &source.rolloff {
        Rolloff::Logarithmic if d > near => near / d.min(far),
        Rolloff::Linear if d > near => ((far - d) / (far - near)).max(0.0),
        Rolloff::Curve { points } => {
            let x = if d < far { d / far } else { 1.0 };
            let after = points.partition_point(|p| p[0] <= x);
            match (after.checked_sub(1).map(|i| points[i]), points.get(after)) {
                (Some([x0, y0]), Some([x1, y1])) => y0 + (y1 - y0) * (x - x0) / (x1 - x0),
                (Some([_, y]), None) | (None, Some(&[_, y])) => y,
                (None, None) => 0.0,
            }
        }
        _ => 1.0,
    }
}

/// How loud `source` is `d` metres away: by its own settings as far as it is spatial, never louder than a `voice` from there.
fn gain(source: &AudioSource, d: f32, voice: f32) -> f32 {
    let own = 1.0 + (rolloff(source, d) - 1.0) * source.spatial_blend;
    own.min(voice)
}

/// A sound that may be heard.
pub(crate) struct Ranked {
    rank: f32,
    /// Its own volume, before distance.
    volume: f32,
    heard: Heard,
}

/// Keeps the `most` first in rank.
fn best(sounds: &mut Vec<Ranked>, most: usize) {
    sounds.sort_unstable_by(|a, b| b.rank.total_cmp(&a.rank).then(a.heard.id.cmp(&b.heard.id)));
    sounds.truncate(most);
}

/// The system of `Extract` that picks what is heard of the avatars, from where the listener's head is.
pub(crate) fn sounds_system(
    sounds: Res<AvatarSounds>,
    (camera, headset, rules): (Res<Camera>, Option<Res<HeadsetPoses>>, Res<WorldRules>),
    (hearing, player, dt): (Res<Hearing>, Option<Res<player::Player>>, Res<Dt>),
    mut islands: Query<(&mut Island, Option<&RemotePlayer>), With<Shows>>,
    (mut one, mut all): (Local<Vec<Ranked>>, Local<Vec<Ranked>>),
    mut last: Local<Vec<u64>>,
) {
    let (ear, axes) = voice::head(&camera, headset.as_deref());
    let user = if sounds.volume > 0.0 {
        sounds.volume.min(1.0)
    } else {
        0.0
    };
    let own = player.and_then(|p| p.island).and_then(|e| islands.get(e).ok());
    // The player itself moves, not a camera that swings round it.
    let listener = own.map_or(ear, |(island, _)| island.head().unwrap_or(island.origin.pos));
    let own = own.and_then(|(island, _)| island.head());
    for (mut island, remote) in islands.iter_mut().filter(|_| user > 0.0) {
        island.listen(listener, dt.0);
        // A muted player's avatar is silent too. Raising a voice does not raise it.
        let user = user * remote.map_or(1.0, |r| hearing.gain(r.player).min(1.0));
        for (playing, pos) in island.sounds() {
            let way: Vec3 = sub(pos, ear);
            let d = length(way);
            let gain = playing.volume * gain(playing.source, d, hearing.distance(rules.voice, pos, ear, own));
            // Also false when something is not a number.
            if user * gain > 0.0 {
                let mut towards = axes.map(|a| dot(a, way));
                towards[2] -= (NEAR - d).max(0.0);
                let rank = user * gain * if last.contains(&playing.id) { HOLD } else { 1.0 };
                let heard = Heard {
                    id: playing.id,
                    clip: Arc::clone(playing.clip),
                    at: playing.at,
                    spatial: playing.source.spatial_blend,
                    sound: Sound {
                        looping: playing.looping,
                        speed: playing.speed,
                        gain,
                        place: Place { towards, gain: 1.0 },
                    },
                };
                one.push(Ranked {
                    rank,
                    volume: playing.volume,
                    heard,
                });
            }
        }
        // The world's island has this id (`Runtime::add_world`).
        let most = if island.id == u64::MAX { PER_WORLD } else { PER_AVATAR };
        best(&mut one, most);
        // At full volume each is as loud as a voice; together they are no louder.
        let share = user / one.iter().map(|r| r.volume).sum::<f32>().max(1.0);
        one.iter_mut().for_each(|r| r.heard.sound.gain *= share);
        all.append(&mut one);
    }
    best(&mut all, TOTAL);
    last.clear();
    last.extend(all.iter().map(|r| r.heard.id));
    let mut list = sounds.heard.lock().unwrap_or_else(PoisonError::into_inner);
    list.new = true;
    list.sounds.clear();
    list.sounds.extend(all.drain(..).map(|r| r.heard));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Runtime;
    use crate::package::{Handle, Package};
    use crate::player::{Input, Player, View};
    use civbb_audio::mixer::mixer;
    use civbb_audio::spatial::Falloff;
    use civbb_core::math::Pose;
    use civbb_format::hierarchy::HumanBone;

    #[test]
    fn a_source_fades_as_it_says_but_never_above_a_voice() {
        let mut source = AudioSource {
            enabled: true,
            node: 0,
            clip: None,
            play_on_active: false,
            looping: false,
            volume: 1.0,
            pitch: 1.0,
            spatial_blend: 1.0,
            rolloff: Rolloff::Logarithmic,
            min_distance: 1.0,
            max_distance: 8.0,
            doppler: 0.0,
        };
        let at = |s: &AudioSource| [0.5, 2.0, 4.0, 16.0].map(|d| rolloff(s, d));
        assert_eq!(at(&source), [1.0, 0.5, 0.25, 0.125]);
        source.rolloff = Rolloff::Linear;
        assert_eq!(at(&source), [1.0, 6.0 / 7.0, 4.0 / 7.0, 0.0]);
        source.rolloff = Rolloff::Curve {
            points: vec![[0.125, 1.0], [0.375, 0.5], [0.5, 0.0], [1.0, 0.25]],
        };
        assert_eq!(at(&source), [1.0, 0.75, 0.0, 0.25]);

        // Full everywhere, by its distance or by not being spatial at all.
        let voices = Falloff::default();
        let far = AudioSource {
            rolloff: Rolloff::Logarithmic,
            min_distance: 1000.0,
            max_distance: 1000.0,
            ..source.clone()
        };
        let flat = AudioSource {
            spatial_blend: 0.0,
            ..source.clone()
        };
        for d in [0.0, 1.0, 5.0, 24.0, 25.0, 100.0, f32::NAN] {
            assert_eq!([&far, &flat].map(|s| gain(s, d, voices.gain(d))), [voices.gain(d); 2]);
        }
        // Halfway between the two it fades half as much.
        source.spatial_blend = 0.5;
        assert_eq!(gain(&source, 2.0, voices.gain(2.0)), 0.875);
        // Distances of 0 do no harm.
        for rolloff in [Rolloff::Logarithmic, Rolloff::Linear, source.rolloff.clone()] {
            let none = AudioSource {
                rolloff,
                min_distance: 0.0,
                max_distance: 0.0,
                spatial_blend: 1.0,
                ..source.clone()
            };
            for d in [0.0, 1.0] {
                assert!((0.0..=1.0).contains(&gain(&none, d, voices.gain(d))));
            }
        }
    }

    /// The lean avatar with the built-in walk and a loop at full Doppler level on its hips, head and right hand.
    fn musical() -> Handle {
        musical_with(3)
    }

    /// [`musical`] with `count` loops, over the same three bones.
    fn musical_with(count: usize) -> Handle {
        let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
        let hierarchy = avatar.hierarchy.clone();
        let humanoid = (avatar.avatar_mut().and_then(|a| a.humanoid.as_mut())).expect("a humanoid");
        humanoid.muscle_frames = civbb_anim::frames::derive(&hierarchy, humanoid);
        let nodes = [HumanBone::Hips, HumanBone::Head, HumanBone::RightHand].map(|b| humanoid.node(b).expect("bone"));
        let source = |node| AudioSource {
            enabled: true,
            node,
            clip: Some(0),
            play_on_active: true,
            looping: true,
            volume: 1.0,
            pitch: 1.0,
            spatial_blend: 1.0,
            rolloff: Rolloff::Logarithmic,
            min_distance: 1.0,
            max_distance: 10.0,
            doppler: 1.0,
        };
        avatar.audio.sources = nodes.into_iter().cycle().take(count).map(source).collect();
        civbb_anim::defaults::apply(&mut avatar);
        let clip = Arc::new(Clip::new(1, 0, 4800, std::iter::empty()));
        Package::sounding(avatar, Vec::new(), vec![clip], None)
    }

    /// How far each source of the `k`th avatar is off its pitch, in cents.
    fn shifts(runtime: &Runtime, k: usize) -> Vec<f32> {
        let speeds = runtime.islands()[k].sounds().map(|(p, _)| 1200.0 * p.speed.log2());
        speeds.collect()
    }

    #[test]
    fn a_world_is_heard_with_more_sounds_than_an_avatar() {
        let package = musical_with(10);
        for (id, heard) in [(0, PER_AVATAR), (u64::MAX, PER_WORLD)] {
            let mut runtime = Runtime::default();
            runtime.add_sounds(AvatarSounds::new(mixer().0, 1.0).0);
            runtime.spawn_package(&package, id, false, Pose::IDENTITY);
            runtime.step(1.0 / 90.0);
            let list = runtime.world.resource::<AvatarSounds>().heard.lock();
            assert_eq!(list.expect("not poisoned").sounds.len(), heard, "{id}");
        }
    }

    #[test]
    fn the_players_own_music_and_a_swinging_camera_do_not_wobble() {
        let package = musical();
        for view in [View::First, View::Third] {
            let mut runtime = Runtime::default();
            runtime.add_player();
            runtime.add_sounds(AvatarSounds::new(mixer().0, 1.0).0);
            let own = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
            let other = Pose {
                pos: [3.0, 0.0, 0.0],
                ..Pose::IDENTITY
            };
            runtime.spawn_package(&package, 1, false, other);
            let mut player = runtime.world.resource_mut::<Player>();
            (player.island, player.view) = (Some(own), view);
            // Stands and looks about, 3 m from the other; then walks, runs, teleports and stops, still looking about.
            let (mut most, mut others) = ([0.0f32; 3], 0.0f32);
            for frame in 0..900 {
                let mut input = runtime.world.resource_mut::<Input>();
                input.look = [if frame / 30 % 2 == 0 { 0.1 } else { -0.1 }, 0.0];
                input.forward = if (270..800).contains(&frame) { 1.0 } else { 0.0 };
                input.run = frame > 500;
                if frame == 650 {
                    runtime.world.resource_mut::<Player>().pos = [-2.0, 0.0, 1.0];
                }
                runtime.step(1.0 / 90.0);
                for (most, shift) in most.iter_mut().zip(shifts(&runtime, 0)) {
                    *most = most.max(shift.abs());
                }
                if frame < 270 {
                    others = shifts(&runtime, 1).into_iter().fold(others, |a, b| a.max(b.abs()));
                }
            }
            eprintln!("{view:?}: own {most:.2?} cents, the other's {others:.2}");
            assert!(most[0] < 3.0 && most[1] < 0.1 && most[2] < 6.0, "{most:?}");
            assert!(others < 1.0, "{others}");
        }
    }
}
