//! The jitter buffer of a voice (ADR 0161) under simulated networks: the delay is what the network needs and no more, lost
//! packets are concealed and pauses are not, a sound card that runs fast or slow does not build up delay.

use civbb_audio::playout::{FRAME_US, MAX_DELAY, Playout, Step};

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

    fn below(&mut self, n: i64) -> i64 {
        (self.unit() * n as f64) as i64
    }
}

/// Network and speaker for a while; times in microseconds.
#[derive(Clone, Copy, Debug)]
struct Net {
    seconds: i64,
    delay: i64,
    /// Uniform on top of the delay.
    jitter: i64,
    loss: f64,
    /// The speaker's sound card gives this many samples more per million.
    fast: f64,
}

const LAN: Net = Net {
    seconds: 20,
    delay: 500,
    jitter: 1_000,
    loss: 0.0,
    fast: 0.0,
};

/// What was heard in one stretch, its first two seconds left out.
#[derive(Debug, Default)]
struct Heard {
    played: usize,
    concealed: usize,
    /// Delays from recording to mixing, in milliseconds.
    delays: Vec<f64>,
}

impl Heard {
    fn delay(&self, share: f64) -> f64 {
        let mut d = self.delays.clone();
        d.sort_by(f64::total_cmp);
        d[((d.len() - 1) as f64 * share) as usize]
    }
}

/// How far ahead of the mixer packets are decoded, as [`civbb_audio::speaker::Speaker`] does for 10 ms callbacks.
const LEAD: i64 = 17_000;

/// Someone talks three seconds of every four through `stretches`; a mixer takes 10 ms every 10 ms, filled every 5 ms.
fn simulate(stretches: &[Net], seed: u64) -> Vec<Heard> {
    let mut rng = Rng(seed);
    let (mut arrivals, mut starts, mut start) = (Vec::new(), Vec::new(), 0);
    let mut seq = 65_000u16;
    for net in stretches {
        starts.push(start);
        let end = start + net.seconds * 1_000_000;
        let mut time = start;
        while time < end {
            if time % 4_000_000 < 3_000_000 {
                // Sent once it is recorded in full, when the device next hands over.
                let sent = time + FRAME_US + rng.below(3_000);
                if rng.unit() >= net.loss {
                    arrivals.push((sent + net.delay + rng.below(net.jitter), seq, time));
                }
                seq = seq.wrapping_add(1);
            }
            time += (FRAME_US as f64 * (1.0 - net.fast / 1e6)).round() as i64;
        }
        start = end;
    }
    arrivals.sort_unstable();
    let mut heard: Vec<Heard> = stretches.iter().map(|_| Heard::default()).collect();
    let (mut playout, mut next, mut queued) = (Playout::default(), 0, 0i64);
    for now in (0..start).step_by(5_000) {
        while next < arrivals.len() && arrivals[next].0 <= now {
            let (arrival, seq, time) = arrivals[next];
            playout.push(seq, time, arrival, vec![1]);
            next += 1;
        }
        let i = starts.partition_point(|&s| s <= now) - 1;
        let h = &mut heard[i];
        let settled = now - starts[i] > 2_000_000;
        while queued < LEAD {
            match playout.next(now + queued, LEAD) {
                Step::Wait => break,
                Step::Conceal => {
                    queued += FRAME_US;
                    h.concealed += usize::from(settled);
                }
                Step::Play { after, speed, .. } => {
                    queued += after;
                    if settled {
                        h.played += 1;
                        h.delays
                            .push((now + queued - playout.playing().expect("a frame")) as f64 / 1e3);
                    }
                    queued += (FRAME_US as f64 / speed) as i64;
                }
            }
        }
        if now % 10_000 == 0 {
            queued = (queued - 10_000).max(0);
        }
    }
    for (net, h) in stretches.iter().zip(&heard) {
        eprintln!(
            "{:>3} ms + {:>3} ms jitter, {:>2.0} % loss, {:>4} ppm: {} played, {} concealed, delay {:.0} / {:.0} / {:.0} ms",
            net.delay / 1000,
            net.jitter / 1000,
            net.loss * 100.0,
            net.fast,
            h.played,
            h.concealed,
            h.delay(0.0),
            h.delay(0.5),
            h.delay(1.0)
        );
    }
    heard
}

/// Frames recorded in a stretch of [`LAN`]'s length after its first two seconds.
const FRAMES: usize = 13 * 50;
/// Pauses in it: each is concealed for three frames, until it is known to be one.
const PAUSES: usize = 5;

#[test]
fn the_delay_is_what_the_network_needs() {
    let internet = Net {
        delay: 20_000,
        jitter: 30_000,
        loss: 0.05,
        ..LAN
    };
    let bad = Net {
        delay: 60_000,
        jitter: 120_000,
        loss: 0.1,
        ..LAN
    };
    let heard = simulate(&[LAN, internet, bad, LAN], 0x9e37_79b9_7f4a_7c15);
    let [lan, internet, bad, calm] = &heard[..] else {
        unreachable!()
    };
    for lan in [lan, calm] {
        assert!(lan.played.abs_diff(FRAMES) <= 3, "{} played", lan.played);
        assert_eq!(lan.concealed, 3 * PAUSES);
    }
    // 20 ms of recording, 17 ms ahead of the mixer, the margin and up to 4 ms of jitter.
    assert!(lan.delay(0.5) < 50.0 && lan.delay(1.0) < 55.0, "{}", lan.delay(1.0));
    // At most 53 ms on the way; what is concealed is little more than what was lost.
    assert!((80.0..110.0).contains(&internet.delay(0.5)), "{}", internet.delay(0.5));
    assert!(internet.played > FRAMES * 92 / 100, "{} played", internet.played);
    assert!(
        internet.concealed < FRAMES * 9 / 100 + 3 * PAUSES,
        "{}",
        internet.concealed
    );
    assert!((160.0..260.0).contains(&bad.delay(0.5)), "{}", bad.delay(0.5));
    assert!(bad.played > FRAMES * 82 / 100, "{} played", bad.played);
    // A calm network brings the delay down again with the next pause.
    assert!(calm.delay(0.5) < 60.0, "{}", calm.delay(0.5));
}

#[test]
fn a_fast_or_slow_sound_card_builds_up_no_delay() {
    for fast in [-500.0, 500.0] {
        // One minute without a pause would add 30 ms.
        let mut playout = Playout::default();
        let (mut queued, mut sent, mut delays) = (0i64, 0i64, Vec::new());
        let step = (FRAME_US as f64 * (1.0 - fast / 1e6)) as i64;
        for now in (0..60_000_000).step_by(5_000) {
            while sent * step + FRAME_US <= now {
                playout.push(sent as u16, sent * step, now, vec![1]);
                sent += 1;
            }
            while queued < LEAD {
                let Step::Play { after, speed, .. } = playout.next(now + queued, LEAD) else {
                    break;
                };
                queued += after;
                delays.push(now + queued - playout.playing().expect("a frame"));
                queued += (FRAME_US as f64 / speed) as i64;
            }
            if now % 10_000 == 0 {
                queued = (queued - 10_000).max(0);
            }
        }
        let late = &delays[delays.len() / 2..];
        let (least, most) = (late.iter().min().expect("frames"), late.iter().max().expect("frames"));
        eprintln!("{fast} ppm: delay {least} to {most} us, first {}", delays[0]);
        assert!(delays.len() > 2_900, "{} played", delays.len());
        assert!(*least > 30_000 && *most < 65_000, "{least} to {most} us");
    }
}

#[test]
fn a_voice_held_up_does_not_stay_behind() {
    let mut playout = Playout::default();
    let (mut queued, mut delays) = (0i64, Vec::new());
    for now in (0..6_000_000i64).step_by(5_000) {
        // Between 2 and 2.4 s nothing gets through, then everything does.
        let seq = now / FRAME_US - 1;
        if now % FRAME_US == 0 && seq >= 0 && !(2_000_000..2_400_000).contains(&now) {
            let first = if now == 2_400_000 { 99 } else { seq };
            for seq in first..=seq {
                playout.push(seq as u16, seq * FRAME_US, now, vec![1]);
            }
        }
        while queued < LEAD {
            match playout.next(now + queued, LEAD) {
                Step::Wait => break,
                Step::Conceal => queued += FRAME_US,
                Step::Play { after, speed, .. } => {
                    queued += after;
                    delays.push((now, now + queued - playout.playing().expect("a frame")));
                    queued += (FRAME_US as f64 / speed) as i64;
                }
            }
        }
        if now % 10_000 == 0 {
            queued = (queued - 10_000).max(0);
        }
    }
    let after: Vec<_> = delays.iter().filter(|(now, _)| *now > 2_500_000).collect();
    let most = after.iter().map(|(_, d)| *d).max().expect("frames");
    eprintln!("{} frames after the hold-up, at most {most} us behind", after.len());
    // Twenty late packets of 128 raise the delay itself until they are forgotten.
    assert!(most <= MAX_DELAY + 100_000, "{most} us");
    let last = after[after.len() - 1].1;
    assert!(last < 150_000, "still {last} us behind at the end");
}

#[test]
fn any_times_and_counts_are_survived() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let mut playout = Playout::default();
    let mut played = 0;
    for i in 0..200_000i64 {
        let now = i * 5_000;
        for _ in 0..rng.below(4) {
            // One in ten is off by up to three seconds, the others by up to 100 ms.
            let off = if rng.unit() < 0.1 { 3_000_000 } else { 100_000 };
            let time = now + rng.below(2 * off) - off;
            playout.push(rng.below(65_536) as u16, time, now, vec![1]);
        }
        // As often as a full buffer takes at most.
        for _ in 0..8 {
            match playout.next(now, LEAD) {
                Step::Wait => break,
                Step::Conceal => {}
                Step::Play { after, speed, .. } => {
                    assert!((0..=LEAD).contains(&after) && (0.98..1.02).contains(&speed));
                    played += 1;
                }
            }
        }
    }
    assert!(played > 1_000, "{played}");
}
