//! What the player sets for voices (#225, ADR 0172): volumes, mute and earmuffs measured in the mixer while the other's
//! mouth goes on moving, and the menu's voice page setting them. The voice is generated: the vowel a.
//!
//! Like in `tests/voice.rs`, the threads that stand in for devices and the node's PC run before all others, and a test that
//! fails while the PC has no time left is repeated.

use std::collections::{HashSet, VecDeque};
use std::f32::consts::TAU;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use civbb_anim::action::part_index;
use civbb_audio::capture::{Framer, frames};
use civbb_audio::device::Device;
use civbb_audio::lips::Mouth;
use civbb_audio::mixer::{Spec, mixer};
use civbb_audio::process::Parts;
use civbb_audio::{CHANNELS, RATE};
use civbb_client::frame::Runtime;
use civbb_client::hearing::{Devices, Hearing};
use civbb_client::menu::{ExpressionMenu, Overlay};
use civbb_client::net::remote::{Library, RemotePlayer};
use civbb_client::net::{Connect, Event, Link, Network, Remote, Status};
use civbb_client::package::{Handle, Package};
use civbb_client::player::{Player, View};
use civbb_client::sounds::AvatarSounds;
use civbb_client::voice::{Talk, Voice};
use civbb_core::math::{Pose as Origin, add, scale};
use civbb_format::animator::{PosePart, PoseSource};
use civbb_format::expressions::{ControlKind, Menu};
use civbb_format::face::Viseme;
use civbb_format::state::{Entry, EntryKind, Platform};
use civbb_node::{Config, Node};
use civbb_protocol::pose::Pose;
use civbb_protocol::{Identity, InstanceId, PlayerId};
use civbb_ui::radial::{Pointer, Ring};

use crate::overload::{judged, stand_in};

const WAIT: Duration = Duration::from_secs(10);
const PERIOD: Duration = Duration::from_millis(10);
const BLOCK: usize = RATE as usize / 100;
/// Until the devices start, as a loaded PC runs a new thread late.
const LEAD: Duration = Duration::from_secs(1);
pub(crate) const SCREEN: [f32; 2] = [1280.0, 720.0];

/// The vowel a (resonances at 730, 1090 and 2440 Hz) with an RMS of 0.15. Its pitch glides from 100 to 160 Hz and back three
/// times a second: Opus takes a voice that hardly changes for the noise of a room and stops sending it.
pub(crate) fn vowel(samples: usize) -> Vec<f32> {
    let mut phase = 0.0f32;
    let mut sound: Vec<f32> = (0..samples)
        .map(|i| {
            let before = phase;
            phase = (phase + (130.0 - 30.0 * (3.0 * TAU * i as f32 / RATE as f32).cos()) / RATE as f32).fract();
            f32::from(u8::from(phase < before))
        })
        .collect();
    for (hz, wide) in [(730.0, 80.0), (1090.0, 100.0), (2440.0, 140.0), (3500.0, 200.0)] {
        let r = (-TAU / 2.0 * wide / RATE as f32).exp();
        let (a, b) = (2.0 * r * (TAU * hz / RATE as f32).cos(), -r * r);
        let (mut last, mut before) = (0.0, 0.0);
        for s in &mut sound {
            *s = (1.0 - a - b) * *s + a * last + b * before;
            (before, last) = (last, *s);
        }
    }
    let rms = (sound.iter().map(|s| s * s).sum::<f32>() / samples as f32).sqrt();
    sound.iter().map(|s| s * 0.15 / rms).collect()
}

/// The lean avatar with the parameters a mouth is animated by.
fn avatar() -> Handle {
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    let (viseme, voice) = (Platform::Viseme.name(), Platform::Voice.name());
    doc.state.entries.push(Entry::new(viseme, EntryKind::Int, 0.0));
    doc.state.entries.push(Entry::new(voice, EntryKind::Float, 0.0));
    Package::new(doc, Vec::new())
}

/// What the mouth of the `k`th avatar does: `Viseme`, `Voice`, and the weight of the shape for a.
fn mouth(runtime: &Runtime, k: usize) -> (Viseme, f32, f32) {
    let island = runtime.islands()[k];
    let [.., viseme, voice] = island.params() else {
        panic!("the avatar has both")
    };
    let mut weights = Vec::new();
    island.shape_weights(&mut weights);
    // The body's first shapes are the visemes in their order.
    (Viseme::ALL[*viseme as usize], *voice, weights[0][Viseme::Aa as usize])
}

pub(crate) fn player(runtime: &mut Runtime, package: &Handle) {
    runtime.add_player();
    let e = runtime.spawn_package(package, 0, true, Origin::IDENTITY);
    let mut player = runtime.world.resource_mut::<Player>();
    (player.island, player.view) = (Some(e), View::First);
}

/// Runs `each` every [`PERIOD`] from `start` on, `count` times, as a device does.
fn device<T: Send + 'static>(
    start: Instant,
    count: usize,
    mut each: impl FnMut(usize) -> T + Send + 'static,
) -> std::thread::JoinHandle<Vec<T>> {
    std::thread::spawn(move || {
        stand_in();
        (0..count)
            .map(|i| {
                std::thread::sleep((start + PERIOD * i as u32).saturating_duration_since(Instant::now()));
                each(i)
            })
            .collect()
    })
}

#[test]
fn volumes_mute_and_earmuffs_are_heard_and_the_mouth_moves_on() {
    judged(volumes_mute_and_earmuffs_are_heard_and_the_mouth_moves_on_once);
}

fn volumes_mute_and_earmuffs_are_heard_and_the_mouth_moves_on_once() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .on_thread_start(stand_in)
        .build()
        .expect("tokio");
    let node = rt
        .block_on(async {
            Node::start(Config {
                listen: "127.0.0.1:0".parse().expect("address"),
                instances: vec![InstanceId(1)],
                ..Config::default()
            })
        })
        .expect("node starts");
    let connect = || {
        Link::connect(Connect {
            addr: node.addr,
            certificate: node.certificate.as_ref().to_vec(),
            place: InstanceId(1).into(),
        })
        .expect("network thread")
    };
    let mut talker = connect();
    let start = Instant::now();
    let who = loop {
        if let Some(Event::Joined { you }) = talker.poll() {
            break you;
        }
        assert!(start.elapsed() < WAIT, "no join in time");
        std::thread::sleep(Duration::from_millis(1));
    };
    let (mut framer, frames) = frames();
    let _talks = Voice::start(talker.voice().expect("a line"), mixer().0, Some(frames), Talk::Open).expect("a thread");

    let package = avatar();
    let mut runtime = Runtime::default();
    player(&mut runtime, &package);
    runtime.add_menu();
    let mut link = connect();
    let (control, mut mixer) = mixer();
    runtime.world.insert_resource(Hearing::new(control.clone()));
    let voice = Voice::start(link.voice().expect("a line"), control, None, Talk::Off).expect("a thread");
    runtime.add_network(link);
    runtime.add_voice(voice);
    runtime.add_remotes(Library::new(package, None));
    let joining = Instant::now();
    while runtime.world.resource::<Network>().sent == 0 {
        assert!(joining.elapsed() < WAIT, "no place in time");
        runtime.step(0.005);
        std::thread::sleep(Duration::from_millis(5));
    }
    // Three metres beside the listener.
    let place = {
        let player = runtime.world.resource::<Player>();
        add(player.pos, scale(player.right(), 3.0))
    };

    // What is set for a second each, how much quieter it makes the voice in dB, and whether it is heard.
    type Set = fn(&mut Hearing, PlayerId);
    let steps: [(&str, Set, f32); 7] = [
        ("as it comes", |_, _| {}, 0.0),
        ("half", |h, who| h.other_mut(who).volume = 0.5, 6.0),
        ("double", |h, who| h.other_mut(who).volume = 2.0, -6.0),
        (
            "everything at half",
            |h, who| {
                h.other_mut(who).volume = 1.0;
                h.set_volume(0.5);
            },
            6.0,
        ),
        (
            "muted",
            |h, who| {
                h.set_volume(1.0);
                h.other_mut(who).muted = true;
            },
            f32::INFINITY,
        ),
        (
            "another muted, earmuffs",
            |h, who| {
                h.other_mut(who).muted = false;
                h.other_mut(PlayerId(who.0 + 100)).muted = true;
                h.earmuffs = true;
            },
            9.0,
        ),
        ("no earmuffs", |h, _| h.earmuffs = false, 0.0),
    ];
    const EACH: usize = 100;
    let start = Instant::now() + LEAD;
    let said = vowel(RATE as usize * steps.len());
    let recording = device(start, said.len() / BLOCK, move |i| {
        framer.push(&said[i * BLOCK..][..BLOCK], start + PERIOD * i as u32);
    });
    // A second longer than the voice.
    let heard = device(start, EACH * (steps.len() + 1), move |_| {
        let mut out = vec![0.0; BLOCK * CHANNELS];
        mixer.render(&mut out);
        out
    });
    let (mut last, mut set) = (Instant::now(), None);
    let mut seen = vec![Vec::new(); steps.len()];
    while !heard.is_finished() {
        let ms = start.elapsed().as_millis() as usize;
        let now = (ms / 10 / EACH).min(steps.len() - 1);
        if set != Some(now) {
            set = Some(now);
            steps[now].1(&mut runtime.world.resource_mut::<Hearing>(), who);
        }
        talker.send(Pose {
            root: Pose::root_from_metres(place),
            ..Pose::default()
        });
        runtime.step(last.elapsed().as_secs_f32());
        last = Instant::now();
        if ms % 1000 > 600 && ms < 1000 * steps.len() {
            let talkers = &runtime.world.resource::<Overlay>().talkers;
            seen[now].push((mouth(&runtime, 1), talkers.iter().map(|t| t.heard).collect::<Vec<_>>()));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    recording.join().expect("the microphone");
    let heard = heard.join().expect("the speaker");
    // Of the nearer ear, over the last 0.4 s of each.
    let level = |step: usize| {
        let samples = heard[EACH * (step + 1) - 40..EACH * (step + 1)].iter();
        let power = samples
            .flat_map(|b| b.iter().skip(1).step_by(CHANNELS))
            .map(|s| s * s)
            .sum::<f32>();
        10.0 * (power / (40 * BLOCK) as f32 + 1e-12).log10()
    };
    let plain = level(0);
    assert!(plain > -40.0, "{plain} dB");
    for (i, (name, _, quieter)) in steps.iter().enumerate() {
        let by = plain - level(i);
        if quieter.is_infinite() {
            assert!(level(i) < -100.0, "{name}: {} dB", level(i));
        } else {
            assert!((by - quieter).abs() < 1.5, "{name}: {by} dB");
        }
        // Muted or not, the mouth says a, and the mark above the head says whether it is heard.
        let right = seen[i].iter().filter(|((viseme, voice, shape), marks)| {
            (*viseme, marks.as_slice()) == (Viseme::Aa, &[quieter.is_finite()]) && *voice > 0.4 && *shape > 0.7
        });
        let (right, all) = (right.count(), seen[i].len());
        eprintln!("{name}: {by:.1} dB quieter, the mouth right in {right} of {all} frames");
        assert!(all > 3 && right * 10 >= all * 6, "{name}: {right} of {all}");
    }
    // Once nobody speaks the mouth shuts and the mark goes.
    assert_eq!(mouth(&runtime, 1), (Viseme::Sil, 0.0, 0.0));
    assert!(runtime.world.resource::<Overlay>().talkers.is_empty());
}

/// Presses sector `i` of `n` in the menu, or lets go.
pub(crate) fn point(runtime: &mut Runtime, n: usize, i: usize, press: bool) {
    let ring = Ring::new(SCREEN);
    runtime.world.resource_mut::<ExpressionMenu>().pointer = Pointer {
        pos: ring.at((ring.inner + ring.outer) / 2.0, Ring::middle(n, i)),
        press,
        release: !press,
        back: false,
    };
    runtime.step(0.01);
}

/// Presses the sectors `(of, i)` one after the other in a freshly opened menu.
pub(crate) fn walk(runtime: &mut Runtime, way: &[(usize, usize)]) {
    if runtime.world.resource::<ExpressionMenu>().radial.is_open() {
        runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
        runtime.step(0.01);
    }
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    runtime.step(0.01);
    for &(n, i) in way {
        point(runtime, n, i, true);
    }
}

fn named(name: &str) -> Device {
    let host = if cfg!(windows) { "wasapi" } else { "alsa" };
    Device {
        id: format!("{host}:{name}").parse().expect("a device's id"),
        name: name.into(),
    }
}

/// A player with the menu and two others, the farther one with the lower number, connected to nothing; where its
/// microphone writes, and how many controls the menu's root has.
pub(crate) fn with_menu(talk: Talk) -> (Runtime, Framer, usize) {
    let mut link = Link::connect(Connect {
        addr: "127.0.0.1:9".parse().expect("address"),
        certificate: Vec::new(),
        place: InstanceId(1).into(),
    })
    .expect("network thread");
    let (framer, frames) = frames();
    let control = mixer().0;
    let voice = Voice::start(link.voice().expect("a line"), control.clone(), Some(frames), talk).expect("a thread");
    let package = avatar();
    let own = &package.avatar.avatar().expect("an avatar").expressions;
    // The client's three pages after the avatar's own: the voice page is the last but one.
    let root = own.as_ref().expect("a menu").menu.controls.len() + 3;
    let mut runtime = Runtime::default();
    player(&mut runtime, &package);
    runtime.add_menu();
    runtime.world.resource_mut::<ExpressionMenu>().screen = SCREEN;
    runtime.world.insert_resource(Devices::listed(None, || {
        [vec![named("headphones"), named("speakers")], vec![named("headset")]]
    }));
    runtime.add_network(link);
    runtime.add_voice(voice);
    runtime.add_sounds(AvatarSounds::new(control, 1.0).0);
    for (player, metres) in [(PlayerId(3), 9.0), (PlayerId(5), 2.0)] {
        let at = Origin {
            pos: [metres, 0.0, 0.0],
            ..Origin::IDENTITY
        };
        let e = runtime.spawn_package(&package, player.0.into(), false, at);
        runtime
            .world
            .entity_mut(e)
            .insert(RemotePlayer { player, avatar: None });
    }
    // Without a certificate the connection ends by itself, which clears the players: before a test adds some.
    let start = Instant::now();
    while !matches!(runtime.world.resource::<Network>().status, Status::Ended(_)) {
        assert!(start.elapsed() < WAIT, "the connection ends");
        std::thread::sleep(Duration::from_millis(1));
        runtime.step(0.01);
    }
    (runtime, framer, root)
}

/// The names of the entries of the page that lists the players.
pub(crate) fn listed(runtime: &Runtime) -> Vec<String> {
    let inside = |menu: &Menu, name: &str| {
        // "Voice" may also say that the connection is gone.
        let control = menu
            .controls
            .iter()
            .find(|c| c.name.starts_with(name))
            .expect("that page");
        match &control.kind {
            ControlKind::SubMenu(menu) => menu.clone(),
            _ => panic!("{name} opens nothing"),
        }
    };
    let root = runtime.world.resource::<ExpressionMenu>().shown().expect("a menu");
    let players = inside(&inside(root, "Voice"), "Players");
    players.controls.into_iter().map(|c| c.name).collect()
}

#[test]
fn the_voice_page_names_the_players_it_knows() {
    let (mut runtime, _framer, root) = with_menu(Talk::Open);
    let mut network = runtime.world.resource_mut::<Network>();
    for (player, who) in [(PlayerId(3), 3), (PlayerId(5), 5)] {
        let remote = Remote {
            who: Identity([who; 16]),
            ..Remote::default()
        };
        network.players.insert(player, remote);
    }
    // Answers when told to, and knows one of the two.
    let (tell, told) = std::sync::mpsc::channel::<()>();
    let told = Mutex::new(told);
    runtime.add_names(Arc::new(move |_| {
        told.lock().expect("one question").recv().expect("told to");
        Ok(vec![(Identity([5; 16]), "Ben".into())])
    }));
    runtime.step(0.01);
    walk(&mut runtime, &[(root, root - 2)]);
    assert_eq!(listed(&runtime), ["Player 5, 2 m", "Player 3, 9 m"]);

    tell.send(()).expect("it waits");
    let start = Instant::now();
    while listed(&runtime) != ["Ben, 2 m", "Player 3, 9 m"] {
        assert!(start.elapsed() < WAIT, "{:?}", listed(&runtime));
        std::thread::sleep(Duration::from_millis(1));
        runtime.step(0.01);
    }
}

/// The voice page: players, microphone, speakers, volume, avatar sounds, earmuffs, and the talk control.
#[test]
fn the_voice_page_sets_what_is_heard_and_how() {
    let (mut runtime, _framer, root) = with_menu(Talk::Open);
    let page = (root, root - 2);
    // The nearest player comes first: mute, then the volume's dial pointed at its lowest quarter.
    walk(&mut runtime, &[page, (7, 0), (2, 0), (2, 0)]);
    walk(&mut runtime, &[page, (7, 0), (2, 1), (2, 1)]);
    point(&mut runtime, 4, 0, false);
    let hearing = runtime.world.resource::<Hearing>();
    let (near, far) = (hearing.other(PlayerId(5)), hearing.other(PlayerId(3)));
    assert!(near.muted && !far.muted);
    assert_eq!((near.volume, hearing.gain(PlayerId(5))), (1.0, 0.0));
    assert!(
        (far.volume - 0.25).abs() < 1e-3,
        "an eighth of the way round to double: {}",
        far.volume
    );

    walk(&mut runtime, &[page, (7, 5), (7, 3)]);
    point(&mut runtime, 4, 2, false);
    walk(&mut runtime, &[page, (7, 4)]);
    point(&mut runtime, 4, 1, false);
    let hearing = runtime.world.resource::<Hearing>();
    assert!(hearing.earmuffs);
    assert!((hearing.volume() - 0.625).abs() < 1e-3, "{}", hearing.volume());
    let sounds = runtime.world.resource::<AvatarSounds>().volume;
    assert!((sounds - 0.375).abs() < 1e-3, "{sounds}");

    // The node numbers its players anew while the page of one is open: whoever has the number next is somebody else.
    walk(&mut runtime, &[page, (7, 0), (2, 0)]);
    runtime.world.resource_mut::<Hearing>().renumber();
    point(&mut runtime, 2, 0, true);
    let hearing = runtime.world.resource::<Hearing>();
    assert!(!hearing.other(PlayerId(5)).muted);
    assert_eq!(hearing.other(PlayerId(3)).volume, 1.0);

    // Muting and unmuting oneself.
    for open in [false, true] {
        walk(&mut runtime, &[page, (7, 6)]);
        assert_eq!(runtime.world.resource::<Voice>().microphone(), Some(open));
    }
}

#[test]
fn the_voice_page_picks_devices_and_talk_modes() {
    let (mut runtime, _framer, root) = with_menu(Talk::Open);
    let page = (root, root - 2);
    // The devices are looked for while the menu opens.
    walk(&mut runtime, &[page]);
    let start = Instant::now();
    let chosen = |runtime: &Runtime| {
        let speakers = runtime.world.resource::<Devices>().chosen().map(|d| d.name.clone());
        let microphone = runtime.world.resource::<Voice>().device().map(|d| d.name.clone());
        (speakers, microphone)
    };
    while chosen(&runtime).0.as_deref() != Some("speakers") {
        assert!(start.elapsed() < WAIT, "the devices are not listed");
        walk(&mut runtime, &[page, (7, 2)]);
        std::thread::sleep(Duration::from_millis(20));
        runtime.step(0.01);
        point(&mut runtime, 3, 2, true);
    }
    walk(&mut runtime, &[page, (7, 1), (7, 3)]);
    std::thread::sleep(Duration::from_millis(100));
    runtime.step(0.01);
    point(&mut runtime, 2, 1, true);
    let headset = Some("headset".to_string());
    assert_eq!(chosen(&runtime), (Some("speakers".into()), headset.clone()));
    // Pressed again it stays; the first is the default.
    point(&mut runtime, 2, 1, true);
    assert_eq!(chosen(&runtime).1, headset);
    point(&mut runtime, 2, 0, true);
    assert_eq!(chosen(&runtime).1, None);

    // The parts of the microphone's processing, one by one; given frames start without.
    let parts = |runtime: &Runtime| runtime.world.resource::<Voice>().parts();
    assert_eq!(parts(&runtime), Parts::NONE);
    walk(&mut runtime, &[page, (7, 1), (7, 4)]);
    assert_eq!(
        parts(&runtime),
        Parts {
            echo: true,
            ..Parts::NONE
        }
    );
    walk(&mut runtime, &[page, (7, 1), (7, 5)]);
    walk(&mut runtime, &[page, (7, 1), (7, 6)]);
    assert_eq!(parts(&runtime), Parts::default());
    walk(&mut runtime, &[page, (7, 1), (7, 4)]);
    assert_eq!(
        parts(&runtime),
        Parts {
            echo: false,
            ..Parts::default()
        }
    );

    // Push to talk: the page's last control talks while it is held, and closing the menu lets go.
    walk(&mut runtime, &[page, (7, 1), (7, 1)]);
    let on = |runtime: &Runtime| runtime.world.resource::<Voice>().microphone();
    assert_eq!(on(&runtime), Some(false));
    let held = |runtime: &mut Runtime| {
        // The key is up; the viewer writes that every frame.
        runtime.world.resource_mut::<civbb_client::player::Input>().talk = false;
        runtime.step(0.01);
        on(runtime)
    };
    walk(&mut runtime, &[page, (7, 6)]);
    assert_eq!([held(&mut runtime), held(&mut runtime)], [Some(true); 2]);
    point(&mut runtime, 7, 6, false);
    assert_eq!(held(&mut runtime), Some(false));
    point(&mut runtime, 7, 6, true);
    assert_eq!(held(&mut runtime), Some(true));
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    held(&mut runtime);
    assert_eq!(held(&mut runtime), Some(false));
    // Nor has it one while a moderator has the player muted for everybody (ADR 0233), and it says so; one held is let go.
    walk(&mut runtime, &[page, (7, 6)]);
    assert_eq!(held(&mut runtime), Some(true));
    runtime.world.resource_mut::<Network>().muted = true;
    held(&mut runtime);
    walk(&mut runtime, &[page, (6, 5)]);
    assert!(runtime.world.resource::<Hearing>().earmuffs);
    walk(&mut runtime, &[page, (6, 5)]);
    assert!(!runtime.world.resource::<Hearing>().earmuffs);
    assert_eq!(held(&mut runtime), Some(false));
    runtime.world.resource_mut::<Network>().muted = false;
    held(&mut runtime);
    assert_eq!(held(&mut runtime), Some(false));
    // Off: nothing is sent and the page has no such control.
    walk(&mut runtime, &[page, (7, 1), (7, 0)]);
    assert_eq!(on(&runtime), None);
    walk(&mut runtime, &[page, (6, 5)]);
    assert!(runtime.world.resource::<Hearing>().earmuffs);
}

/// The player's own avatar says what is sent, and nothing while it is muted, with the microphone's sound as it is or
/// processed.
#[test]
fn the_own_mouth_follows_the_microphone() {
    judged(the_own_mouth_follows_the_microphone_once);
}

fn the_own_mouth_follows_the_microphone_once() {
    stand_in();
    for parts in [Parts::NONE, Parts::default()] {
        own_mouth(parts);
    }
}

fn own_mouth(parts: Parts) {
    let (mut runtime, mut framer, _) = with_menu(Talk::Open);
    runtime.world.resource_mut::<Voice>().process(parts);
    let said = vowel(RATE as usize);
    let mut now = 0;
    let mut until = |runtime: &mut Runtime, done: &dyn Fn(&Runtime) -> bool| {
        let start = Instant::now();
        let mut shapes = HashSet::new();
        while !done(runtime) {
            assert!(start.elapsed() < WAIT, "{:?}", mouth(runtime, 0));
            framer.push(&said[now * BLOCK..][..BLOCK], Instant::now());
            now = (now + 1) % 100;
            runtime.step(0.01);
            shapes.insert(mouth(runtime, 0).0);
            std::thread::sleep(PERIOD);
        }
        shapes
    };
    let open = |r: &Runtime| matches!(mouth(r, 0), (Viseme::Aa, voice, shape) if voice > 0.4 && shape > 0.8);
    until(&mut runtime, &open);
    runtime.world.resource_mut::<Voice>().mute(true);
    until(&mut runtime, &|r| mouth(r, 0) == (Viseme::Sil, 0.0, 0.0));
    runtime.world.resource_mut::<Voice>().mute(false);
    until(&mut runtime, &open);
}

/// What the client itself plays and the microphone picks up 60 ms later is not sent, unless echo cancellation is off.
#[test]
fn what_is_played_here_is_not_sent_back() {
    judged(what_is_played_here_is_not_sent_back_once);
}

fn what_is_played_here_is_not_sent_back_once() {
    stand_in();
    let level = |parts: Parts| {
        let mut link = Link::connect(Connect {
            addr: "127.0.0.1:9".parse().expect("address"),
            certificate: Vec::new(),
            place: InstanceId(1).into(),
        })
        .expect("network thread");
        let (mut framer, frames) = frames();
        let (mut control, mut mixer) = mixer();
        let spec = Spec {
            stereo: false,
            normalise: true,
            spatial: 0.0,
            capacity: BLOCK,
        };
        let mut source = control.add(spec, 1.0).expect("room for a source");
        let mut voice =
            Voice::start(link.voice().expect("a line"), control, Some(frames), Talk::Open).expect("a thread");
        voice.process(parts);
        let (said, mut air) = (vowel(RATE as usize * 6), VecDeque::from(vec![[0.0; BLOCK]; 6]));
        let (start, mut levels) = (Instant::now(), Vec::new());
        for (i, block) in said.chunks(BLOCK).enumerate() {
            let now = start + PERIOD * i as u32;
            std::thread::sleep(now.saturating_duration_since(Instant::now()));
            source.push(block);
            let mut out = [0.0; BLOCK * CHANNELS];
            mixer.render(&mut out);
            air.push_back(std::array::from_fn(|k| out[k * CHANNELS] * 0.5));
            framer.push(&air.pop_front().expect("on its way"), now);
            if i >= 400 {
                levels.push(voice.mouth().level);
            }
        }
        levels.iter().sum::<f32>() / levels.len() as f32
    };
    let all = Parts::default();
    let [off, on] = [Parts { echo: false, ..all }, all].map(level);
    eprintln!("the echo's level as sent: {off} without, {on} with");
    assert!(off > 0.15, "{off}");
    assert!(on < off / 10.0, "{on} of {off}");
}

/// Where the avatar says that its user's mouth is tracked, or its animator takes the mouth, the visemes' shapes stay out;
/// the parameters go on.
#[test]
fn a_tracked_or_animated_mouth_is_left_alone() {
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    let entry = doc.state.entries.len() as u32;
    doc.state.entries.push(Entry {
        external: true,
        ..Entry::new("FT/LipTrackingActive", EntryKind::Bool, 0.0)
    });
    for platform in [Platform::Viseme, Platform::Voice] {
        doc.state
            .entries
            .push(Entry::new(platform.name(), EntryKind::Float, 0.0));
    }
    let package = Package::new(doc, Vec::new());
    let mut runtime = Runtime::default();
    runtime.spawn_package(&package, 0, false, Origin::IDENTITY);
    let mut shape = |tracked: bool, animated: bool| {
        let mut island = runtime.island_mut(0);
        island.set_param(entry, f32::from(u8::from(tracked)));
        island.speak(Mouth {
            viseme: Viseme::Aa,
            level: 0.8,
        });
        for _ in 0..30 {
            island.step(0.01, &mut Default::default());
        }
        let source = if animated {
            PoseSource::Animation
        } else {
            PoseSource::Tracking
        };
        island.animator_mut().expect("an animator").pose_sources[part_index(PosePart::Mouth)] = source;
        let (viseme, voice, shape) = mouth(&runtime, 0);
        assert_eq!((viseme, voice), (Viseme::Aa, 0.8));
        shape
    };
    assert!(shape(false, false) > 0.9);
    assert_eq!(shape(true, false), 0.0);
    assert_eq!(shape(false, true), 0.0);
    assert!(shape(false, false) > 0.9);
}
