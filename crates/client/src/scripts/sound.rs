//! What a world's scripts do to its sounds, handed to the island's audio sources (#351).

use civbb_anim::action::{AudioEvent, Setting};
use civbb_script_host::{Deed, Property, Target, Value};

use super::scene::Listed;
use crate::island::Island;

/// Said for a source that a script finds and the package does not have.
pub(super) const NO_SOURCE: &str = "an audio source the world came without";

fn set<T>(value: T) -> Option<Setting<T>> {
    Some(Setting {
        value,
        if_stopped: false,
    })
}

/// The written values of audio sources, then the deeds in their order: a script that gives a source a clip and plays it
/// in one frame hears that clip. What cannot be heard is given to `say`.
pub(super) fn hear(
    listed: &Listed,
    island: &mut Island,
    changes: &[(Target, Value)],
    deeds: &[Deed],
    mut say: impl FnMut(&'static str),
) {
    let mut tell = |island: &mut Island, node: u32, event: AudioEvent| match island.audio_source(node) {
        Some(source) => island.sound_event(AudioEvent { source, ..event }),
        None => say(NO_SOURCE),
    };
    let nothing = AudioEvent {
        source: 0,
        stop: false,
        clip: None,
        volume: None,
        pitch: None,
        looping: None,
        play: None,
    };
    for (target, value) in changes {
        let &Target::Property(node, property) = target else {
            continue;
        };
        let event = match (property, value) {
            (Property::AudioVolume, &Value::Number(v)) => AudioEvent {
                volume: set(v.clamp(0.0, 1.0)),
                ..nothing
            },
            (Property::AudioPitch, &Value::Number(v)) => AudioEvent {
                pitch: set(v.clamp(-3.0, 3.0)),
                ..nothing
            },
            (Property::AudioLoop, &Value::Number(v)) => AudioEvent {
                looping: set(v != 0.0),
                ..nothing
            },
            (Property::AudioClip, &Value::Asset(clip)) => match clip.and_then(|c| listed.clip(c)) {
                Some(clip) => AudioEvent {
                    clip: set(clip),
                    ..nothing
                },
                None => AudioEvent { stop: true, ..nothing },
            },
            _ => continue,
        };
        tell(island, node, event);
    }
    for deed in deeds {
        match *deed {
            Deed::Play(node) => {
                let play = Some(0.0);
                tell(island, node, AudioEvent { play, ..nothing });
            }
            Deed::Stop(node) => tell(island, node, AudioEvent { stop: true, ..nothing }),
            Deed::OneShot { object, clip, volume } => match (island.audio_source(object), listed.clip(clip)) {
                (Some(source), Some(clip)) => island.one_shot(source, clip, volume),
                (None, _) => tell(island, object, nothing),
                (_, None) => {}
            },
            Deed::PlayAt { clip, at, volume } => {
                if let Some(clip) = listed.clip(clip) {
                    // From Unity's axes, as `mirrored` does.
                    island.play_at(clip, [-at[0], at[1], at[2]], volume);
                }
            }
            // None of these is a sound.
            Deed::RenderProbe(_) | Deed::Pulse { .. } | Deed::Drop(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use civbb_audio::RATE;
    use civbb_audio::clip::Clip;
    use civbb_core::Counters;
    use civbb_core::math::Pose;
    use civbb_format::audio::{AudioSource, Rolloff};
    use civbb_format::math::Vec3;
    use civbb_format::world::{Asset, Scripts, World};
    use civbb_format::{BlobId, Role};

    use super::*;
    use crate::island::Model;

    /// The corpus world with a source for clip 0 on its root, clips of 1 and 2 s, and both, the second first, in its list.
    fn world() -> (Listed, Island) {
        let mut world = civbb_corpus::world();
        world.audio.sources = vec![AudioSource {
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
        }];
        let mut scripts = Scripts::new(BlobId::of(b"module"));
        scripts.assets = vec![Asset::Clip(1), Asset::Clip(0)];
        world.role = Role::World(World {
            scripts: Some(scripts),
            ..World::default()
        });
        let clip = |s| Arc::new(Clip::new(1, 0, RATE * s, std::iter::empty()));
        let model = Model::new(&world).with_clips(vec![clip(1), clip(2)]);
        let island = Island::new(Arc::new(model), u64::MAX, false, Pose::IDENTITY);
        (Listed::of(&world).0, island)
    }

    /// What sounds a step after `changes` and `deeds`: the clip's seconds, the volume and where.
    fn after(
        (listed, island): &mut (Listed, Island),
        changes: &[(Target, Value)],
        deeds: &[Deed],
    ) -> Vec<(usize, f32, Vec3)> {
        hear(listed, island, changes, deeds, |what| panic!("{what}"));
        island.step(0.01, &mut Counters::default());
        let heard = island.sounds();
        heard
            .map(|(p, at)| (p.clip.samples() / RATE as usize, p.volume, at))
            .collect()
    }

    #[test]
    fn a_source_gets_its_values_before_it_plays() {
        let mut world = world();
        assert_eq!(after(&mut world, &[], &[]), []);
        let of = |p, v| (Target::Property(0, p), v);
        let changes = [
            of(Property::AudioVolume, Value::Number(7.0)),
            of(Property::AudioClip, Value::Asset(Some(0))),
        ];
        assert_eq!(after(&mut world, &changes, &[Deed::Play(0)]), [(2, 1.0, [0.0; 3])]);
        assert_eq!(after(&mut world, &[], &[Deed::Stop(0)]), []);
        assert_eq!(after(&mut world, &[], &[Deed::Play(0)]).len(), 1);
        let none = [of(Property::AudioClip, Value::Asset(None))];
        assert_eq!(after(&mut world, &none, &[]), []);
    }

    #[test]
    fn one_shots_and_sounds_at_points_are_heard_where_they_are() {
        let mut world = world();
        let shot = Deed::OneShot {
            object: 0,
            clip: 0,
            volume: 0.5,
        };
        let at = Deed::PlayAt {
            clip: 1,
            at: [3.0, 1.0, 2.0],
            volume: 1.0,
        };
        let mut heard = after(&mut world, &[], &[shot, at]);
        heard.sort_by_key(|h| h.0);
        assert_eq!(heard, [(1, 1.0, [-3.0, 1.0, 2.0]), (2, 0.25, [0.0; 3])]);
        // `Stop` ends the source's one-shots, not what sounds elsewhere.
        assert_eq!(after(&mut world, &[], &[Deed::Stop(0)]).len(), 1);
    }

    #[test]
    fn a_source_that_is_not_there_is_said() {
        let (listed, mut island) = world();
        let mut said = Vec::new();
        let shot = Deed::OneShot {
            object: 1,
            clip: 0,
            volume: 1.0,
        };
        hear(&listed, &mut island, &[], &[Deed::Play(1), shot], |what| {
            said.push(what)
        });
        assert_eq!(said, [NO_SOURCE; 2]);
    }
}
