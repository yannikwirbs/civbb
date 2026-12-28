//! Avatars' sounds from a source document to the mixer (#226, ADR 0169), stepped by hand and heard by nobody: a compiled and
//! signed package plays its sources as its animator and toggles say, leaving and switching off end them without a click, and
//! the limits hold for avatars that ask for more.

use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::path::Path;
use std::sync::Arc;

use civbb_audio::level::Limiter;
use civbb_audio::mixer::{Control, Mixer, SOURCES, Spec, mixer};
use civbb_audio::opus::power;
use civbb_audio::spatial::{Falloff, Place};
use civbb_audio::{CHANNELS, RATE};
use civbb_client::extract::Camera;
use civbb_client::frame::Runtime;
use civbb_client::hearing::Hearing;
use civbb_client::net::remote::RemotePlayer;
use civbb_client::package::{Handle, Package, read_named};
use civbb_client::sounds::{AvatarSounds, Band, MIXED, PER_AVATAR, TOTAL};
use civbb_core::math::Pose;
use civbb_format::animator::{Action, AudioProperty, Curve, Key, Motion, Target};
use civbb_format::audio::{AudioAction, AudioClip, AudioSource, ClipFormat, Rolloff};
use civbb_format::package::Platform;
use civbb_format::{BlobId, Document, SigningKey};
use civbb_pipeline::{Imported, compile};
use civbb_protocol::PlayerId;

/// What a device takes at once: 10 ms; here also a frame and a wake-up of the sounds' thread.
const BLOCK: usize = RATE as usize / 100;

/// A mono WAV file of `samples`.
fn wav(samples: &[f32]) -> Vec<u8> {
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|s| ((s * 32767.0) as i16).to_le_bytes())
        .collect();
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

fn tone(hertz: f32, level: f32, seconds: f32) -> Vec<f32> {
    (0..(seconds * RATE as f32) as usize)
        .map(|i| level * (TAU * hertz * i as f32 / RATE as f32).sin())
        .collect()
}

/// On the root, looping, with no distance falloff of its own.
fn source(clip: u32) -> AudioSource {
    AudioSource {
        enabled: true,
        node: 0,
        clip: Some(clip),
        play_on_active: true,
        looping: true,
        volume: 1.0,
        pitch: 1.0,
        spatial_blend: 1.0,
        rolloff: Rolloff::Logarithmic,
        min_distance: 500.0,
        max_distance: 500.0,
        doppler: 0.0,
    }
}

/// The lean corpus avatar with `clips` and what `edit` adds, compiled to a file and loaded from it as the viewer does.
fn packaged(name: &str, clips: &[Vec<f32>], edit: impl FnOnce(&mut Document)) -> Handle {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let mut blobs = BTreeMap::new();
    for samples in clips {
        let file = wav(samples);
        avatar.audio.clips.push(AudioClip {
            name: "Clip".into(),
            format: ClipFormat::Wav,
            blob: BlobId::of(&file),
        });
        blobs.insert(BlobId::of(&file), file);
    }
    edit(&mut avatar);
    let imported = Imported {
        avatar,
        blobs,
        warnings: Vec::new(),
        numbering: Default::default(),
        scripted: None,
    };
    let key = SigningKey::from_bytes(&[7; 32]);
    let (bytes, _) = compile(imported, Platform::Desktop, &key, None, |_| {}).expect("compiles");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let (package, keys) = (dir.join(format!("{name}.civpkg")), dir.join(format!("{name}.pub")));
    std::fs::write(&package, bytes).expect("package written");
    let hex: String = key
        .verifying_key()
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    std::fs::write(&keys, hex).expect("key written");
    load(&package, &keys)
}

fn load(package: &Path, keys: &Path) -> Handle {
    let (id, avatar, textures, clips) = read_named(package, keys).expect("loads");
    Package::sounding(avatar, textures, clips, Some(id))
}

/// A listener 1.5 m above the origin looking along -Z, and avatars.
struct Scene {
    runtime: Runtime,
    band: Band,
    control: Control,
    mixer: Mixer,
}

impl Scene {
    fn new() -> Scene {
        let (control, mixer) = mixer();
        let (sounds, band) = AvatarSounds::new(control.clone(), 1.0);
        let mut runtime = Runtime::default();
        runtime.add_sounds(sounds);
        runtime.world.insert_resource(Camera {
            eye: [0.0, 1.5, 0.0],
            target: [0.0, 1.5, -1.0],
            ..Camera::default()
        });
        Scene {
            runtime,
            band,
            control,
            mixer,
        }
    }

    fn show(&mut self, package: &Handle, pos: [f32; 3]) -> bevy_ecs::entity::Entity {
        let id = self.runtime.len() as u64;
        (self.runtime).spawn_package(package, id, false, Pose { pos, ..Pose::IDENTITY })
    }

    /// What the left ear hears in `blocks` frames of 10 ms.
    fn hear(&mut self, blocks: usize) -> Vec<f32> {
        let mut heard = Vec::new();
        for _ in 0..blocks {
            self.runtime.step(0.01);
            heard.extend(self.render());
        }
        heard
    }

    /// 10 ms without a frame.
    fn render(&mut self) -> Vec<f32> {
        assert!(self.band.step());
        assert!(self.band.held() <= MIXED);
        let mut out = [0.0; BLOCK * CHANNELS];
        self.mixer.render(&mut out);
        out.iter().step_by(CHANNELS).copied().collect()
    }

    fn set(&mut self, k: usize, entry: &str, value: f32) {
        let mut island = self.runtime.island_mut(k);
        let entry = island.model().controller().and_then(|c| c.param(entry)).expect("entry");
        island.set_param(entry, value);
    }
}

fn rms(samples: &[f32]) -> f32 {
    power(samples).sqrt()
}

/// The share of `samples`' power at `hertz`.
fn share(samples: &[f32], hertz: f32) -> f32 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, s) in samples.iter().enumerate() {
        let (sin, cos) = (TAU * hertz * i as f32 / RATE as f32).sin_cos();
        (re, im) = (re + s * cos, im + s * sin);
    }
    2.0 * (re * re + im * im) / (samples.len() as f32).powi(2) / power(samples)
}

/// The sharpest bend: a click has one that a low tone has not.
fn sharpest(samples: &[f32]) -> f32 {
    (samples.windows(3))
        .map(|w| (w[0] - 2.0 * w[1] + w[2]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_packages_sources_play_as_its_toggles_and_states_say() {
    let mut names = Vec::new();
    let clips = [tone(300.0, 0.1, 0.5), tone(800.0, 0.1, 0.3)];
    let package = packaged("sounds_toggles", &clips, |a| {
        // One on the first toggle's node, one started by the second toggle's state.
        names.extend(a.state.entries[..2].iter().map(|e| e.name.clone()));
        let node = a.hierarchy.nodes.iter().position(|n| n.name == names[0]).expect("node");
        a.audio.sources.push(AudioSource {
            enabled: true,
            node: node as u32,
            ..source(0)
        });
        a.audio.sources.push(AudioSource {
            play_on_active: false,
            looping: false,
            spatial_blend: 0.0,
            ..source(1)
        });
        let animator = a.animator.as_mut().expect("animator");
        let state = (animator.layers.iter_mut().flat_map(|l| &mut l.state_machine.states))
            .filter(|s| s.motion.is_some())
            .nth(3)
            .expect("the second toggle's state");
        state.actions.push(Action::Audio(AudioAction {
            source: 1,
            clip: None,
            volume: None,
            pitch: None,
            looping: None,
            stop_on_enter: false,
            play_on_enter: true,
            delay: 0.0,
            stop_on_exit: true,
            play_on_exit: false,
        }));
    });
    let mut scene = Scene::new();
    let avatar = scene.show(&package, [0.0, 0.0, -1.0]);
    let [first, second] = [&names[0], &names[1]];
    for name in [first, second] {
        scene.set(0, name, 0.0);
    }
    scene.hear(20);
    assert_eq!(power(&scene.hear(10)), 0.0, "all off");

    // The toggle's source loops past its clip's length.
    scene.set(0, first, 1.0);
    let on = scene.hear(100);
    assert!(rms(&on[on.len() - 4800..]) > 0.02);
    assert!(share(&on[on.len() - 4800..], 300.0) > 0.99);
    let steady = sharpest(&on[4800..]);
    scene.set(0, first, 0.0);
    let off = scene.hear(20);
    assert_eq!(power(&off[4800..]), 0.0);
    let bend = sharpest(&[&on[on.len() - 100..], &off].concat());
    assert!(bend < 1.5 * steady, "a click on switching off: {bend}, {steady}");

    // The state's plays once, even if the island steps several times before the frame that hands it over.
    scene.set(0, second, 1.0);
    for _ in 0..3 {
        scene.runtime.island_mut(0).step(0.01, &mut Default::default());
    }
    let once = scene.hear(60);
    assert!(share(&once[4800..9600], 800.0) > 0.99);
    assert!(rms(&once[4800..9600]) > 0.02);
    let length = once.iter().rposition(|s| s.abs() > 0.01).expect("sound");
    let expected = 0.3 * RATE as f32;
    assert!((length as f32 - expected).abs() < 1500.0, "{length} for {expected}");

    // Leaving ends it without a click, and so does switching sounds off.
    scene.set(0, first, 1.0);
    let on = scene.hear(50);
    scene.runtime.world.resource_mut::<AvatarSounds>().volume = 0.0;
    let off = scene.hear(20);
    assert_eq!(power(&off[4800..]), 0.0);
    assert!(sharpest(&[&on[on.len() - 100..], &off].concat()) < 1.5 * steady);
    scene.runtime.world.resource_mut::<AvatarSounds>().volume = 1.0;
    // Back on, it goes on.
    let on = scene.hear(50);
    assert!(share(&on[on.len() - 4800..], 300.0) > 0.99);
    assert!(sharpest(&on) < 1.5 * steady);
    // Its player's volume and mute are its own too, but it does not get louder than a voice (ADR 0172).
    let (player, on) = (PlayerId(4), rms(&on[on.len() - 4800..]));
    (scene.runtime.world.entity_mut(avatar)).insert(RemotePlayer { player, avatar: None });
    for (volume, muted, want) in [(0.5, false, 0.5), (2.0, true, 0.0), (2.0, false, 1.0)] {
        let mut hearing = scene.runtime.world.resource_mut::<Hearing>();
        let other = hearing.other_mut(player);
        (other.volume, other.muted) = (volume, muted);
        let heard = scene.hear(50);
        let heard = rms(&heard[heard.len() - 4800..]);
        assert!(
            (heard / on - want).abs() < 0.02,
            "{} of what it was at {volume}",
            heard / on
        );
    }
    let on = scene.hear(50);
    assert!(scene.runtime.despawn(avatar));
    let off = scene.hear(20);
    assert_eq!(power(&off[4800..]), 0.0);
    assert!(sharpest(&[&on[on.len() - 100..], &off].concat()) < 1.5 * steady);
    assert_eq!((scene.band.held(), scene.mixer.sources()), (0, 0));
}

/// The issue's "done when": a toggle whose clip holds curves fades its sound down and switches it off and on.
#[test]
fn a_curve_fades_a_source() {
    let mut names = Vec::new();
    let package = packaged("sounds_fade", &[tone(300.0, 0.2, 0.5)], |a| {
        names.push(a.state.entries[1].name.clone());
        a.audio.sources.push(AudioSource {
            spatial_blend: 0.0,
            ..source(0)
        });
        let animator = a.animator.as_ref().expect("animator");
        // The second toggle's two states: off, then on.
        let states: Vec<_> = (animator.layers.iter().flat_map(|l| &l.state_machine.states))
            .filter(|s| s.motion.is_some())
            .skip(2)
            .take(2)
            .map(|s| s.motion.clone())
            .collect();
        let clip = |s: &Option<Motion>| match s {
            Some(Motion::Clip { clip }) => *clip as usize,
            _ => panic!("a clip"),
        };
        let [off, on] = [clip(&states[0]), clip(&states[1])];
        let key = |time, value| Key {
            time,
            value,
            in_tangent: 0.0,
            out_tangent: 0.0,
        };
        let curve = |property, keys| Curve {
            target: Target::Audio { source: 0, property },
            keys,
        };
        // Off: full volume and enabled. On: the volume falls over a second, then the source is switched off.
        let hold = |property| curve(property, vec![key(0.0, 1.0)]);
        a.clips[off]
            .curves
            .extend([hold(AudioProperty::Volume), hold(AudioProperty::Enabled)]);
        a.clips[on].length = 2.0;
        a.clips[on].looping = false;
        a.clips[on].curves.extend([
            curve(AudioProperty::Volume, vec![key(0.0, 1.0), key(1.0, 0.25)]),
            curve(
                AudioProperty::Enabled,
                vec![key(0.0, 1.0), key(1.5, 1.0), key(1.51, 0.0)],
            ),
        ]);
    });
    let mut scene = Scene::new();
    scene.show(&package, [0.0, 0.0, -1.0]);
    scene.set(0, &names[0], 0.0);
    let full = scene.hear(100);
    let level = rms(&full[full.len() - 4800..]);
    assert!(level > 0.05, "{level}");
    let steady = sharpest(&full[4800..]);

    scene.set(0, &names[0], 1.0);
    let fade = scene.hear(140);
    let at = |block: usize| rms(&fade[block * BLOCK..(block + 10) * BLOCK]) / level;
    let falling = [at(0), at(25), at(50), at(75), at(110)];
    assert!(falling.windows(2).all(|w| w[1] < w[0]), "{falling:?}");
    assert!((at(110) - 0.25).abs() < 0.03, "{falling:?}");
    let off = scene.hear(100);
    assert_eq!(power(&off[off.len() - 4800..]), 0.0, "switched off");
    let bend = sharpest(&[&full[full.len() - 100..], &fade, &off].concat());
    assert!(bend < 1.5 * steady, "a click: {bend}, {steady}");

    // The other state's clip switches it on again, at full volume.
    scene.set(0, &names[0], 0.0);
    let on = scene.hear(50);
    assert!((rms(&on[on.len() - 4800..]) / level - 1.0).abs() < 0.03);
    assert!(sharpest(&on) < 1.5 * steady);
}

/// What the left ear hears of `sound` as a voice from `distance` metres ahead, as remote players' voices are placed.
fn voice(sound: &[f32], distance: f32) -> f32 {
    let (mut control, mut mixer) = mixer();
    let spec = Spec {
        stereo: false,
        normalise: true,
        spatial: 1.0,
        capacity: sound.len(),
    };
    let mut s = control.add(spec, 1.0).expect("room");
    s.push(sound);
    s.place(Place {
        towards: [0.0, 0.0, -1.0],
        gain: Falloff::default().gain(distance),
    });
    let mut out = vec![0.0; sound.len() * CHANNELS];
    mixer.render(&mut out);
    let left: Vec<f32> = out.iter().step_by(CHANNELS).copied().collect();
    rms(&left[left.len() / 2..])
}

#[test]
fn the_limits_hold_for_avatars_that_ask_for_more() {
    // Twenty sources of the same clip at full scale, each heard everywhere: by its distances, or by not being spatial.
    let loud: Vec<f32> = tone(200.0, 1.0, 0.5).iter().map(|s| s.signum() * 0.99).collect();
    let greedy = packaged("sounds_greedy", std::slice::from_ref(&loud), |a| {
        a.audio.sources = (0..20)
            .map(|i| AudioSource {
                spatial_blend: [1.0, 0.0][i % 2],
                ..source(0)
            })
            .collect();
    });
    let twice = [&loud[..], &loud].concat();
    for distance in [1.0, 5.0, 12.0, 20.0] {
        let mut scene = Scene::new();
        scene.show(&greedy, [0.0, 1.5, -distance]);
        let heard = scene.hear(100);
        let (heard, voice) = (rms(&heard[heard.len() / 2..]), voice(&twice, distance));
        eprintln!("{distance} m: {heard:.4} RMS, a voice {voice:.4}");
        assert_eq!(scene.band.held(), PER_AVATAR);
        assert!(heard < voice * 1.02 && heard > voice * 0.3, "at {distance} m");
    }
    let mut scene = Scene::new();
    scene.show(&greedy, [0.0, 1.5, -25.0]);
    assert_eq!(power(&scene.hear(50)), 0.0);
    assert_eq!(scene.band.held(), 0);

    // A crowd of them: the nearest are heard, and all of the voices' sources are still to be had.
    let mut scene = Scene::new();
    let crowd: Vec<_> = (0..12)
        .map(|i| scene.show(&greedy, [0.0, 1.5, -3.0 - i as f32]))
        .collect();
    scene.hear(20);
    assert_eq!(scene.band.held(), TOTAL);
    let spec = Spec {
        stereo: false,
        normalise: true,
        spatial: 1.0,
        capacity: BLOCK,
    };
    let voices: Vec<_> = (0..SOURCES - MIXED).map(|_| scene.control.add(spec, 1.0)).collect();
    assert!(voices.iter().all(Option::is_some));
    // Even while all avatars restart theirs in every frame.
    for _ in 0..30 {
        for k in 0..crowd.len() {
            let origin = scene.runtime.island_mut(k).origin;
            let model = Arc::clone(&greedy.model);
            *scene.runtime.island_mut(k) = civbb_client::Island::new(model, k as u64, false, origin);
        }
        scene.hear(1);
        assert!(scene.mixer.sources() <= SOURCES);
    }
    assert!(scene.mixer.sources() >= SOURCES - MIXED);
    // The nearest four leave: the next ones are heard.
    for e in &crowd[..4] {
        scene.runtime.despawn(*e);
    }
    let after = scene.hear(30);
    assert!(rms(&after[after.len() - 4800..]) > 0.0);
    assert_eq!(scene.band.held(), TOTAL);
}

#[test]
fn frames_that_come_late_neither_cut_nor_repeat_a_sound() {
    let package = packaged("sounds_late", &[tone(300.0, 0.1, 0.4)], |a| {
        a.audio.sources.push(AudioSource {
            looping: false,
            ..source(0)
        });
    });
    let mut scene = Scene::new();
    scene.show(&package, [0.0, 0.0, -1.0]);
    // One frame starts it, then none for a second: it plays to its end all the same.
    let mut heard = scene.hear(1);
    (0..100).for_each(|_| heard.extend(scene.render()));
    // The frames' clock is far behind the sound now; it does not start again.
    heard.extend(scene.hear(100));
    let last = heard.iter().rposition(|s| s.abs() > 0.002).expect("sound");
    let expected = 0.4 * RATE as f32 + Limiter::DELAY as f32;
    assert!((last as f32 - expected).abs() < 400.0, "{last} for {expected}");
    assert_eq!(scene.band.held(), 0);
}

/// The mean pitch of `samples` in hertz, by where they cross zero upwards.
fn pitch(samples: &[f32]) -> f32 {
    let crossings: Vec<f32> = (samples.windows(2).enumerate())
        .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
        .map(|(i, w)| i as f32 + w[0] / (w[0] - w[1]))
        .collect();
    let [first, .., last] = crossings[..] else {
        return 0.0;
    };
    (crossings.len() - 1) as f32 / (last - first) * RATE as f32
}

#[test]
fn a_passing_source_glides_down_in_pitch() {
    // 15 m/s past the listener, 2 m ahead of it, nearest after 1 s.
    let pass = |doppler: f32| {
        let package = packaged(&format!("sounds_passing_{doppler}"), &[tone(300.0, 0.1, 0.5)], |a| {
            a.audio.sources.push(AudioSource { doppler, ..source(0) });
        });
        let mut scene = Scene::new();
        scene.show(&package, [-15.0, 1.5, -2.0]);
        let mut heard = Vec::new();
        for frame in 0..200 {
            scene.runtime.island_mut(0).origin.pos[0] = 0.15 * (frame as f32 - 100.0);
            heard.extend(scene.hear(1));
        }
        heard
    };
    let (heard, plain) = (pass(2.0), pass(0.0));
    let shift = 2.0 * 15.0 / 343.0;
    let at = |heard: &[f32], seconds: f32| pitch(&heard[(seconds * RATE as f32) as usize..][..4800]) / 300.0;
    let (before, after) = (at(&heard, 0.6), at(&heard, 1.7));
    eprintln!("{before:.3} before, {after:.3} after, for {shift:.3}");
    assert!((before - 1.0 - shift).abs() < 0.006, "{before}");
    assert!((after - 1.0 + shift).abs() < 0.006, "{after}");
    assert!((at(&plain, 0.6) - at(&plain, 1.7)).abs() < 0.003);
    // It falls all the way, without a step: each 30 ms a little.
    let glide: Vec<f32> = (30..59).map(|i| at(&heard, i as f32 * 0.03)).collect();
    let steepest = glide.windows(2).map(|w| w[0] - w[1]).fold(f32::MIN, f32::max);
    assert!(glide.windows(2).all(|w| w[1] < w[0] + 0.004), "{glide:?}");
    assert!(steepest < 0.05, "{glide:?}");
    // Nor a click that the same way without the effect has not.
    let [bend, steady] = [&heard, &plain].map(|h| sharpest(&h[4800..]));
    assert!(bend < 1.5 * steady, "{bend} against {steady}");
}

#[test]
fn a_sound_that_goes_away_is_heard_to_its_end() {
    let package = packaged("sounds_leaving", &[tone(300.0, 0.1, 2.0)], |a| {
        a.audio.sources.push(AudioSource {
            doppler: 5.0,
            looping: false,
            ..source(0)
        });
    });
    // Twice 20 m away in 1 s, back at once in between: at five times the effect its last is 0.58 s late, less what the smoothing
    // takes.
    let mut scene = Scene::new();
    scene.show(&package, [0.0, 1.5, -0.5]);
    let mut heard = Vec::new();
    for frame in 0..350 {
        // In the end it stays near, to be loud enough.
        let way = if frame < 200 { 0.2 * (frame % 100) as f32 } else { 2.0 };
        scene.runtime.island_mut(0).origin.pos[2] = -0.5 - way;
        heard.extend(scene.hear(1));
    }
    let last = heard.iter().rposition(|s| s.abs() > 0.002).expect("sound") as f32 / RATE as f32;
    eprintln!("ends after {last:.3} s");
    assert!((2.5..2.6).contains(&last), "{last}");
    assert_eq!(scene.band.held(), 0);
}

/// Every local package that sounds (gitignored, third-party avatars): `CIVBB_PACKAGE=<file> CIVBB_KEY=<file.pub>`. Reports
/// each source as if its toggles were on, and what is heard of the avatar as it starts. Plays nothing aloud.
#[test]
#[ignore = "needs a local package, named by CIVBB_PACKAGE and CIVBB_KEY"]
fn a_local_package_sounds() {
    let path = |name| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    let package = load(Path::new(&path("CIVBB_PACKAGE")), Path::new(&path("CIVBB_KEY")));
    let audio = &package.avatar.audio;
    println!(
        "{}: {} clips, {} sources",
        package.avatar.name,
        audio.clips.len(),
        audio.sources.len()
    );
    assert!(!audio.sources.is_empty(), "no audio sources");
    let at_ear = [0.0, 0.0, -1.0];
    let mut scene = Scene::new();
    scene.show(&package, at_ear);
    println!("as it starts: {:.4} RMS over 3 s", rms(&scene.hear(300)));
    for (i, source) in audio.sources.iter().enumerate() {
        let name = &package.avatar.hierarchy.nodes[source.node as usize].name;
        let mut avatar = package.avatar.clone();
        // All of its nodes on, nothing animated, and only this source playing.
        avatar.animator = None;
        avatar.hierarchy.nodes.iter_mut().for_each(|n| n.active = true);
        for (k, s) in avatar.audio.sources.iter_mut().enumerate() {
            s.play_on_active = k == i;
        }
        let alone = Package::sounding(avatar, Vec::new(), package.model.clips().to_vec(), None);
        let mut scene = Scene::new();
        scene.show(&alone, at_ear);
        let heard = rms(&scene.hear(300));
        println!("source {i} on {name:?}: {heard:.4} RMS over 3 s, {source:?}");
        assert!(
            heard > 1e-4 || source.volume == 0.0 || source.clip.is_none(),
            "source {i} is silent"
        );
    }
}
