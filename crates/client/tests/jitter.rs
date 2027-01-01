//! The jitter buffer and the clock estimate (ADR 0148) under simulated delay, jitter and loss: playback stays near the
//! sent motion, the delay settles near what the network needs and comes back down when it calms, teleports step,
//! parameters blend or step by type, and the clock offset comes out within the round trip's asymmetry.

use std::f64::consts::TAU;

use civbb_client::net::buffer::{Buffer, MAX_DELAY, MIN_DELAY};
use civbb_client::net::clock::{Estimator, expand};
use civbb_client::net::remote::blend;
use civbb_format::state::{Entry, EntryKind, Range, SyncMode};
use civbb_protocol::pose::Pose;

/// A small deterministic generator (xorshift64).
struct Rng(u64);

impl Rng {
    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The sent motion at `t` seconds: walking along x at 1.5 m/s, swaying ±0.5 m in z at 0.5 Hz, so straight-line
/// interpolation has a curve to miss.
fn motion(t: f64) -> [f64; 3] {
    [1.5 * t, 0.0, 0.5 * (TAU * 0.5 * t).sin()]
}

fn pose_at(us: i64) -> Pose {
    let m = motion(us as f64 / 1e6);
    Pose {
        root: Pose::root_from_metres(m.map(|v| v as f32)),
        ..Pose::default()
    }
}

/// One stretch of network conditions: one-way delay, uniform jitter on top, loss rate; times in microseconds.
#[derive(Clone, Copy, Debug)]
struct Net {
    seconds: f64,
    delay: i64,
    jitter: i64,
    loss: f64,
    /// Time between the poses the node relays (ADR 0156), 0 for every one.
    every: i64,
}

/// What playback did over one stretch.
#[derive(Debug, Default)]
struct Stats {
    /// Largest and mean distance between the played root and the sent motion at the playback time, metres.
    max: f64,
    mean: f64,
    /// Largest such distance in the stretch's first second, left out of the others.
    early: f64,
    /// Frames past the newest pose (extrapolated or held).
    past: usize,
    frames: usize,
    /// Delay and target at the end of the stretch, milliseconds.
    delay: f64,
    target: f64,
}

const FRAME: i64 = 11_111;

/// Sends poses as the client does (once per 90 Hz frame when 1/30 s is due) through `stretches` of network, and plays
/// them at 90 Hz frames.
fn simulate(stretches: &[Net], seed: u64) -> Vec<Stats> {
    let mut rng = Rng(seed);
    let total: f64 = stretches.iter().map(|s| s.seconds).sum();
    let end = (total * 1e6) as i64;
    // The stretch at `t`: its index and start in seconds.
    let net_at = |t: i64| {
        let mut start = 0.0;
        for (i, s) in stretches.iter().enumerate() {
            if (t as f64) < (start + s.seconds) * 1e6 {
                return (i, start);
            }
            start += s.seconds;
        }
        (stretches.len() - 1, start - stretches[stretches.len() - 1].seconds)
    };
    // The sender: arrival and sample time of each pose that is not lost.
    let mut arrivals = Vec::new();
    let (mut since, interval) = (0i64, 1_000_000 / 30);
    let mut relayed = i64::MIN / 2;
    let mut now = 0;
    while now < end {
        now += FRAME;
        since += FRAME;
        if since < interval {
            continue;
        }
        since = (since - interval).min(interval);
        let net = stretches[net_at(now).0];
        // Half a pose of slack: the node's slots don't drift with the frames poses are sampled on.
        if now - relayed < net.every - interval / 2 {
            continue;
        }
        relayed = now;
        if rng.unit() < net.loss {
            continue;
        }
        let arrival = now + net.delay + (rng.unit() * net.jitter as f64) as i64;
        arrivals.push((arrival, now));
    }
    arrivals.sort();
    // The receiver, its frames offset from the sender's.
    let mut buffer = Buffer::default();
    let mut stats: Vec<Stats> = stretches.iter().map(|_| Stats::default()).collect();
    let mut pose = Pose::default();
    let (mut next, mut now) = (0, 3_000);
    while now < end {
        while next < arrivals.len() && arrivals[next].0 <= now {
            let (arrival, time) = arrivals[next];
            buffer.push(time, arrival, Box::new(pose_at(time)));
            next += 1;
        }
        let past = buffer.play(now).map(|playback| {
            playback.lerp(&mut pose);
            // Extrapolated, or held.
            playback.t >= 1.0 || std::ptr::eq(playback.a, playback.b)
        });
        if let Some(past) = past {
            let at = now - buffer.delay();
            let want = motion(at as f64 / 1e6);
            let got = pose.root_metres();
            let error = (0..3)
                .map(|i| (f64::from(got[i]) - want[i]).powi(2))
                .sum::<f64>()
                .sqrt();
            let (i, start) = net_at(now);
            let s = &mut stats[i];
            // The first second of each stretch is the delay adapting; errors count after it.
            if (now as f64) > (start + 1.0) * 1e6 {
                s.max = s.max.max(error);
                s.mean += error;
                s.frames += 1;
                s.past += usize::from(past);
            } else {
                s.early = s.early.max(error);
            }
            s.delay = buffer.delay() as f64 / 1e3;
            s.target = buffer.target() as f64 / 1e3;
        }
        now += FRAME;
    }
    for s in &mut stats {
        s.mean /= s.frames.max(1) as f64;
    }
    stats
}

#[test]
fn playback_follows_the_sent_motion_and_the_delay_follows_the_network() {
    let lan = Net {
        seconds: 10.0,
        delay: 1_000,
        jitter: 2_000,
        loss: 0.0,
        every: 0,
    };
    let internet = Net {
        seconds: 10.0,
        delay: 40_000,
        jitter: 40_000,
        loss: 0.05,
        every: 0,
    };
    let bad = Net {
        seconds: 10.0,
        delay: 80_000,
        jitter: 150_000,
        loss: 0.1,
        every: 0,
    };
    let stretches = [lan, internet, bad, lan];
    let stats = simulate(&stretches, 0x9e37_79b9_7f4a_7c15);
    for (net, s) in stretches.iter().zip(&stats) {
        eprintln!(
            "{:>3} ms + {:>3} ms jitter, {:>2.0} % loss: error max {:.1} mm mean {:.2} mm, {:.1} % of frames past the \
             newest pose, delay {:.0} ms (target {:.0})",
            net.delay / 1000,
            net.jitter / 1000,
            net.loss * 100.0,
            s.max * 1e3,
            s.mean * 1e3,
            s.past as f64 * 100.0 / s.frames as f64,
            s.delay,
            s.target
        );
    }
    let [lan, internet, bad, calm] = &stats[..] else {
        unreachable!()
    };
    // A LAN plays at the 100 ms floor, interpolating only, within the quantisation and the sway's chord.
    assert_eq!((lan.delay, lan.target), (100.0, 100.0));
    assert!(lan.max < 0.005 && lan.past == 0, "{lan:?}");
    // Jitter and loss raise the delay to what the network needs and the delay converges on it.
    assert!((100.0..200.0).contains(&internet.target), "{internet:?}");
    assert!((internet.delay - internet.target).abs() < 10.0, "{internet:?}");
    assert!((200.0..MAX_DELAY as f64 / 1e3).contains(&bad.target), "{bad:?}");
    assert!((bad.delay - bad.target).abs() < 20.0, "{bad:?}");
    // Bounded errors: mostly interpolation, extrapolation over gaps.
    assert!(internet.max < 0.012 && internet.mean < 0.0015, "{internet:?}");
    assert!(bad.max < 0.03 && bad.mean < 0.004, "{bad:?}");
    // A calm network brings the delay back down to the floor.
    assert_eq!(calm.delay, MIN_DELAY as f64 / 1e3, "{calm:?}");
    assert!(calm.max < 0.005, "{calm:?}");
}

#[test]
fn playback_follows_the_rates_of_interest_management() {
    // The tick of the node adds up to 17 ms to a home connection.
    let at = |every| Net {
        seconds: 10.0,
        delay: 20_000,
        jitter: 27_000,
        loss: 0.0,
        every,
    };
    let stretches = [at(0), at(66_667), at(200_000), at(0)];
    let stats = simulate(&stretches, 0x9e37_79b9_7f4a_7c15);
    for (net, s) in stretches.iter().zip(&stats) {
        eprintln!(
            "every {:>3} ms: error max {:.1} mm mean {:.2} mm, first second {:.1} mm, {:.1} % of frames past the \
             newest pose, delay {:.0} ms (target {:.0})",
            net.every / 1000,
            s.max * 1e3,
            s.mean * 1e3,
            s.early * 1e3,
            s.past as f64 * 100.0 / s.frames as f64,
            s.delay,
            s.target
        );
    }
    let [full, half, low, near] = &stats[..] else {
        unreachable!()
    };
    assert!(full.max < 0.005 && full.past == 0, "{full:?}");
    assert!(half.max < 0.01 && half.early < 0.01, "{half:?}");
    // The sway's chord over 200 ms is 25 mm; crossing into the band is extrapolated until the delay has grown.
    assert!(low.max < 0.04 && low.early < 0.1, "{low:?}");
    assert!((200.0..350.0).contains(&low.delay), "{low:?}");
    // Coming near again shrinks the delay back to the floor.
    assert_eq!(near.delay, MIN_DELAY as f64 / 1e3, "{near:?}");
}

#[test]
fn a_teleport_steps_instead_of_sliding() {
    let mut buffer = Buffer::default();
    let at = |x: f32| Pose {
        root: Pose::root_from_metres([x, 0.0, 0.0]),
        ..Pose::default()
    };
    // Two poses 33 ms apart, 100 m apart: never shown in between.
    buffer.push(0, 1_000, Box::new(at(0.0)));
    buffer.push(33_333, 34_000, Box::new(at(100.0)));
    let mut pose = Pose::default();
    let mut seen = Vec::new();
    for now in (100_000..250_000).step_by(5_000) {
        buffer.play(now).expect("poses").lerp(&mut pose);
        seen.push(pose.root_metres()[0]);
    }
    assert!(seen.iter().all(|&x| x == 0.0 || x == 100.0), "{seen:?}");
    assert_eq!((seen[0], seen[seen.len() - 1]), (0.0, 100.0));
    // A walk is interpolated 100 ms behind, and extrapolated at most 100 ms past the newest pose.
    let mut buffer = Buffer::default();
    buffer.push(0, 1_000, Box::new(at(0.0)));
    buffer.push(50_000, 51_000, Box::new(at(0.05)));
    buffer.play(125_000).expect("poses").lerp(&mut pose);
    assert!((pose.root_metres()[0] - 0.025).abs() < 1e-3, "{pose:?}");
    buffer.play(400_000).expect("poses").lerp(&mut pose);
    assert!((pose.root_metres()[0] - 0.15).abs() < 1e-3, "{pose:?}");
}

/// Whose line dies while it walks does not walk on the spot until it is back (#267).
#[test]
fn who_is_not_heard_for_a_second_stands_still() {
    let mut walking = Pose::default();
    (walking.platform.velocity, walking.platform.angular_y) = ([0, 0, 512], 64);
    let mut buffer = Buffer::default();
    buffer.push(0, 1_000, Box::new(walking.clone()));
    buffer.push(33_333, 34_000, Box::new(walking.clone()));
    let mut pose = Pose::default();
    let mut at = |buffer: &mut Buffer, now| {
        buffer.play(now).expect("poses").lerp(&mut pose);
        (pose.platform.velocity, pose.platform.angular_y)
    };
    // 100 ms behind: a stall shorter than a second changes nothing.
    assert_eq!(at(&mut buffer, 1_100_000), ([0, 0, 512], 64));
    assert_eq!(at(&mut buffer, 1_200_000), ([0; 3], 0));
    // And on it goes, with where it is now.
    buffer.push(20_000_000, 20_001_000, Box::new(walking));
    assert_eq!(at(&mut buffer, 20_110_000), ([0, 0, 512], 64));
}

#[test]
fn the_head_turned_aside_blends_between_poses() {
    let mut buffer = Buffer::default();
    for (i, aside) in [0, 3000].into_iter().enumerate() {
        let time = i as i64 * 100_000;
        let pose = Pose {
            aside,
            ..Pose::default()
        };
        buffer.push(time, time, Box::new(pose));
    }
    // Halfway between the two, at the delay the buffer starts with.
    let at = 50_000 + buffer.target();
    let mut got = Pose::default();
    buffer.play(at).expect("poses").lerp(&mut got);
    assert_eq!(got.aside, 1500);
}

#[test]
fn floats_blend_and_other_parameters_step() {
    let mut float = Entry::new("f", EntryKind::Float, 0.0);
    float.range = Some(Range::Float {
        min: 0.0,
        max: 1.0,
        bits: 8,
    });
    let mut int = Entry::new("i", EntryKind::Int, 0.0);
    int.range = Some(Range::Int { min: 0, max: 255 });
    // An outfit number that a blend tree reads: no outfit between two is ever shown.
    let mut whole = Entry::new("w", EntryKind::Float, 0.0);
    whole.range = int.range;
    let mut toggle = Entry::new("b", EntryKind::Bool, 0.0);
    for e in [&mut float, &mut int, &mut whole, &mut toggle] {
        e.sync = SyncMode::Owner;
    }
    let entries = [float, int, whole, toggle];
    let (a, b) = ([0u8, 10, 1, 0], [254u8, 20, 3, 1]);
    let at = |t: f32| {
        let mut got = [0.0; 4];
        blend(&entries, &a, &b, t, |i, v| got[i as usize] = v);
        got
    };
    let half = at(0.5);
    assert!((half[0] - 0.5).abs() < 0.01, "{half:?}");
    assert_eq!(half[1..], [10.0, 1.0, 0.0]);
    assert_eq!(at(1.0)[1..], [20.0, 3.0, 1.0]);
    // Not extrapolated.
    assert_eq!(at(2.0), at(1.0));
}

#[test]
fn the_clock_offset_comes_from_the_shortest_round_trip() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let offset = 5_123_456i64;
    let mut estimator = Estimator::default();
    let mut estimate = 0;
    let mut local = 1_000_000i64;
    // 20 ms each way plus queueing: up to 5 ms mostly, up to 60 ms on three legs in ten.
    let mut leg = || {
        let spread = if rng.unit() < 0.7 { 5_000.0 } else { 60_000.0 };
        20_000 + (rng.unit() * spread) as i64
    };
    for _ in 0..20 {
        let (up, down) = (leg(), leg());
        let server = (local + up + offset) as u64;
        estimate = (estimator.pong(local as u64, server, local + up + down)).expect("possible times");
        local += 1_000_000;
    }
    let rtt = estimator.round_trip().expect("pongs");
    eprintln!("offset error {} us, shortest round trip {} us", estimate - offset, rtt);
    // Off by at most half the queueing of the best round trip.
    assert!((estimate - offset).abs() <= (rtt - 40_000) / 2 + 1, "{estimate} {rtt}");
    assert!((estimate - offset).abs() < 5_000, "{estimate}");
}

/// The node is not trusted: times that would overflow the estimate, or a pong to a ping from the future, are none (#249).
#[test]
fn impossible_pongs_are_refused() {
    let mut estimator = Estimator::default();
    for (sent, server) in [(0, 1 << 63), (0, u64::MAX), (1 << 63, 0), (u64::MAX, 0), (1_001, 0)] {
        assert_eq!(estimator.pong(sent, server, 1_000), None, "{sent} {server}");
    }
    assert_eq!(estimator.round_trip(), None);
    assert_eq!(estimator.pong(1_000, 0, 1_000), Some(-1_000));
}

#[test]
fn datagram_times_expand_to_the_nearest_server_time() {
    let now = (5i64 << 32) + 1_000;
    assert_eq!(expand(500, now), now - 500);
    assert_eq!(expand(2_000, now), now + 1_000);
    // Across the wrap of the low 32 bits.
    assert_eq!(expand(u32::MAX, now), (5i64 << 32) - 1);
}
