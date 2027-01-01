//! A lost connection is made again without a restart (#203, ADR 0190): after a line that was dead for a while, and after a node
//! that stayed away for longer than the others are kept, the player is back where it was, with its avatar and its voice; whom
//! the node refuses stays out, unless it only has no room for one who comes back. To the others a player whose line was dead was
//! never away (#267, ADR 0213), and what they set for it holds even when the node started anew.

use std::f32::consts::TAU;
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use bevy_ecs::prelude::Entity;
use civbb_audio::capture::{Framer, frames};
use civbb_audio::mixer::{Mixer, mixer};
use civbb_audio::{CHANNELS, RATE};
use civbb_client::Island;
use civbb_client::frame::Runtime;
use civbb_client::hearing::{Hearing, Other};
use civbb_client::net::remote::{Library, RemotePlayer};
use civbb_client::net::{Connect, Event, Link, Network, Status};
use civbb_client::package::{self, Handle, Package};
use civbb_client::player::{Input, Player};
use civbb_client::voice::{Talk, Voice};
use civbb_core::math::Pose;
use civbb_node::{Config, Node};
use civbb_protocol::{InstanceId, PlayerId};

/// Longer than the 10 s after which a silent line counts as dead, a try and a wait.
const WAIT: Duration = Duration::from_secs(40);
const TICK: Duration = Duration::from_millis(10);

/// A node on a PC of its own: its address and certificate stay the same when it starts again.
struct Home {
    rt: tokio::runtime::Runtime,
    dir: PathBuf,
    addr: SocketAddr,
    max_players: usize,
}

impl Home {
    fn new(name: &str, max_players: usize) -> Home {
        let dir = std::env::temp_dir().join(format!("civbb-reconnect-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        Home {
            rt: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("tokio"),
            dir,
            addr: "127.0.0.1:0".parse().expect("address"),
            max_players,
        }
    }

    fn start(&mut self) -> Node {
        let start = Instant::now();
        loop {
            let config = Config {
                listen: self.addr,
                instances: vec![InstanceId(1)],
                max_players: self.max_players,
                identity: Some(self.dir.join("node.pem")),
                ..Config::default()
            };
            match self.rt.block_on(async { Node::start(config) }) {
                Ok(node) => {
                    self.addr = node.addr;
                    return node;
                }
                // The node before it still says goodbye on its socket.
                Err(e) => assert!(start.elapsed() < WAIT, "{e}"),
            }
            std::thread::sleep(TICK);
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn connect(node: &Node, addr: SocketAddr) -> Link {
    Link::connect(Connect {
        addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    })
    .expect("network thread")
}

/// Forwards one client's packets to `node` and back, none while `cut`. Ends with the test.
pub fn line(node: SocketAddr, cut: Arc<AtomicBool>) -> SocketAddr {
    let line = UdpSocket::bind("127.0.0.1:0").expect("socket");
    let addr = line.local_addr().expect("address");
    let up = UdpSocket::bind("127.0.0.1:0").expect("socket");
    line.set_nonblocking(true).expect("non-blocking");
    up.set_nonblocking(true).expect("non-blocking");
    std::thread::spawn(move || {
        let (mut buf, mut client) = ([0; 2048], None);
        loop {
            while let Ok((n, from)) = line.recv_from(&mut buf) {
                client = Some(from);
                if !cut.load(Relaxed) {
                    let _ = up.send_to(&buf[..n], node);
                }
            }
            while let Ok((n, _)) = up.recv_from(&mut buf) {
                if let Some(client) = client.filter(|_| !cut.load(Relaxed)) {
                    let _ = line.send_to(&buf[..n], client);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    addr
}

fn lean() -> Handle {
    let avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let id = package::generated_id(&avatar);
    Package::named(avatar, Vec::new(), Some(id))
}

/// Metres between two places on the floor.
fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

/// A client on `link`: its player wears the lean avatar and says what `framer` gets.
struct Client {
    runtime: Runtime,
    framer: Framer,
    mixer: Mixer,
    phase: f32,
    said: u32,
    last: Instant,
}

impl Client {
    fn new(mut link: Link) -> Client {
        let package = lean();
        let mut runtime = Runtime::default();
        runtime.add_player();
        let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
        runtime.world.resource_mut::<Player>().island = Some(e);
        let (framer, frames) = frames();
        let (control, mixer) = mixer();
        let line = link.voice().expect("a line");
        let voice = Voice::start(line, control, Some(frames), Talk::Open).expect("a thread");
        runtime.add_network(link);
        runtime.add_voice(voice);
        let mut library = Library::new(lean(), None);
        library.add(&package);
        runtime.add_remotes(library);
        runtime
            .world
            .resource::<Network>()
            .set_avatar(package.content.expect("a named package"));
        Client {
            runtime,
            framer,
            mixer,
            phase: 0.0,
            said: 0,
            last: Instant::now(),
        }
    }

    /// A frame. For as long as the last one took, the player says a buzz with a gliding pitch and a device plays the others.
    fn step(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32();
        let sound: Vec<f32> = (0..(dt * RATE as f32) as u32)
            .map(|_| {
                let t = self.said as f32 / RATE as f32;
                self.said += 1;
                self.phase = (self.phase + (150.0 - 50.0 * (3.0 * TAU * t).cos()) / RATE as f32).fract();
                (1..=12)
                    .map(|k| (TAU * self.phase * k as f32).sin() / k as f32)
                    .sum::<f32>()
                    * 0.16
            })
            .collect();
        self.framer.push(&sound, self.last);
        self.mixer.render(&mut vec![0.0; sound.len() * CHANNELS]);
        self.last = now;
        self.runtime.step(dt.min(0.1));
    }

    fn net(&self) -> &Network {
        self.runtime.world.resource::<Network>()
    }

    fn lost(&self) -> bool {
        matches!(self.net().status, Status::Lost(_))
    }

    fn you(&self) -> Option<PlayerId> {
        match self.net().status {
            Status::Joined(you) => Some(you),
            _ => None,
        }
    }

    fn place(&self) -> [f32; 3] {
        self.runtime.world.resource::<Player>().pos
    }

    /// The others as they are shown: who, by which island, in its own avatar or not, and where.
    fn others(&mut self) -> Vec<(PlayerId, Entity, bool, [f32; 3])> {
        let mut q = self.runtime.world.query::<(Entity, &RemotePlayer, &Island)>();
        (q.iter(&self.runtime.world))
            .map(|(e, r, i)| (r.player, e, r.avatar.is_some(), i.origin.pos))
            .collect()
    }

    /// Whether `other` is there, alone and as it is: in its avatar, where it stands, and heard.
    fn meets(&mut self, other: &Client) -> bool {
        let [(player, _, dressed, pos)] = self.others()[..] else {
            return false;
        };
        let talks = (self.runtime.world.resource::<Voice>().speaking(player)).is_some_and(|s| s.talking);
        Some(player) == other.you() && dressed && talks && apart(pos, other.place()) < 0.05
    }

    fn describe(&mut self) -> String {
        let others = self.others();
        format!("{:?} at {:?}, sees {others:?}", self.net().status, self.place())
    }
}

/// Runs both clients until `done`.
fn until(what: &str, a: &mut Client, b: &mut Client, mut done: impl FnMut(&mut Client, &mut Client) -> bool) {
    let start = Instant::now();
    while !done(a, b) {
        assert!(start.elapsed() < WAIT, "{what}: {}; {}", a.describe(), b.describe());
        a.step();
        b.step();
        std::thread::sleep(TICK);
    }
    eprintln!("{what}: {:.1} s", start.elapsed().as_secs_f32());
}

/// Both meet, then `a` walks off its place.
fn meet(a: &mut Client, b: &mut Client) {
    until("met", a, b, |a, b| a.meets(b) && b.meets(a));
    let from = a.place();
    a.runtime.world.resource_mut::<Input>().forward = 1.0;
    until("walked", a, b, |a, _| apart(a.place(), from) > 1.0);
    a.runtime.world.resource_mut::<Input>().forward = 0.0;
    // For longer than a pose takes: one shown ahead of its time may be in the right place before the last one is there (#355).
    let mut since = Instant::now();
    until("stands", a, b, |a, b| {
        if !(a.meets(b) && b.meets(a)) {
            since = Instant::now();
        }
        since.elapsed() > Duration::from_millis(500)
    });
}

const MUTED: Other = Other {
    volume: 0.5,
    muted: true,
};

#[test]
fn after_a_dead_line_the_player_is_back_where_it_was_among_the_same_others() {
    let mut home = Home::new("line", 80);
    let node = home.start();
    let cut = Arc::new(AtomicBool::new(false));
    let mut a = Client::new(connect(&node, line(node.addr, cut.clone())));
    let mut b = Client::new(connect(&node, node.addr));
    meet(&mut a, &mut b);
    let (was, place, seen) = (a.you(), a.place(), a.others());
    *a.runtime.world.resource_mut::<Hearing>().other_mut(seen[0].0) = MUTED;
    // Nor does it ever go away for the other: the same island, where it stood.
    let still = b.others();
    *b.runtime.world.resource_mut::<Hearing>().other_mut(still[0].0) = MUTED;
    let stands = |a: &Client, b: &mut Client| {
        let [(player, e, dressed, pos)] = b.others()[..] else {
            panic!("{}", b.describe());
        };
        let same = (player, e, dressed) == (still[0].0, still[0].1, true);
        assert!(same && apart(pos, a.place()) < 0.1, "{:?}; {}", a.place(), b.describe());
        true
    };

    // A busy PC takes longer to be back than the others are kept by default.
    a.runtime.world.resource_mut::<Network>().hold = WAIT;
    cut.store(true, Relaxed);
    until("lost", &mut a, &mut b, |a, b| stands(a, b) && a.lost());
    assert_eq!(a.others(), seen, "the others stand still");
    assert!(a.net().summary().starts_with("reconnecting ("), "{}", a.net().summary());
    cut.store(false, Relaxed);
    until("back", &mut a, &mut b, |a, b| stands(a, b) && a.you().is_some());
    assert_eq!(a.you(), was, "the same number");
    until("heard", &mut a, &mut b, |a, b| stands(a, b) && a.meets(b) && b.meets(a));
    assert!(apart(a.place(), place) < 0.01, "in its old place: {:?}", a.place());
    assert_eq!(a.others(), seen, "the other never went away");
    assert_eq!(a.runtime.world.resource::<Hearing>().other(seen[0].0), MUTED);
    assert_eq!(b.runtime.world.resource::<Hearing>().other(still[0].0), MUTED);
}

#[test]
fn after_a_node_that_stayed_away_everybody_is_back() {
    let mut home = Home::new("node", 80);
    let node = home.start();
    let mut a = Client::new(connect(&node, node.addr));
    let mut b = Client::new(connect(&node, node.addr));
    meet(&mut a, &mut b);
    let (places, seen) = ([a.place(), b.place()], a.others());
    *a.runtime.world.resource_mut::<Hearing>().other_mut(seen[0].0) = MUTED;

    node.close();
    drop(node);
    until("lost", &mut a, &mut b, |a, b| a.lost() && b.lost());
    assert_eq!(a.others(), seen, "the other stands still");
    until("let go", &mut a, &mut b, |a, b| {
        a.others().is_empty() && b.others().is_empty()
    });
    assert!(a.lost() && b.lost(), "still trying: {}; {}", a.describe(), b.describe());

    let _node = home.start();
    until("back", &mut a, &mut b, |a, b| a.meets(b) && b.meets(a));
    for (now, before) in [a.place(), b.place()].into_iter().zip(places) {
        assert!(apart(now, before) < 0.01, "in its old place: {now:?}, not {before:?}");
    }
    // The node counts from 0 again: what was set for the other holds under its new number, and nobody else inherits it.
    let (you, other) = (a.you().expect("back"), b.you().expect("back"));
    let hearing = a.runtime.world.resource::<Hearing>();
    assert_eq!([other, you].map(|p| hearing.other(p)), [MUTED, Other::default()]);
}

/// The first event that is not about others.
fn next(link: &mut Link) -> Event {
    let start = Instant::now();
    loop {
        match link.poll() {
            Some(e @ (Event::Joined { .. } | Event::Lost(_) | Event::Ended(_))) => return e,
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(1)),
        }
        assert!(start.elapsed() < WAIT, "nothing in time");
    }
}

#[test]
fn a_refusal_ends_it() {
    let mut home = Home::new("refusal", 1);
    let node = home.start();
    let mut inside = connect(&node, node.addr);
    assert!(matches!(next(&mut inside), Event::Joined { .. }));
    let full = next(&mut connect(&node, node.addr));
    assert_eq!(
        full,
        Event::Ended("join refused: the instance or the node is full".into())
    );
    // Not the node it trusts.
    let (certificate, _) = civbb_node::dev::server_config(None).expect("a certificate");
    let other = Connect {
        addr: node.addr,
        certificate: certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    };
    let other = next(&mut Link::connect(other).expect("network thread"));
    assert!(matches!(other, Event::Ended(_)), "{other:?}");
    // In the middle of a session; the instance opens again, but whoever was there does not come back.
    assert!(home.rt.block_on(node.manager.close(InstanceId(1))));
    assert_eq!(
        next(&mut inside),
        Event::Ended("refused: the instance was closed".into())
    );
    home.rt
        .block_on(async { node.manager.open(InstanceId(1), None).map(|_| ()) })
        .expect("opens again");
    std::thread::sleep(Duration::from_millis(1500));
    let players = home.rt.block_on(node.manager.players(InstanceId(1)));
    assert!(players.expect("the instance").is_empty());
}

#[test]
fn who_comes_back_to_a_full_instance_waits_for_a_place() {
    let mut home = Home::new("full", 1);
    let node = home.start();
    let cut = Arc::new(AtomicBool::new(false));
    let mut link = connect(&node, line(node.addr, cut.clone()));
    assert!(matches!(next(&mut link), Event::Joined { .. }));
    node.close();
    drop(node);
    assert!(matches!(next(&mut link), Event::Lost(_)));
    cut.store(true, Relaxed);
    let node = home.start();
    let mut quicker = connect(&node, node.addr);
    assert!(matches!(next(&mut quicker), Event::Joined { .. }));
    cut.store(false, Relaxed);
    let full = loop {
        match next(&mut link) {
            Event::Lost(why) if why.contains("full") => break why,
            Event::Lost(_) => {}
            e => panic!("{e:?}"),
        }
    };
    eprintln!("{full}");
    drop(quicker);
    while !matches!(next(&mut link), Event::Joined { .. }) {}
}
