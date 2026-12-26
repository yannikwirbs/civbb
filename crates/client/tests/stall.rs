//! A line that stalls (#236, ADR 0171; #240, ADR 0175): whatever it held or lost for seconds, the one talking or listening
//! through it stays in the instance, and the talker is heard again within a second. Every case is a test of its own, so that
//! they run side by side.
//!
//! The threads that stand in for devices, lines and the node's PC run before all others (#233). A run that fails on a PC with no
//! time left is repeated ([`unless_overloaded`], #286).

use std::f32::consts::TAU;
use std::net::{SocketAddr, UdpSocket};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use civbb_audio::capture::frames;
use civbb_audio::mixer::mixer;
use civbb_audio::spatial::Place;
use civbb_audio::{CHANNELS, RATE};
use civbb_client::net::{Connect, Event, Link};
use civbb_client::voice::{Talk, Voice};
use civbb_node::{Config, Node};
use civbb_protocol::pose::Pose;
use civbb_protocol::{InstanceId, PlayerId};

use crate::overload::{stand_in, unless_overloaded};

const WAIT: Duration = Duration::from_secs(10);
/// What a device hands over at once: 10 ms.
const PERIOD: Duration = Duration::from_millis(10);
const BLOCK: usize = RATE as usize / 100;
/// Until the devices start: a loaded PC takes up to 0.4 s to run a new thread for the first time.
const LEAD: Duration = Duration::from_secs(1);
/// Each way through the line while it works.
const DELAY: Duration = Duration::from_millis(20);
/// Talking before the first stall and after each.
const TALK: Duration = Duration::from_secs(2);

/// What a stalled line does with packets.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stall {
    /// Delivers them all at once when it works again.
    Hold,
    Lose,
}

/// When a line stalls, once that is known. The line ends when only its thread still has this.
type Stalls = Arc<OnceLock<Vec<(Instant, Instant)>>>;

/// Forwards one client's packets to `node` and back, but stalls during each of `stalls`.
fn line(node: SocketAddr, stall: Stall, stalls: &Stalls) -> SocketAddr {
    let stalls = stalls.clone();
    let line = UdpSocket::bind("127.0.0.1:0").expect("socket");
    let addr = line.local_addr().expect("address");
    let up = UdpSocket::bind("127.0.0.1:0").expect("socket");
    line.set_nonblocking(true).expect("non-blocking");
    up.set_nonblocking(true).expect("non-blocking");
    std::thread::spawn(move || {
        stand_in();
        let mut buf = [0; 2048];
        let mut client = None;
        let mut waiting: Vec<(Instant, bool, Vec<u8>)> = Vec::new();
        while Arc::strong_count(&stalls) > 1 {
            for to_node in [true, false] {
                let from = if to_node { &line } else { &up };
                while let Ok((n, sender)) = from.recv_from(&mut buf) {
                    if to_node {
                        client = Some(sender);
                    }
                    let now = Instant::now();
                    let end = (stalls.get().into_iter().flatten())
                        .find(|(from, to)| (*from..*to).contains(&now))
                        .map(|s| s.1);
                    if end.is_none() || stall == Stall::Hold {
                        waiting.push((end.unwrap_or(now) + DELAY, to_node, buf[..n].to_vec()));
                    }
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

/// Joins `node` through `addr`. Also says who it is. `Err` if that took too long: no line stalls yet.
fn join(node: &Node, addr: SocketAddr) -> Result<(Link, PlayerId), String> {
    let mut link = Link::connect(Connect {
        addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: InstanceId(1).into(),
    })
    .expect("network thread");
    let start = Instant::now();
    loop {
        if let Some(Event::Joined { you }) = link.poll() {
            return Ok((link, you));
        }
        if start.elapsed() > WAIT {
            return Err("no join in time".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Whose line stalls.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Whose {
    Talker,
    /// The one who hears the talker and sees [`MOVERS`] more players move.
    Listener,
}
use Whose::{Listener, Talker};

/// Players who fill the listener's line, and the bytes of parameters each changes all the time: together they weigh as much
/// as a dozen players who change none, and cost the PC a sixth of what those would.
const MOVERS: usize = 4;
const PARAMS: usize = 120;

/// Blocks counted at a time, and more than how many of them are heard when all is well: the buzz is quieter than that around the
/// ends of its glide, a tenth of the time.
const COUNTED: usize = 95;
const WELL: usize = 75;

/// Someone talks and moves without a pause while a line stalls for each of `lengths`, [`TALK`] apart.
fn talk_through(whose: Whose, stall: Stall, lengths: &[Duration]) {
    unless_overloaded(|| talk_once(whose, stall, lengths));
}

/// One run of [`talk_through`].
fn talk_once(whose: Whose, stall: Stall, lengths: &[Duration]) -> Result<(), String> {
    // In place of the frames of every client.
    stand_in();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .on_thread_start(stand_in)
        .build()
        .expect("tokio");
    let node = runtime
        .block_on(async {
            Node::start(Config {
                listen: "127.0.0.1:0".parse().expect("address"),
                instances: vec![InstanceId(1)],
                ..Config::default()
            })
        })
        .expect("node starts");
    let stalls = Stalls::default();
    let stalling = line(node.addr, stall, &stalls);
    let through = |who| if who == whose { stalling } else { node.addr };
    let (mut talker, who) = join(&node, through(Talker))?;
    let (mut listener, _) = join(&node, through(Listener))?;
    let movers = if whose == Listener { MOVERS } else { 0 };
    let mut movers = (0..movers)
        .map(|_| Ok(join(&node, node.addr)?.0))
        .collect::<Result<Vec<_>, String>>()?;
    let (mut framer, frames) = frames();
    let _talks = Voice::start(talker.voice().expect("a line"), mixer().0, Some(frames), Talk::Open).expect("a thread");
    let (control, mut mixer) = mixer();
    let listens = Voice::start(listener.voice().expect("a line"), control, None, Talk::Off).expect("a thread");
    let ahead = Place {
        towards: [0.0, 0.0, -1.0],
        gain: 1.0,
    };
    listens.place([(who, ahead)]);

    let start = Instant::now() + LEAD;
    let mut end = start;
    let times: Vec<_> = lengths
        .iter()
        .map(|&length| {
            let from = end + TALK;
            end = from + length;
            (from, end)
        })
        .collect();
    end += TALK;
    stalls.set(times.clone()).expect("set once");

    // A microphone and a loudspeaker: each block goes in once it is recorded, and says whether one was heard.
    let blocks = (end - start).as_millis() as u32 / 10;
    let devices = std::thread::spawn(move || {
        stand_in();
        let (mut phase, mut recorded) = (0.0f32, 0);
        (0..blocks)
            .map(|i| {
                std::thread::sleep((start + PERIOD * (i + 1)).saturating_duration_since(Instant::now()));
                let said: Vec<f32> = (0..BLOCK)
                    .map(|_| {
                        // A buzz whose pitch glides: Opus takes a steady one for noise and stops sending it.
                        let turn = TAU * recorded as f32 / RATE as f32;
                        phase = (phase + (150.0 - 50.0 * turn.cos()) / RATE as f32).fract();
                        recorded += 1;
                        0.16 * (1..=12).map(|k| (TAU * phase * k as f32).sin() / k as f32).sum::<f32>()
                    })
                    .collect();
                framer.push(&said, start + PERIOD * i);
                let mut out = [0.0; BLOCK * CHANNELS];
                mixer.render(&mut out);
                out.iter().any(|s| s.abs() > 0.03)
            })
            .collect::<Vec<bool>>()
    });
    let (mut ended, mut seen) = (None, Vec::new());
    for i in 0.. {
        let pose = Pose {
            heading: i,
            ..Pose::default()
        };
        for mover in &mut movers {
            mover.send(Pose {
                params: vec![i as u8; PARAMS],
                ..pose.clone()
            });
            while mover.poll().is_some() {}
        }
        talker.send(pose.clone());
        listener.send(pose);
        let (stalled, other) = match whose {
            Talker => (&mut talker, &mut listener),
            Listener => (&mut listener, &mut talker),
        };
        while other.poll().is_some() {}
        while let Some(event) = stalled.poll() {
            match event {
                Event::Lost(why) | Event::Ended(why) => ended = Some((start.elapsed(), why)),
                Event::Pose { .. } => seen.push(Instant::now()),
                _ => {}
            }
        }
        if devices.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(33));
    }
    let heard = devices.join().expect("the devices");
    let blocks = |from: Instant| &heard[(from - start).as_millis() as usize / 10..];
    let first = |to: Instant| blocks(to).iter().position(|&h| h).map(|n| PERIOD * n as u32);
    let loud = |from: Instant| blocks(from)[..COUNTED].iter().filter(|&&h| h).count();
    let before = loud(start + LEAD);
    let after: Vec<_> = (times.iter())
        .map(|&(_, to)| (first(to), loud(to + Duration::from_secs(1))))
        .collect();
    let sees = times.iter().map(|&(_, to)| Some(*seen.iter().find(|t| **t > to)? - to));
    let run = format!(
        "{whose:?} {stall:?} {lengths:?}: of {COUNTED} blocks {before} heard before the stall, after it (heard again, blocks a \
         second later) {after:?}, sees others after {:?}, ended {ended:?}, {:?}",
        sees.collect::<Vec<_>>(),
        node.dropped()
    );
    eprintln!("{run}");
    assert_eq!(node.dropped().range, 0);
    let again =
        |&(first, later): &(Option<Duration>, usize)| first.is_some_and(|t| t < Duration::from_secs(1)) && later > WELL;
    if before > WELL && ended.is_none() && after.iter().all(again) {
        Ok(())
    } else {
        Err(run)
    }
}

const SHORT: Duration = Duration::from_millis(1300);
const MIDDLE: Duration = Duration::from_secs(2);
const LONG: Duration = Duration::from_secs(4);

#[test]
fn a_line_that_holds_for_1300_ms() {
    talk_through(Talker, Stall::Hold, &[SHORT]);
}

#[test]
fn a_line_that_holds_for_2_s() {
    talk_through(Talker, Stall::Hold, &[MIDDLE]);
}

#[test]
fn a_line_that_holds_for_4_s() {
    talk_through(Talker, Stall::Hold, &[LONG]);
}

#[test]
fn a_line_that_loses_for_1300_ms() {
    talk_through(Talker, Stall::Lose, &[SHORT]);
}

#[test]
fn a_line_that_loses_for_2_s() {
    talk_through(Talker, Stall::Lose, &[MIDDLE]);
}

#[test]
fn a_line_that_loses_for_4_s() {
    talk_through(Talker, Stall::Lose, &[LONG]);
}

#[test]
fn a_line_that_loses_again_and_again() {
    talk_through(Talker, Stall::Lose, &[SHORT, SHORT, MIDDLE]);
}

#[test]
fn a_listeners_line_that_holds_for_4_s() {
    talk_through(Listener, Stall::Hold, &[LONG]);
}

#[test]
fn a_listeners_line_that_loses_for_1300_ms() {
    talk_through(Listener, Stall::Lose, &[SHORT]);
}

#[test]
fn a_listeners_line_that_loses_for_2_s() {
    talk_through(Listener, Stall::Lose, &[MIDDLE]);
}

#[test]
fn a_listeners_line_that_loses_for_4_s() {
    talk_through(Listener, Stall::Lose, &[LONG]);
}

#[test]
fn a_listeners_line_that_loses_again_and_again() {
    talk_through(Listener, Stall::Lose, &[SHORT, SHORT, MIDDLE]);
}
