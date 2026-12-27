//! Voice from microphone to speaker (#222, ADR 0161) without devices: a tone goes through two clients and a loopback node
//! over lines with delay, jitter and loss and is found in the listener's mixer, with its latency measured; the talk key
//! opens the microphone and the avatar's platform values say so; broken frames do no harm.
//!
//! The threads that stand in for devices, lines and the node's PC run before all others ([`stand_in`]), or a loaded PC would
//! wake them late and the tests would judge that (#233, #302); a test that fails while the PC has no time left is repeated
//! ([`judged`]). The client's own threads run as the client starts them.

use std::f32::consts::TAU;
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use civbb_audio::capture::{Framer, frames};
use civbb_audio::mixer::{Mixer, mixer};
use civbb_audio::spatial::Place;
use civbb_audio::{CHANNELS, RATE};
use civbb_client::frame::Runtime;
use civbb_client::net::remote::Library;
use civbb_client::net::{Connect, Event, Link, Network, Status};
use civbb_client::package::Package;
use civbb_client::player::{Input, Player, View};
use civbb_client::voice::{Talk, Voice};
use civbb_core::math::{Pose as Origin, add, scale};
use civbb_node::{Config, Node};
use civbb_protocol::pose::{Platform, Pose};
use civbb_protocol::{InstanceId, PlayerId};

use crate::overload::{judged, stand_in};

const WAIT: Duration = Duration::from_secs(10);
/// What a device hands over at once: 10 ms.
const PERIOD: Duration = Duration::from_millis(10);
const BLOCK: usize = RATE as usize / 100;
/// Until the devices start: a loaded PC takes up to 0.4 s to run a new thread for the first time.
const LEAD: Duration = Duration::from_secs(1);

/// The node's threads.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .on_thread_start(stand_in)
        .build()
        .expect("tokio")
}

fn node(rt: &tokio::runtime::Runtime) -> Node {
    rt.block_on(async {
        Node::start(Config {
            listen: "127.0.0.1:0".parse().expect("address"),
            instances: vec![InstanceId(1)],
            ..Config::default()
        })
    })
    .expect("node starts")
}

fn connect(node: &Node, addr: SocketAddr) -> Link {
    Link::connect(Connect {
        addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    })
    .expect("network thread")
}

/// Joins `node` through `addr` and stands at the origin, where others hear and are heard. Also says who it is.
fn join(node: &Node, addr: SocketAddr) -> (Link, PlayerId) {
    let mut link = connect(node, addr);
    let start = Instant::now();
    let you = loop {
        if let Some(Event::Joined { you }) = link.poll() {
            break you;
        }
        assert!(start.elapsed() < WAIT, "no join in time");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert!(link.send(Pose::default()));
    (link, you)
}

/// Straight ahead and near.
const AHEAD: Place = Place {
    towards: [0.0, 0.0, -1.0],
    gain: 1.0,
};

/// How a line treats packets, each way: a delay, uniform jitter on top (so packets overtake each other), and loss.
#[derive(Clone, Copy, Debug)]
struct Rough {
    delay: Duration,
    jitter: Duration,
    loss: f64,
}

/// Forwards one client's packets to `node` and back, as `rough` says once `on` is set. Ends when nothing comes for two
/// seconds.
fn rough_line(node: SocketAddr, rough: Rough, on: Arc<AtomicBool>, mut seed: u64) -> SocketAddr {
    let line = UdpSocket::bind("127.0.0.1:0").expect("socket");
    let addr = line.local_addr().expect("address");
    let up = UdpSocket::bind("127.0.0.1:0").expect("socket");
    line.set_nonblocking(true).expect("non-blocking");
    up.set_nonblocking(true).expect("non-blocking");
    let mut unit = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    std::thread::spawn(move || {
        stand_in();
        let mut buf = [0; 2048];
        let (mut client, mut last) = (None, Instant::now());
        // When each packet goes on, and whether to the node.
        let mut waiting: Vec<(Instant, bool, Vec<u8>)> = Vec::new();
        while last.elapsed() < Duration::from_secs(2) {
            for to_node in [true, false] {
                let from = if to_node { &line } else { &up };
                while let Ok((n, sender)) = from.recv_from(&mut buf) {
                    if to_node {
                        client = Some(sender);
                    }
                    last = Instant::now();
                    let mut due = last;
                    if on.load(Relaxed) {
                        if unit() < rough.loss {
                            continue;
                        }
                        due += rough.delay + rough.jitter.mul_f64(unit());
                    }
                    waiting.push((due, to_node, buf[..n].to_vec()));
                }
            }
            let now = Instant::now();
            for (_, to_node, packet) in waiting.extract_if(.., |(due, ..)| *due <= now) {
                let _ = match (to_node, client) {
                    (true, _) => up.send_to(&packet, node),
                    (false, Some(client)) => line.send_to(&packet, client),
                    (false, None) => Ok(0),
                };
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    addr
}

/// A sound whose pitch glides from `low` to `high` Hz and back every second, so that every moment of it can be told from
/// the others, with `harmonics`.
fn glide(samples: usize, low: f32, high: f32, harmonics: usize) -> Vec<f32> {
    let (middle, swing, mut phase) = ((low + high) / 2.0, (high - low) / 2.0, 0.0f32);
    (0..samples)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            phase = (phase + (middle - swing * (TAU * t).cos()) / RATE as f32).fract();
            0.16 * (1..=harmonics)
                .map(|k| (TAU * phase * k as f32).sin() / k as f32)
                .sum::<f32>()
        })
        .collect()
}

/// A pure tone, whose waveform survives Opus so that it can be compared. After a lost packet Opus (libopus too) may make it
/// far too loud, which the comparison ignores.
fn tone(samples: usize) -> Vec<f32> {
    glide(samples, 300.0, 1500.0, 1)
}

/// A buzz as a voice makes it, which keeps its loudness after a lost packet.
fn buzz(samples: usize) -> Vec<f32> {
    glide(samples, 100.0, 200.0, 12)
}

/// Runs `each` every [`PERIOD`] from `start` on, `count` times, on a thread of its own as a device does.
fn device<T: Send + 'static>(
    start: Instant,
    count: u32,
    mut each: impl FnMut(u32) -> T + Send + 'static,
) -> std::thread::JoinHandle<Vec<T>> {
    std::thread::spawn(move || {
        stand_in();
        (0..count)
            .map(|i| {
                std::thread::sleep((start + PERIOD * i).saturating_duration_since(Instant::now()));
                each(i)
            })
            .collect()
    })
}

/// A microphone that hears `sound` from `start` on: every block is handed over once it is recorded.
fn microphone(mut framer: Framer, sound: Vec<f32>, start: Instant) -> std::thread::JoinHandle<Vec<()>> {
    device(start + PERIOD, (sound.len() / BLOCK) as u32, move |i| {
        let at = i as usize * BLOCK;
        framer.push(&sound[at..at + BLOCK], start + PERIOD * i);
    })
}

/// What a mixer gives from `start` on, its left side.
fn speaker(mut mixer: Mixer, blocks: u32, start: Instant) -> std::thread::JoinHandle<Vec<Vec<f32>>> {
    device(start, blocks, move |_| {
        let mut out = [0.0; BLOCK * CHANNELS];
        mixer.render(&mut out);
        out.iter().step_by(CHANNELS).copied().collect()
    })
}

/// How far `heard` is behind `said` around sample `at` of `heard`, in samples, and how alike they are there, -1 to 1:
/// over 100 ms, at most 500 ms behind.
fn behind(said: &[f32], heard: &[f32], at: usize) -> (usize, f32) {
    let window = &heard[at..at + RATE as usize / 10];
    let alike = |lag: usize, step: usize| {
        let said = &said[at - lag..];
        let (mut both, mut a, mut b) = (0.0f32, 1e-9f32, 1e-9f32);
        for (x, y) in window.iter().zip(said).step_by(step) {
            (both, a, b) = (both + x * y, a + x * x, b + y * y);
        }
        both / (a * b).sqrt()
    };
    let best = |lags: &mut dyn Iterator<Item = usize>, step| {
        lags.map(|l| (l, alike(l, step)))
            .max_by(|x, y| x.1.total_cmp(&y.1))
            .expect("lags")
    };
    let (rough, _) = best(&mut (0..RATE as usize / 2).step_by(4), 8);
    best(&mut (rough.saturating_sub(8)..rough + 8), 1)
}

/// Sends the tone from one client to another over `rough` lines; the share of it found in what the listener's mixer gives,
/// and its median latency.
fn tone_through(rough: Rough) -> (f64, Duration) {
    let rt = runtime();
    let node = node(&rt);
    let on = Arc::new(AtomicBool::new(false));
    let line = |seed| rough_line(node.addr, rough, on.clone(), seed);
    let (mut talker, who) = join(&node, line(0x9e37_79b9_7f4a_7c15));
    let (mut listener, _) = join(&node, line(0x2545_f491_4f6c_dd1d));
    // Both are somewhere before anyone talks.
    std::thread::sleep(Duration::from_millis(200));
    on.store(true, Relaxed);
    let (framer, frames) = frames();
    let (control, _) = mixer();
    let _talks = Voice::start(talker.voice().expect("a line"), control, Some(frames), Talk::Open).expect("a thread");
    let (control, mixer) = mixer();
    let listens = Voice::start(listener.voice().expect("a line"), control, None, Talk::Off).expect("a thread");
    listens.place([(who, AHEAD)]);

    let seconds = 8;
    let said = tone(RATE as usize * seconds);
    let start = Instant::now() + LEAD;
    let recording = microphone(framer, said.clone(), start);
    let heard = speaker(mixer, seconds as u32 * 100, start)
        .join()
        .expect("the speaker")
        .concat();
    recording.join().expect("the microphone");

    // From the second second on, when the delay has settled.
    let found: Vec<_> = (RATE as usize * 2..heard.len() - RATE as usize / 10)
        .step_by(RATE as usize / 10)
        .map(|at| behind(&said, &heard, at))
        .collect();
    let mut lags: Vec<usize> = found
        .iter()
        .filter(|(_, alike)| *alike > 0.7)
        .map(|(lag, _)| *lag)
        .collect();
    lags.sort_unstable();
    let ms = |lag: usize| lag as f64 * 1e3 / f64::from(RATE);
    eprintln!(
        "{rough:?}: found in {} of {} pieces, {:.0} / {:.0} / {:.0} ms behind",
        lags.len(),
        found.len(),
        lags.first().map_or(0.0, |&l| ms(l)),
        lags.get(lags.len() / 2).map_or(0.0, |&l| ms(l)),
        lags.last().map_or(0.0, |&l| ms(l)),
    );
    let median = lags.get(lags.len() / 2).map_or(0.0, |&l| ms(l));
    (
        lags.len() as f64 / found.len() as f64,
        Duration::from_secs_f64(median / 1e3),
    )
}

#[test]
fn a_tone_arrives_through_two_clients_and_a_node() {
    judged(a_tone_arrives_through_two_clients_and_a_node_once);
}

fn a_tone_arrives_through_two_clients_and_a_node_once() {
    let (share, latency) = tone_through(Rough {
        delay: Duration::ZERO,
        jitter: Duration::ZERO,
        loss: 0.0,
    });
    assert!(share > 0.9, "{share}");
    assert!(latency < Duration::from_millis(120), "{latency:?}");
}

#[test]
fn a_tone_arrives_through_jitter_and_loss() {
    judged(a_tone_arrives_through_jitter_and_loss_once);
}

fn a_tone_arrives_through_jitter_and_loss_once() {
    // Each way of each line: 40 to 80 ms from client to client, and one packet in 25 lost.
    let (share, latency) = tone_through(Rough {
        delay: Duration::from_millis(20),
        jitter: Duration::from_millis(20),
        loss: 0.02,
    });
    // Around a lost packet the codec makes up 20 ms and more of the 100 compared.
    assert!(share > 0.65, "{share}");
    assert!((80..200).contains(&latency.as_millis()), "{latency:?}");
}

#[test]
fn the_talk_key_opens_the_microphone_and_the_avatar_shows_it() {
    judged(the_talk_key_opens_the_microphone_and_the_avatar_shows_it_once);
}

fn the_talk_key_opens_the_microphone_and_the_avatar_shows_it_once() {
    // This thread runs the frames, whose rate is not what is tested.
    stand_in();
    let rt = runtime();
    let node = node(&rt);
    let (mut observer, _) = join(&node, node.addr);
    let mut hears = observer.voice().expect("a line");
    let mut link = connect(&node, node.addr);
    let (framer, frames) = frames();
    let voice = Voice::start(link.voice().expect("a line"), mixer().0, Some(frames), Talk::Push).expect("a thread");
    assert!(link.voice().is_none(), "one line per link");
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    let e = runtime.spawn_package(&package, 0, true, Origin::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.add_network(link);
    runtime.add_voice(voice);
    let start = Instant::now();
    while !matches!(runtime.world.resource::<Network>().status, Status::Joined(_)) {
        assert!(start.elapsed() < WAIT, "no join in time");
        runtime.step(0.005);
        std::thread::sleep(Duration::from_millis(5));
    }
    let recording = microphone(framer, buzz(RATE as usize * 5 / 2), Instant::now());
    // Half a second each without the key, with it and without it again; what arrived in the second half of each.
    let mut last = Instant::now();
    let seen = [false, true, false].map(|talk| {
        runtime.world.resource_mut::<Input>().talk = talk;
        let (mut poses, mut packets, start) = (Vec::new(), 0, Instant::now());
        while start.elapsed() < Duration::from_millis(800) {
            runtime.step(last.elapsed().as_secs_f32());
            last = Instant::now();
            let late = start.elapsed() > Duration::from_millis(400);
            while let Some(e) = observer.poll() {
                if let Event::Pose { pose, .. } = e
                    && late
                {
                    poses.push((pose.platform.voice, pose.platform.flags & Platform::MUTE_SELF != 0));
                }
            }
            while hears.poll().is_some() {
                packets += u32::from(late);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(poses.len() > 5, "{} poses", poses.len());
        (poses, packets)
    });
    recording.join().expect("the microphone");
    for (poses, packets) in [&seen[0], &seen[2]] {
        assert!(poses.iter().all(|&p| p == (0, true)), "{poses:?}");
        assert_eq!(*packets, 0);
    }
    let (poses, packets) = &seen[1];
    // The buzz has an RMS of about 0.14.
    assert!(poses.iter().all(|&(v, muted)| v > 150 && !muted), "{poses:?}");
    assert!((15..=25).contains(packets), "{packets} packets in 400 ms");
}

/// The level of each ear over `blocks`, in dB.
fn levels(blocks: &[Vec<f32>]) -> [f32; CHANNELS] {
    [0, 1].map(|ear| {
        let samples = blocks.iter().flat_map(|b| b.iter().skip(ear).step_by(CHANNELS));
        10.0 * (samples.map(|s| s * s).sum::<f32>() / (blocks.len() * BLOCK) as f32 + 1e-12).log10()
    })
}

#[test]
fn a_player_is_heard_from_where_its_avatar_stands() {
    judged(a_player_is_heard_from_where_its_avatar_stands_once);
}

fn a_player_is_heard_from_where_its_avatar_stands_once() {
    let rt = runtime();
    let node = node(&rt);
    let (mut talker, _) = join(&node, node.addr);
    let (framer, frames) = frames();
    let (control, _) = mixer();
    let _talks = Voice::start(talker.voice().expect("a line"), control, Some(frames), Talk::Open).expect("a thread");
    // The listener looks through its avatar's eyes from the place it gets on joining (ADR 0167).
    let mut link = connect(&node, node.addr);
    let (control, mut mixer) = mixer();
    let voice = Voice::start(link.voice().expect("a line"), control, None, Talk::Off).expect("a thread");
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    let e = runtime.spawn_package(&package, 0, true, Origin::IDENTITY);
    {
        let mut player = runtime.world.resource_mut::<Player>();
        (player.island, player.view) = (Some(e), View::First);
    }
    runtime.add_network(link);
    runtime.add_voice(voice);
    runtime.add_remotes(Library::new(package, None));

    let joining = Instant::now();
    while runtime.world.resource::<Network>().sent == 0 {
        assert!(joining.elapsed() < WAIT, "no place in time");
        runtime.step(0.005);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (at, right) = {
        let player = runtime.world.resource::<Player>();
        (player.pos, player.right())
    };
    let places = [-3.0, 3.0, -12.0].map(|metres| add(at, scale(right, metres)));
    let (each, start) = (200, Instant::now() + LEAD);
    let recording = microphone(framer, buzz(RATE as usize * 2 * places.len()), start);
    let heard = device(start, (each * places.len()) as u32, move |_| {
        let mut out = vec![0.0; BLOCK * CHANNELS];
        mixer.render(&mut out);
        out
    });
    let mut last = Instant::now();
    while !heard.is_finished() {
        let now = (start.elapsed().as_millis() as usize / 10 / each).min(places.len() - 1);
        talker.send(Pose {
            root: Pose::root_from_metres(places[now]),
            ..Pose::default()
        });
        runtime.step(last.elapsed().as_secs_f32());
        last = Instant::now();
        std::thread::sleep(Duration::from_millis(15));
    }
    recording.join().expect("the microphone");
    let heard = heard.join().expect("the speaker");
    // The last half second of each place, when the pitch is the same.
    let [left, right, far] = [0, 1, 2].map(|i| levels(&heard[each * (i + 1) - 50..each * (i + 1)]));
    eprintln!("3 m left {left:.1?}, 3 m right {right:.1?}, 12 m left {far:.1?} dB");
    // The head shades little of a buzz this low.
    assert!(left[0] > left[1] + 2.0, "{left:?}");
    assert!(right[1] > right[0] + 2.0, "{right:?}");
    assert!((left[0] - right[1]).abs() < 2.0, "{left:?} {right:?}");
    assert!(far[0] > far[1] + 2.0, "{far:?}");
    // The falloff takes 13 dB more at 12 m than at 3.
    assert!((11.0..15.0).contains(&(left[0] - far[0])), "{left:?} {far:?}");
}

#[test]
fn broken_frames_do_no_harm() {
    judged(broken_frames_do_no_harm_once);
}

fn broken_frames_do_no_harm_once() {
    let rt = runtime();
    let node = node(&rt);
    let (mut bad, who) = join(&node, node.addr);
    let (mut good, also) = join(&node, node.addr);
    let (mut listener, _) = join(&node, node.addr);
    std::thread::sleep(Duration::from_millis(100));
    let (framer, frames) = frames();
    let _talks = Voice::start(good.voice().expect("a line"), mixer().0, Some(frames), Talk::Open).expect("a thread");
    let (control, mixer) = mixer();
    let listens = Voice::start(listener.voice().expect("a line"), control, None, Talk::Off).expect("a thread");
    listens.place([(who, AHEAD), (also, AHEAD)]);
    let start = Instant::now() + LEAD;
    let recording = microphone(framer, buzz(RATE as usize * 2), start);
    // Any bytes, one packet per 20 ms with counts and times as they should be.
    let line = bad.voice().expect("a line");
    let noise = device(start, 200, move |i| {
        if i % 2 == 0 {
            let packet = (0..1 + i * 7 % 160).map(|k| (i * 31 + k * k * 17) as u8).collect();
            line.send(i as u16 / 2, line.server_time() - 20_000, packet);
        }
    });
    let heard = speaker(mixer, 200, start).join().expect("the speaker");
    recording.join().expect("the microphone");
    noise.join().expect("the noise");
    let loud = heard[50..].iter().filter(|b| b.iter().any(|s| s.abs() > 0.05)).count();
    assert!(loud > 130, "{loud} of 150 blocks");
    assert!(heard.iter().flatten().all(|s| s.abs() <= 0.9));
}
