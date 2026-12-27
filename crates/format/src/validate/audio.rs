//! Validation of audio clips, sources and the state action that drives them. The clips' bytes are checked by
//! [`crate::audio::check_clips`].

use crate::audio::{Audio, AudioAction, ClipOrder, RandomRange, Rolloff};

use super::V;

/// Playback speeds.
const PITCH: [f32; 2] = [-3.0, 3.0];
/// Longest delay before a clip plays, in seconds.
const MAX_DELAY: f32 = 60.0;

impl V {
    pub(super) fn audio(&mut self, a: &Audio, nodes: usize) {
        self.cap(a.clips.len(), self.caps.audio_clips, "audio.clips");
        self.cap(a.sources.len(), self.caps.audio_sources, "audio.sources");
        for (i, c) in a.clips.iter().enumerate() {
            self.string(&c.name, || format!("audio.clips[{i}]"));
        }
        for (i, s) in a.sources.iter().enumerate() {
            let p = || format!("audio.sources[{i}]");
            self.index(s.node as usize, nodes, p, "node");
            if let Some(c) = s.clip {
                self.index(c as usize, a.clips.len(), p, "clip");
            }
            for (what, v, [min, max]) in [
                ("volume", s.volume, [0.0, 1.0]),
                ("pitch", s.pitch, PITCH),
                ("spatial_blend", s.spatial_blend, [0.0, 1.0]),
                ("doppler", s.doppler, [0.0, 5.0]),
                ("min_distance", s.min_distance, [0.0, f32::MAX]),
                ("max_distance", s.max_distance, [s.min_distance, f32::MAX]),
            ] {
                self.within(v, min, max, p, what);
            }
            if let Rolloff::Curve { points } = &s.rolloff {
                let cap = self.caps.graded_points;
                self.ensure(
                    (1..=cap).contains(&points.len()),
                    p,
                    format!("curve without 1 to {cap} points"),
                );
                self.ensure(
                    points.as_flattened().iter().all(|x| (0.0..=1.0).contains(x)),
                    p,
                    "curve point outside 0 to 1",
                );
                self.ensure(
                    points.windows(2).all(|w| w[0][0] < w[1][0]),
                    p,
                    "curve points not in ascending distance",
                );
            }
        }
    }

    /// `entries` is the number of state entries.
    pub(super) fn audio_action(&mut self, x: &AudioAction, a: &Audio, entries: usize, path: impl Fn() -> String) {
        self.index(x.source as usize, a.sources.len(), &path, "audio source");
        if let Some(c) = &x.clip {
            let cap = self.caps.audio_clips;
            self.ensure(
                (1..=cap).contains(&c.clips.len()),
                &path,
                format!("a choice without 1 to {cap} audio clips"),
            );
            for &i in &c.clips {
                self.index(i as usize, a.clips.len(), &path, "audio clip");
            }
            if let ClipOrder::Entry { entry } = c.order {
                self.index(entry as usize, entries, &path, "entry");
            }
        }
        for (what, range, [min, max]) in [("volume", x.volume, [0.0, 1.0]), ("pitch", x.pitch, PITCH)] {
            if let Some(RandomRange { min: a, max: b, .. }) = range {
                self.within(a, min, max, &path, what);
                self.within(b, a, max, &path, what);
            }
        }
        self.within(x.delay, 0.0, MAX_DELAY, &path, "delay");
    }

    /// `v` is a number from `min` to `max`.
    fn within(&mut self, v: f32, min: f32, max: f32, path: impl FnOnce() -> String, what: &str) {
        self.ensure(v >= min && v <= max, path, format!("{what} {v} outside {min} to {max}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animator::{Action, AudioProperty, Target};
    use crate::audio::AudioSource;
    use crate::testutil::sample_avatar;
    use crate::{Caps, Document, validate};

    /// One mutation per rule on audio sources, clips and the action; each error names the part.
    #[test]
    fn audio_is_checked() {
        fn action(a: &mut Document) -> &mut AudioAction {
            let s = &mut a.animator.as_mut().unwrap().layers[0].state_machine.states[1];
            match s.actions.last_mut() {
                Some(Action::Audio(x)) => x,
                _ => unreachable!("the sample's last action is audio"),
            }
        }
        type Source = fn(&mut AudioSource);
        let sources: &[(&str, Source)] = &[
            ("node index 40", |s| s.node = 40),
            ("clip index 1", |s| s.clip = Some(1)),
            ("volume 1.5", |s| s.volume = 1.5),
            ("pitch NaN", |s| s.pitch = f32::NAN),
            ("spatial_blend -1", |s| s.spatial_blend = -1.0),
            ("doppler 6", |s| s.doppler = 6.0),
            ("min_distance -1", |s| s.min_distance = -1.0),
            ("max_distance 0.5", |s| s.max_distance = 0.5),
            ("max_distance inf", |s| s.max_distance = f32::INFINITY),
            ("without 1 to 64 points", |s| {
                s.rolloff = Rolloff::Curve { points: vec![] }
            }),
            ("curve point outside", |s| {
                s.rolloff = Rolloff::Curve {
                    points: vec![[0.0, f32::NAN]],
                }
            }),
            ("not in ascending distance", |s| {
                s.rolloff = Rolloff::Curve {
                    points: vec![[0.5, 1.0], [0.5, 0.0]],
                }
            }),
        ];
        let expect = |a: &Document, path: &str, problem: &str| {
            let errors = validate(a, &Caps::default(), |_| true).expect_err(problem);
            let found = errors.iter().any(|e| e.path == path && e.problem.contains(problem));
            assert!(found, "{path}: {problem}: {errors:?}");
        };
        let mut a = sample_avatar();
        let curve = &mut a.clips[0].curves[0];
        curve.target = Target::Audio {
            source: 9,
            property: AudioProperty::Volume,
        };
        expect(&a, "clips[0].curves[0]", "audio source index 9");
        for (problem, mutate) in sources {
            let mut a = sample_avatar();
            mutate(&mut a.audio.sources[0]);
            expect(&a, "audio.sources[0]", problem);
        }
        type Change = fn(&mut AudioAction);
        let actions: &[(&str, Change)] = &[
            ("audio source index 1", |x| x.source = 1),
            ("audio clip index 9", |x| x.clip.as_mut().unwrap().clips[0] = 9),
            ("a choice without", |x| x.clip.as_mut().unwrap().clips.clear()),
            ("a choice without", |x| x.clip.as_mut().unwrap().clips = vec![0; 257]),
            ("entry index 9", |x| {
                x.clip.as_mut().unwrap().order = ClipOrder::Entry { entry: 9 }
            }),
            ("volume 0.25 outside 0.5", |x| x.volume.as_mut().unwrap().max = 0.25),
            ("pitch 4", |x| {
                x.pitch = Some(RandomRange {
                    min: 1.0,
                    max: 4.0,
                    if_stopped: false,
                })
            }),
            ("delay 61", |x| x.delay = 61.0),
        ];
        for (problem, mutate) in actions {
            let mut a = sample_avatar();
            mutate(action(&mut a));
            expect(&a, "animator.layers[0].states[1]", problem);
        }
        for (caps, path) in [
            (
                Caps {
                    audio_clips: 0,
                    ..Caps::default()
                },
                "audio.clips",
            ),
            (
                Caps {
                    audio_sources: 0,
                    ..Caps::default()
                },
                "audio.sources",
            ),
            (
                Caps {
                    audio_actions: 0,
                    ..Caps::default()
                },
                "total audio actions",
            ),
        ] {
            let errors = validate(&sample_avatar(), &caps, |_| true).unwrap_err();
            assert!(errors.iter().any(|e| e.path == path), "{path}: {errors:?}");
        }
        let clip = sample_avatar().audio.clips[0].blob;
        let errors = validate(&sample_avatar(), &Caps::default(), |id| id != clip).unwrap_err();
        assert!(errors.iter().any(|e| e.path == "audio.clips[0]"), "{errors:?}");
    }
}
