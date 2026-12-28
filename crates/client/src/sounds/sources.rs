//! What an avatar's audio sources are doing (design doc §13, ADR 0169): started, changed and stopped by the animator's audio
//! events, by scripts and by their nodes' activity in every island step, whether or not anyone hears them.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use civbb_anim::action::AudioEvent;
use civbb_anim::on;
use civbb_audio::RATE;
use civbb_audio::clip::{Clip, SPEEDS};
use civbb_format::animator::AudioProperty;
use civbb_format::audio::{AudioClipIndex, AudioSource, AudioSourceIndex, Rolloff};
use civbb_format::hierarchy::NodeIndex;
use civbb_format::math::Vec3;

use super::doppler::Doppler;

/// For how long an ended clip is still handed on, in seconds: what is queued of it has to be heard.
const TAIL: f64 = 0.25;

/// Events and one-shots of scripts waiting for the next step; more are dropped.
const CUES: usize = 256;
/// Sounds beside the sources' own at once; the oldest goes.
const SHOTS: usize = 32;

/// What a sound at a point plays by: Unity's default source. No Doppler here.
static POINT: AudioSource = AudioSource {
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
    max_distance: 500.0,
    doppler: 0.0,
};

/// The state of an avatar's sources, in the document's order; the one-shots beside them, oldest first; and what
/// scripts want of the next step.
#[derive(Default)]
pub(crate) struct Sources(Vec<State>, Vec<Shot>, Vec<Cue>);

/// A sound that plays once, beside what any source plays (#351).
struct Shot {
    play: Play,
    clip: AudioClipIndex,
    /// Times its source's volume, where it has one.
    volume: f32,
    from: From,
}

#[derive(Clone, Copy)]
enum From {
    /// With this source's settings, for as long as it is enabled and its node active.
    Source(AudioSourceIndex),
    /// From a fixed point in the world.
    Point(Vec3),
}

/// What a script wants of the next step, in the order it asked.
enum Cue {
    Event(AudioEvent),
    Shot(AudioSourceIndex, AudioClipIndex, f32),
}

struct State {
    clip: Option<AudioClipIndex>,
    volume: f32,
    pitch: f32,
    looping: bool,
    enabled: bool,
    /// It was enabled and its node active in the last step.
    active: bool,
    play: Option<Play>,
    /// Followed whether it plays or not, so that a sound of something that moves starts at the right pitch.
    doppler: Doppler,
}

#[derive(Clone, Copy)]
struct Play {
    /// Unique in the process: every start is a new one.
    id: u64,
    /// Seconds until it starts.
    wait: f32,
    /// How far into the clip, in its frames.
    at: f64,
    /// Seconds that what the listener hears of it is behind `at`, by the Doppler effect.
    behind: f64,
}

/// Where a sound comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Emitter {
    Node(NodeIndex),
    /// In the world.
    Point(Vec3),
}

/// A sound to be heard.
pub(crate) struct Playing<'a> {
    /// The settings it plays by.
    pub source: &'a AudioSource,
    pub emitter: Emitter,
    pub clip: &'a Arc<Clip>,
    /// The same for as long as it is the same sound.
    pub id: u64,
    /// The frame of the clip it is at.
    pub at: usize,
    pub volume: f32,
    /// Its pitch, shifted by the Doppler effect; within [`SPEEDS`].
    pub speed: f32,
    pub looping: bool,
}

impl Play {
    fn new(wait: f32) -> Play {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Play {
            id: NEXT.fetch_add(1, Relaxed),
            wait,
            at: 0.0,
            behind: 0.0,
        }
    }

    /// `dt` seconds later; false once it has ended.
    fn advance(&mut self, samples: f64, pitch: f64, looping: bool, dt: f32) -> bool {
        let late = dt - self.wait;
        self.wait = (-late).max(0.0);
        if late <= 0.0 {
            return true;
        }
        self.at += f64::from(late) * f64::from(RATE) * pitch;
        if looping && samples > 0.0 {
            self.at = self.at.rem_euclid(samples);
            return true;
        }
        self.at >= 0.0 && self.at <= samples + (TAIL + self.behind.max(0.0)) * f64::from(RATE) * pitch.max(0.0)
    }

    /// What the listener hears falls behind the clock by the Doppler effect: `speed` where the clock has `pitch`.
    fn lag(&mut self, pitch: f32, speed: f32, dt: f32) {
        if self.wait <= 0.0 && pitch >= SPEEDS[0] {
            self.behind += f64::from(dt) * (1.0 - f64::from(speed / pitch));
        }
    }
}

impl State {
    fn clip<'a>(&self, clips: &'a [Arc<Clip>]) -> Option<&'a Arc<Clip>> {
        clips.get(self.clip? as usize)
    }

    fn samples(&self, clips: &[Arc<Clip>]) -> f64 {
        self.clip(clips).map_or(0.0, |c| c.samples() as f64)
    }

    fn start(&mut self, wait: f32) {
        self.play = Some(Play::new(wait));
    }

    fn speed(&self, source: &AudioSource) -> f32 {
        let factor = self.doppler.factor(source.doppler * source.spatial_blend);
        (self.pitch * factor).clamp(SPEEDS[0], SPEEDS[1])
    }

    fn advance(&mut self, clips: &[Arc<Clip>], dt: f32) {
        let (samples, pitch) = (self.samples(clips), f64::from(self.pitch));
        if let Some(play) = &mut self.play
            && !play.advance(samples, pitch, self.looping, dt)
        {
            self.play = None;
        }
    }

    fn apply(&mut self, e: &AudioEvent, clips: &[Arc<Clip>]) {
        if e.stop {
            self.play = None;
        }
        // Waiting for its delay counts as playing.
        let playing = self.play.is_some_and(|p| p.at < self.samples(clips));
        let free = |if_stopped: bool| !(if_stopped && playing);
        if let Some(clip) = e.clip.filter(|s| free(s.if_stopped) && self.clip != Some(s.value)) {
            (self.clip, self.play) = (Some(clip.value), None);
        }
        if let Some(volume) = e.volume.filter(|s| free(s.if_stopped)) {
            self.volume = volume.value;
        }
        if let Some(pitch) = e.pitch.filter(|s| free(s.if_stopped)) {
            self.pitch = pitch.value;
        }
        if let Some(looping) = e.looping.filter(|s| free(s.if_stopped)) {
            self.looping = looping.value;
            // What has ended does not loop from now on.
            self.play = self.play.filter(|_| playing || !looping.value);
        }
        if let Some(wait) = e.play {
            self.start(wait);
        }
    }

    /// Takes a curve's value, within what the property may be.
    fn drive(&mut self, property: AudioProperty, value: f32) {
        if !value.is_finite() {
            return;
        }
        match property {
            AudioProperty::Volume => self.volume = value.clamp(0.0, 1.0),
            AudioProperty::Pitch => self.pitch = value.clamp(-3.0, 3.0),
            AudioProperty::Enabled => self.enabled = on(value),
        }
    }
}

impl Sources {
    pub(crate) fn new(sources: &[AudioSource]) -> Self {
        let state = |s: &AudioSource| State {
            clip: s.clip,
            volume: s.volume,
            pitch: s.pitch,
            looping: s.looping,
            enabled: s.enabled,
            active: false,
            play: None,
            doppler: Doppler::default(),
        };
        Sources(sources.iter().map(state).collect(), Vec::new(), Vec::new())
    }

    /// A script's event for the next step; one for a source that does not exist is ignored.
    pub(crate) fn queue(&mut self, event: AudioEvent) {
        self.cue(event.source, Cue::Event(event));
    }

    /// Unity's `PlayOneShot`, at the next step: `clip` once beside what `source` plays, `volume` times as loud as it.
    pub(crate) fn one_shot(&mut self, source: AudioSourceIndex, clip: AudioClipIndex, volume: f32) {
        if volume.is_finite() {
            self.cue(source, Cue::Shot(source, clip, volume));
        }
    }

    /// Unity's `PlayClipAtPoint`: `clip` once from `point`.
    pub(crate) fn play_at(&mut self, clip: AudioClipIndex, point: Vec3, volume: f32) {
        if volume.is_finite() && point.iter().all(|x| x.is_finite()) {
            self.shoot(clip, volume, From::Point(point));
        }
    }

    fn cue(&mut self, source: AudioSourceIndex, cue: Cue) {
        if (source as usize) < self.0.len() && self.2.len() < CUES {
            self.2.push(cue);
        }
    }

    fn shoot(&mut self, clip: AudioClipIndex, volume: f32, from: From) {
        if self.1.len() >= SHOTS {
            self.1.remove(0);
        }
        let play = Play::new(0.0);
        self.1.push(Shot {
            play,
            clip,
            volume,
            from,
        });
    }

    /// One island step: `dt` seconds pass, then the animator's `events` happen and what scripts queued, then the values its curves hold for
    /// `driven` properties apply over them (ADR 0263), then nodes are `active` or not.
    pub(crate) fn step(
        &mut self,
        sources: &[AudioSource],
        clips: &[Arc<Clip>],
        events: &[AudioEvent],
        driven: impl Iterator<Item = (AudioSourceIndex, AudioProperty, f32)>,
        active: &[bool],
        dt: f32,
    ) {
        for state in &mut self.0 {
            state.advance(clips, dt);
        }
        let Sources(states, shots, _) = self;
        shots.retain_mut(|shot| {
            let pitch = match shot.from {
                From::Source(i) => states[i as usize].pitch,
                From::Point(_) => POINT.pitch,
            };
            let samples = clips.get(shot.clip as usize).map_or(0.0, |c| c.samples() as f64);
            shot.play.advance(samples, f64::from(pitch), false, dt)
        });
        for e in events {
            self.0[e.source as usize].apply(e, clips);
        }
        let mut cues = std::mem::take(&mut self.2);
        for cue in cues.drain(..) {
            match cue {
                Cue::Event(e) => {
                    if e.stop {
                        // Unity's `Stop` ends the source's one-shots, too.
                        (self.1).retain(|shot| !matches!(shot.from, From::Source(i) if i == e.source));
                    }
                    self.0[e.source as usize].apply(&e, clips);
                }
                Cue::Shot(source, clip, volume) => self.shoot(clip, volume, From::Source(source)),
            }
        }
        // Keeps its room for the next ones.
        self.2 = cues;
        for (source, property, value) in driven {
            self.0[source as usize].drive(property, value);
        }
        for (state, source) in self.0.iter_mut().zip(sources) {
            let now = state.enabled && active[source.node as usize];
            let was = std::mem::replace(&mut state.active, now);
            if !state.active {
                state.play = None;
            } else if !was && source.play_on_active {
                state.start(0.0);
            }
        }
        let states = &self.0;
        self.1.retain(|shot| match shot.from {
            From::Source(i) => states[i as usize].active,
            From::Point(_) => true,
        });
    }

    /// `dt` seconds later each source is as far from the listener as `distances` say. The clips' places stay with the clock,
    /// the same for everyone; only what this listener hears is behind it or ahead (ADR 0195).
    pub(crate) fn listen(&mut self, sources: &[AudioSource], distances: impl Iterator<Item = f32>, dt: f32) {
        for ((state, source), distance) in self.0.iter_mut().zip(sources).zip(distances) {
            state.doppler.step(distance, dt);
            let (pitch, speed) = (state.pitch, state.speed(source));
            if let Some(play) = &mut state.play {
                play.lag(pitch, speed, dt);
            }
        }
        for shot in &mut self.1 {
            if let From::Source(i) = shot.from {
                let state = &self.0[i as usize];
                shot.play.lag(state.pitch, state.speed(&sources[i as usize]), dt);
            }
        }
    }

    /// The sounds there are now: the sources', then the one-shots.
    pub(crate) fn playing<'a>(
        &'a self,
        sources: &'a [AudioSource],
        clips: &'a [Arc<Clip>],
    ) -> impl Iterator<Item = Playing<'a>> {
        // Backwards, and all but still, is silent.
        let heard = move |play: &Play, clip: Option<AudioClipIndex>, pitch: f32| {
            let clip = clips.get(clip? as usize).filter(|c| c.samples() > 0)?;
            (play.wait <= 0.0 && pitch >= SPEEDS[0]).then_some((clip, play.id, play.at as usize))
        };
        let own = self.0.iter().zip(sources).filter_map(move |(state, source)| {
            let (clip, id, at) = heard(state.play.as_ref()?, state.clip, state.pitch)?;
            Some(Playing {
                source,
                emitter: Emitter::Node(source.node),
                clip,
                id,
                at,
                volume: state.volume,
                speed: state.speed(source),
                looping: state.looping,
            })
        });
        let shots = self.1.iter().filter_map(move |shot| {
            let (source, emitter, pitch, volume, speed) = match shot.from {
                From::Source(i) => {
                    let (state, source) = (&self.0[i as usize], &sources[i as usize]);
                    let speed = state.speed(source);
                    (source, Emitter::Node(source.node), state.pitch, state.volume, speed)
                }
                From::Point(at) => (&POINT, Emitter::Point(at), POINT.pitch, POINT.volume, POINT.pitch),
            };
            let (clip, id, at) = heard(&shot.play, Some(shot.clip), pitch)?;
            Some(Playing {
                source,
                emitter,
                clip,
                id,
                at,
                volume: (shot.volume * volume).clamp(0.0, 1.0),
                speed,
                looping: false,
            })
        });
        own.chain(shots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use civbb_anim::action::Setting;
    use civbb_format::audio::Rolloff;

    const SOURCE: AudioSource = AudioSource {
        enabled: true,
        node: 0,
        clip: Some(0),
        play_on_active: false,
        looping: false,
        volume: 0.5,
        pitch: 1.0,
        spatial_blend: 1.0,
        rolloff: Rolloff::Logarithmic,
        min_distance: 1.0,
        max_distance: 10.0,
        doppler: 0.0,
    };
    const NOTHING: AudioEvent = AudioEvent {
        source: 0,
        stop: false,
        clip: None,
        volume: None,
        pitch: None,
        looping: None,
        play: None,
    };
    const PLAY: AudioEvent = AudioEvent {
        play: Some(0.0),
        ..NOTHING
    };

    /// One source over clips of one and two seconds, stepped 0.1 s at a time.
    struct Rig {
        source: [AudioSource; 1],
        clips: [Arc<Clip>; 2],
        state: Sources,
        /// What curves hold, in every step.
        driven: Vec<(AudioProperty, f32)>,
    }

    impl Rig {
        fn new(source: AudioSource) -> Rig {
            let clip = |seconds| Arc::new(Clip::new(1, 0, RATE * seconds, std::iter::empty()));
            Rig {
                state: Sources::new(std::slice::from_ref(&source)),
                source: [source],
                clips: [clip(1), clip(2)],
                driven: Vec::new(),
            }
        }

        /// The sound's id, clip length and place in it in tenths of a second.
        fn step(&mut self, events: &[AudioEvent], active: bool) -> Option<(u64, usize, i32)> {
            let driven = self.driven.iter().map(|&(p, v)| (0, p, v));
            (self.state).step(&self.source, &self.clips, events, driven, &[active], 0.1);
            let p = self.state.playing(&self.source, &self.clips).next()?;
            let tenths = (p.at as f32 / RATE as f32 * 10.0).round() as i32;
            Some((p.id, p.clip.samples() / RATE as usize, tenths))
        }

        fn place(&mut self, events: &[AudioEvent]) -> Option<i32> {
            self.step(events, true).map(|(.., tenths)| tenths)
        }
    }

    fn set<T>(value: T, if_stopped: bool) -> Option<Setting<T>> {
        Some(Setting { value, if_stopped })
    }

    #[test]
    fn activity_starts_and_ends_a_sound() {
        let mut rig = Rig::new(AudioSource {
            play_on_active: true,
            looping: true,
            ..SOURCE
        });
        let (first, _, at) = rig.step(&[], true).expect("starts with its node");
        assert_eq!(at, 0);
        assert_eq!(rig.step(&[], true), Some((first, 1, 1)));
        assert_eq!(rig.step(&[], false), None);
        // From the beginning again, as another sound.
        let (second, _, at) = rig.step(&[], true).expect("starts again");
        assert!(second != first && at == 0);
        // It loops for ever.
        assert_eq!((0..25).filter_map(|_| rig.place(&[])).max(), Some(9));
        // Without `play_on_active`, activity only allows it.
        let mut rig = Rig::new(SOURCE);
        assert_eq!(rig.step(&[], true), None);
        assert_eq!(rig.step(&[PLAY], false), None);
        assert_eq!(rig.step(&[], true), None);
        assert!(rig.step(&[PLAY], true).is_some());
    }

    #[test]
    fn a_sound_ends_a_little_after_its_clip() {
        let mut rig = Rig::new(SOURCE);
        assert_eq!(rig.place(&[PLAY]), Some(0));
        let heard = (0..20).take_while(|_| rig.place(&[]).is_some()).count();
        assert_eq!(heard, 12);
        // Meanwhile it counts as stopped.
        rig.place(&[PLAY]);
        let louder = AudioEvent {
            volume: set(1.0, true),
            ..NOTHING
        };
        (0..5).for_each(|_| _ = rig.place(&[]));
        rig.place(&[louder]);
        assert_eq!(rig.state.0[0].volume, 0.5);
        (0..5).for_each(|_| _ = rig.place(&[]));
        assert!(rig.place(&[louder]).is_some());
        assert_eq!(rig.state.0[0].volume, 1.0);
        // Set to loop only now, it stays ended.
        let looping = AudioEvent {
            looping: set(true, false),
            ..NOTHING
        };
        assert_eq!(rig.place(&[looping]), None);
    }

    #[test]
    fn events_apply_in_order_and_delays_count_down() {
        let mut rig = Rig::new(SOURCE);
        let delayed = AudioEvent {
            play: Some(0.25),
            ..NOTHING
        };
        let places = [&[delayed][..], &[], &[], &[], &[]].map(|e| rig.place(e));
        // Starts at 0.25 s, so 0.05 s in at the third step.
        assert_eq!(places[..3], [None; 3]);
        assert_eq!(rig.state.0[0].play.map(|p| (p.at / 4800.0 * 10.0).round()), Some(15.0));
        // The other clip stops it, the same one does not.
        let (id, ..) = rig.step(&[], true).expect("plays");
        let choose = |clip, if_stopped| AudioEvent {
            clip: set(clip, if_stopped),
            ..NOTHING
        };
        assert_eq!(rig.step(&[choose(0, false)], true).map(|p| p.0), Some(id));
        assert_eq!(rig.step(&[choose(1, true)], true).map(|p| p.0), Some(id));
        assert_eq!(rig.step(&[choose(1, false)], true), None);
        assert_eq!(rig.step(&[PLAY], true).map(|p| (p.1, p.2)), Some((2, 0)));
        // Stop, then settings, then play, all in one event; the last of several events wins.
        let all = AudioEvent {
            stop: true,
            pitch: set(2.0, true),
            ..choose(0, true)
        };
        let again = AudioEvent { play: Some(0.0), ..all };
        assert_eq!(rig.step(&[PLAY, again], true).map(|p| (p.1, p.2)), Some((1, 0)));
        assert_eq!(rig.place(&[]), Some(2));
        assert_eq!(rig.place(&[again, all]), None);
    }

    #[test]
    fn standing_still_and_backwards_are_silent() {
        for (pitch, looping, stays) in [(0.0, false, true), (-1.0, true, true), (-1.0, false, false)] {
            let mut rig = Rig::new(AudioSource {
                pitch,
                looping,
                ..SOURCE
            });
            assert_eq!([&[PLAY][..], &[]].map(|e| rig.place(e)), [None; 2]);
            assert_eq!(rig.state.0[0].play.is_some(), stays, "{pitch} {looping}");
        }
    }

    #[test]
    fn driven_values_hold_over_events_and_are_clamped() {
        use AudioProperty::{Pitch, Volume};
        let mut rig = Rig::new(AudioSource {
            looping: true,
            ..SOURCE
        });
        rig.driven = vec![(Volume, 0.25), (Pitch, 2.0)];
        rig.place(&[PLAY]);
        let louder = AudioEvent {
            volume: set(1.0, false),
            pitch: set(0.5, false),
            ..NOTHING
        };
        assert_eq!(rig.place(&[louder]), Some(2));
        assert_eq!((rig.state.0[0].volume, rig.state.0[0].pitch), (0.25, 2.0));
        for (given, volume, pitch) in [(-9.0, 0.0, -3.0), (9.0, 1.0, 3.0)] {
            rig.driven = vec![(Volume, given), (Pitch, given)];
            rig.place(&[]);
            assert_eq!((rig.state.0[0].volume, rig.state.0[0].pitch), (volume, pitch));
        }
        // What is no number is ignored.
        rig.driven = vec![(Volume, f32::NAN), (Pitch, f32::INFINITY)];
        rig.place(&[]);
        assert_eq!((rig.state.0[0].volume, rig.state.0[0].pitch), (1.0, 3.0));
        // Standing still and backwards are silent, and a listener moving does not mind.
        for pitch in [0.0, -1.0] {
            rig.driven = vec![(Pitch, pitch)];
            assert_eq!([(); 30].map(|()| rig.place(&[])), [None; 30]);
            rig.state.listen(&rig.source, [3.0].into_iter(), 0.1);
            assert!(
                rig.state.0[0]
                    .play
                    .is_some_and(|p| p.at.is_finite() && p.behind.is_finite())
            );
        }
        rig.driven = vec![(Pitch, 1.0)];
        assert!(rig.place(&[]).is_some());
    }

    #[test]
    fn a_source_sounds_only_while_enabled() {
        use AudioProperty::Enabled;
        let mut rig = Rig::new(AudioSource {
            enabled: false,
            play_on_active: true,
            looping: true,
            ..SOURCE
        });
        assert_eq!(rig.step(&[], true), None);
        assert_eq!(rig.step(&[PLAY], true), None);
        assert!(rig.state.0[0].play.is_none());
        // Becoming enabled below an inactive node starts nothing; with its node, it does.
        rig.driven = vec![(Enabled, 1.0)];
        assert_eq!(rig.step(&[], false), None);
        assert!(rig.state.0[0].play.is_none());
        let (first, _, at) = rig.step(&[], true).expect("starts with its node");
        assert_eq!(at, 0);
        rig.driven = vec![(Enabled, 0.0)];
        assert_eq!(rig.step(&[], true), None);
        assert!(rig.state.0[0].play.is_none());
        rig.driven = vec![(Enabled, 1.0)];
        let (second, _, at) = rig.step(&[], true).expect("starts again");
        assert!(second != first && at == 0);
    }

    #[test]
    fn sources_without_clips_are_silent() {
        let mut state = Sources::new(&[SOURCE]);
        state.step(&[SOURCE], &[], &[PLAY], std::iter::empty(), &[true], 0.1);
        assert_eq!(state.playing(&[SOURCE], &[]).count(), 0);
    }

    impl Rig {
        /// Steps, then each sound's clip length in seconds, place in it in tenths, volume and where it comes from.
        fn all(&mut self, events: &[AudioEvent], active: bool) -> Vec<(usize, i32, f32, Emitter)> {
            self.step(events, active);
            let playing = self.state.playing(&self.source, &self.clips);
            let tenths = |at| (at as f32 / RATE as f32 * 10.0).round() as i32;
            let all = playing.map(|p| {
                let seconds = p.clip.samples() / RATE as usize;
                (seconds, tenths(p.at), p.volume, p.emitter)
            });
            all.collect()
        }
    }

    const ON_NODE: Emitter = Emitter::Node(0);

    #[test]
    fn a_one_shot_plays_beside_its_source() {
        let mut rig = Rig::new(SOURCE);
        rig.all(&[PLAY], true);
        rig.state.one_shot(0, 1, 0.5);
        assert_eq!(rig.all(&[], true), [(1, 1, 0.5, ON_NODE), (2, 0, 0.25, ON_NODE)]);
        // It follows the source's volume and pitch; the product is clamped.
        let quiet = AudioEvent {
            volume: set(0.2, false),
            pitch: set(2.0, false),
            ..NOTHING
        };
        rig.state.queue(quiet);
        assert_eq!(rig.all(&[], true), [(1, 2, 0.2, ON_NODE), (2, 1, 0.1, ON_NODE)]);
        assert_eq!(rig.all(&[], true)[1].1, 3);
        rig.state.one_shot(0, 1, 2.0);
        rig.state.one_shot(0, 1, f32::NAN);
        let all = rig.all(&[], true);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2].2, 2.0 * 0.2);
        rig.state.one_shot(0, 1, 99.0);
        assert_eq!(rig.all(&[], true).last().map(|s| s.2), Some(1.0));
        // What does not exist is ignored.
        rig.state.one_shot(1, 0, 1.0);
        rig.state.queue(AudioEvent { source: 1, ..PLAY });
        assert!(rig.state.2.is_empty());
        rig.all(&[], true);
    }

    #[test]
    fn a_one_shot_ends_with_its_clip_or_its_source() {
        use AudioProperty::Enabled;
        let mut rig = Rig::new(AudioSource {
            looping: true,
            ..SOURCE
        });
        rig.state.one_shot(0, 0, 1.0);
        assert_eq!(rig.all(&[], true).len(), 1);
        // A second of clip and the tail: it does not loop as its source does.
        assert_eq!((0..20).take_while(|_| !rig.all(&[], true).is_empty()).count(), 12);
        for (active, enabled) in [(false, 1.0), (true, 0.0)] {
            rig.driven = vec![(Enabled, 1.0)];
            rig.state.one_shot(0, 1, 1.0);
            assert_eq!(rig.all(&[], true).len(), 1);
            rig.driven = vec![(Enabled, enabled)];
            assert!(rig.all(&[], active).is_empty());
            // None starts then, and none comes back.
            rig.state.one_shot(0, 1, 1.0);
            assert!(rig.all(&[], active).is_empty());
            rig.driven = vec![(Enabled, 1.0)];
            assert!(rig.all(&[], true).is_empty());
        }
    }

    #[test]
    fn the_oldest_shot_goes() {
        let mut rig = Rig::new(SOURCE);
        let point = |i: usize| [i as f32, 0.0, 0.0];
        for i in 0..SHOTS + 3 {
            rig.state.play_at(0, point(i), 1.0);
        }
        let all = rig.all(&[], true);
        assert_eq!(all.len(), SHOTS);
        assert_eq!(all[0].3, Emitter::Point(point(3)));
        for _ in 0..CUES + 5 {
            rig.state.queue(PLAY);
        }
        assert_eq!(rig.state.2.len(), CUES);
    }

    #[test]
    fn a_sound_at_a_point_stays_there() {
        let mut rig = Rig::new(SOURCE);
        let at = Emitter::Point([1.0, 2.0, 3.0]);
        rig.state.play_at(0, [1.0, 2.0, 3.0], 2.0);
        rig.state.play_at(0, [f32::NAN; 3], 1.0);
        rig.state.play_at(0, [0.0; 3], f32::INFINITY);
        // Without any source that is on.
        assert_eq!(rig.all(&[], false), [(1, 1, 1.0, at)]);
        rig.state.listen(&rig.source, [9.0].into_iter(), 0.1);
        assert_eq!(rig.all(&[], false), [(1, 2, 1.0, at)]);
        assert_eq!((0..20).take_while(|_| !rig.all(&[], false).is_empty()).count(), 10);
    }

    #[test]
    fn queued_events_apply_in_order_after_the_animators() {
        let mut rig = Rig::new(SOURCE);
        let choose = |clip| AudioEvent {
            clip: set(clip, false),
            ..PLAY
        };
        rig.state.queue(choose(0));
        rig.state.queue(choose(1));
        assert_eq!(rig.step(&[choose(0)], true).map(|p| (p.1, p.2)), Some((2, 0)));
        // Once only.
        assert_eq!(rig.place(&[]), Some(1));
    }
}
