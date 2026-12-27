//! What an avatar's audio sources are doing (design doc §13, ADR 0169): started, changed and stopped by the animator's audio
//! events and by their nodes' activity in every island step, whether or not anyone hears them.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use civbb_anim::action::AudioEvent;
use civbb_anim::on;
use civbb_audio::RATE;
use civbb_audio::clip::{Clip, SPEEDS};
use civbb_format::animator::AudioProperty;
use civbb_format::audio::{AudioClipIndex, AudioSource, AudioSourceIndex};

use super::doppler::Doppler;

/// For how long an ended clip is still handed on, in seconds: what is queued of it has to be heard.
const TAIL: f64 = 0.25;

/// The state of an avatar's sources, in the document's order.
#[derive(Default)]
pub(crate) struct Sources(Vec<State>);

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

/// A source with a sound to be heard.
pub(crate) struct Playing<'a> {
    pub source: &'a AudioSource,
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

impl State {
    fn clip<'a>(&self, clips: &'a [Arc<Clip>]) -> Option<&'a Arc<Clip>> {
        clips.get(self.clip? as usize)
    }

    fn samples(&self, clips: &[Arc<Clip>]) -> f64 {
        self.clip(clips).map_or(0.0, |c| c.samples() as f64)
    }

    fn start(&mut self, wait: f32) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        self.play = Some(Play {
            id: NEXT.fetch_add(1, Relaxed),
            wait,
            at: 0.0,
            behind: 0.0,
        });
    }

    fn speed(&self, source: &AudioSource) -> f32 {
        let factor = self.doppler.factor(source.doppler * source.spatial_blend);
        (self.pitch * factor).clamp(SPEEDS[0], SPEEDS[1])
    }

    fn advance(&mut self, clips: &[Arc<Clip>], dt: f32) {
        let (samples, pitch) = (self.samples(clips), f64::from(self.pitch));
        let Some(play) = &mut self.play else { return };
        let late = dt - play.wait;
        play.wait = (-late).max(0.0);
        if late <= 0.0 {
            return;
        }
        play.at += f64::from(late) * f64::from(RATE) * pitch;
        if self.looping && samples > 0.0 {
            play.at = play.at.rem_euclid(samples);
        } else if play.at < 0.0 || play.at > samples + (TAIL + play.behind.max(0.0)) * f64::from(RATE) * pitch.max(0.0)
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
        Sources(sources.iter().map(state).collect())
    }

    /// One island step: `dt` seconds pass, then the animator's `events` happen, then the values its curves hold for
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
        for e in events {
            self.0[e.source as usize].apply(e, clips);
        }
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
    }

    /// `dt` seconds later each source is as far from the listener as `distances` say. The clips' places stay with the clock,
    /// the same for everyone; only what this listener hears is behind it or ahead (ADR 0195).
    pub(crate) fn listen(&mut self, sources: &[AudioSource], distances: impl Iterator<Item = f32>, dt: f32) {
        for ((state, source), distance) in self.0.iter_mut().zip(sources).zip(distances) {
            state.doppler.step(distance, dt);
            let share = f64::from(state.speed(source) / state.pitch);
            if let Some(play) = state
                .play
                .as_mut()
                .filter(|p| p.wait <= 0.0 && state.pitch >= SPEEDS[0])
            {
                play.behind += f64::from(dt) * (1.0 - share);
            }
        }
    }

    /// The sources that sound now.
    pub(crate) fn playing<'a>(
        &'a self,
        sources: &'a [AudioSource],
        clips: &'a [Arc<Clip>],
    ) -> impl Iterator<Item = Playing<'a>> {
        self.0.iter().zip(sources).filter_map(|(state, source)| {
            let play = state.play.filter(|p| p.wait <= 0.0)?;
            // Backwards, and all but still, is silent.
            (state.pitch >= SPEEDS[0]).then_some(Playing {
                source,
                clip: state.clip(clips).filter(|c| c.samples() > 0)?,
                id: play.id,
                at: play.at as usize,
                volume: state.volume,
                speed: state.speed(source),
                looping: state.looping,
            })
        })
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
}
