//! What the node accepts from a client (ADR 0146): rates as token buckets, pose values in range, root speeds, and
//! the counters of what it drops by reason.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use civbb_protocol::pose::{Point, Pose, ROOT_STEP, Update};

/// Pose updates per second a client may send: 30 Hz (design doc §12) with room for jitter.
pub const POSES_PER_SECOND: f64 = 40.0;
/// Pose updates a client may send at once after a quiet spell: two seconds at 30 Hz.
pub const POSE_BURST: f64 = 60.0;
/// Acknowledgements per second a client may send per player the instance holds (it acknowledges each relayed
/// pose); also the burst.
pub const ACKS_PER_PLAYER: f64 = 40.0;
/// Avatar changes a client may make at once; later ones wait for the rate and the newest wins.
pub const AVATAR_BURST: f64 = 5.0;
/// Avatar changes per second after the burst.
pub const AVATARS_PER_SECOND: f64 = 1.0;
/// Requests about things a client may make at once (ADR 0217): each that succeeds is told to everyone in the instance.
pub const THING_BURST: f64 = 10.0;
/// Requests about things per second after the burst: more than two hands do. Those past it are dropped.
pub const THINGS_PER_SECOND: f64 = 4.0;
/// Bytes of script states a client may send per second (ADR 0298), each state counted as [`State::cost`].
///
/// [`State::cost`]: civbb_protocol::script::State::cost
pub const STATE_BYTES_PER_SECOND: f64 = 32.0 * 1024.0;
/// Bytes of script states a client may send at once.
pub const STATE_BYTES_BURST: f64 = 128.0 * 1024.0;
/// Changes of owner and calls of scripts together that a client may send at once; each is told to many.
pub const SCRIPT_BURST: f64 = 100.0;
/// Changes of owner and calls per second after the burst.
pub const SCRIPTS_PER_SECOND: f64 = 50.0;
/// Times a client may say which script module its world runs at once: each is answered with the whole table.
pub const WORLD_BURST: f64 = 5.0;
/// Such times per second after the burst.
pub const WORLDS_PER_SECOND: f64 = 1.0;
/// Pings a client may send at once (ADR 0148); it sends one a second.
pub const PING_BURST: f64 = 5.0;
/// Pings per second after the burst; those past it get no pong.
pub const PINGS_PER_SECOND: f64 = 2.0;
/// Joins a connection may make at once (ADR 0178): each is told to everyone in the instance, as is the leave after it.
pub const JOIN_BURST: f64 = 3.0;
/// Joins per second after the burst. A client refused for it can join before its time outside an instance is over
/// (`connection::JOIN`).
pub const JOINS_PER_SECOND: f64 = 0.25;
/// Voice frames per second a client may send: 50 of 20 ms with room for clocks that run fast.
pub const VOICES_PER_SECOND: f64 = 55.0;
/// Voice frames a client may send at once: half a second held up on the way.
pub const VOICE_BURST: f64 = 25.0;
/// Furthest a pose's or voice frame's time may be from the node's clock, in microseconds: a synced client is off by under half a
/// round trip.
pub const TIME_SLACK: i64 = 1_000_000;
/// Malformed or out-of-range messages a client may send before the node closes its connection.
pub const STRIKES: f64 = 20.0;
/// Strikes forgiven per second.
pub const STRIKES_PER_SECOND: f64 = 1.0;
/// Furthest a goal or bend point may be from the island origin, in avatar-space metres.
pub const REACH: f32 = 8.0;
/// Fastest the root may move between applied updates, in m/s.
pub const MAX_SPEED: f64 = 50.0;
/// Distance the root may move on top of [`MAX_SPEED`], for updates that arrive bunched.
pub const SPEED_SLACK: f64 = 2.0;
/// Jumps past the speed limit (respawns, teleports) a player may make at once.
pub const TELEPORTS: f64 = 3.0;
/// Jumps past the speed limit per second after those.
pub const TELEPORTS_PER_SECOND: f64 = 0.5;
/// Without a pose for this long, a player may have climbed past what ADR 0147 allows on a stair that the node didn't see it walk.
/// In less, a client's 4 m/s don't leave a jump and a step behind on any but the tightest spiral.
pub const SILENCE: Duration = Duration::from_millis(500);

/// A token bucket: `burst` tokens at most, refilled at `rate` per second.
#[derive(Debug)]
pub struct Bucket {
    tokens: f64,
    burst: f64,
    rate: f64,
    at: Instant,
}

impl Bucket {
    /// A full bucket.
    pub fn new(burst: f64, rate: f64) -> Bucket {
        Bucket {
            tokens: burst,
            burst,
            rate,
            at: Instant::now(),
        }
    }

    /// Takes `n` tokens if the bucket holds them.
    pub fn take(&mut self, n: f64) -> bool {
        self.take_at(n, Instant::now())
    }

    /// [`Bucket::take`] at the time `now`.
    pub fn take_at(&mut self, n: f64, now: Instant) -> bool {
        self.refill(now);
        let ok = self.tokens >= n;
        if ok {
            self.tokens -= n;
        }
        ok
    }

    /// When the bucket will hold a token.
    pub fn ready(&mut self) -> Instant {
        self.refill(Instant::now());
        self.at + Duration::from_secs_f64((1.0 - self.tokens).max(0.0) / self.rate)
    }

    /// Whether it will be full at `now`.
    pub fn full_at(&self, now: Instant) -> bool {
        self.held(now) >= self.burst
    }

    fn held(&self, now: Instant) -> f64 {
        (self.tokens + now.duration_since(self.at).as_secs_f64() * self.rate).min(self.burst)
    }

    fn refill(&mut self, now: Instant) {
        self.tokens = self.held(now);
        self.at = now;
    }
}

/// Whether every value `update` carries is one a client can mean. Fields it doesn't carry hold their defaults,
/// which pass, and the fields of its base passed when they arrived.
pub fn in_range(update: &Update) -> bool {
    let p = &update.pose;
    let near = |q: &Point| q.metres().iter().map(|m| m * m).sum::<f32>() <= REACH * REACH;
    p.goals.iter().flatten().all(|g| near(&g.pos))
        && p.bends.iter().flatten().all(near)
        && p.fingers.iter().flatten().flatten().all(|&f| f != i8::MIN)
        && p.eyes.is_none_or(|e| e.look.iter().all(|&a| a != i8::MIN))
        // The view pitch within ±90°.
        && p.look.unsigned_abs() <= 16384
        // The head's turn too.
        && p.aside.unsigned_abs() <= 16384
        && p.platform.gestures.iter().all(|&g| g <= 7)
        // `TrackingType` 0 to 6, `Viseme` 0 to 14, no flag bits beyond `ScaleModified`.
        && p.platform.tracking <= 6
        && p.platform.viseme <= 14
        && p.platform.flags < 128
}

/// Whether `time` (server microseconds, low 32 bits) lies within [`TIME_SLACK`] of the node's clock `now`. What is older was
/// held up on the way ([`Reason::Stale`]); no honest clock runs ahead of the node's that far ([`Reason::Range`], ADR 0171).
pub fn on_time(time: u32, now: u64) -> Result<(), Reason> {
    let ahead = i64::from(time.wrapping_sub(now as u32) as i32);
    if ahead < -TIME_SLACK {
        Err(Reason::Stale)
    } else if ahead > TIME_SLACK {
        Err(Reason::Range)
    } else {
        Ok(())
    }
}

/// Whether the root moved from `from` to `to` faster than [`MAX_SPEED`] over `elapsed`.
pub fn too_fast(from: &Pose, to: &Pose, elapsed: Duration) -> bool {
    let steps = (0..3)
        .map(|i| (f64::from(to.root[i]) - f64::from(from.root[i])).powi(2))
        .sum::<f64>()
        .sqrt();
    steps * f64::from(ROOT_STEP) > MAX_SPEED * elapsed.as_secs_f64() + SPEED_SLACK
}

/// Highest a jump lifts the root at scale 1, in metres: the client's `controller::JUMP` (3 m/s) under its
/// `GRAVITY`.
pub const JUMP_HEIGHT: f64 = 3.0 * 3.0 / (2.0 * 9.81);
/// Highest step the client's controller climbs at scale 1 (`controller::STEP`), in metres.
pub const STEP: f64 = 0.3;
/// Eye height in metres taken as scale 1 when estimating a player's scale from its eye height; below the usual
/// avatar's, so the estimate errs high.
pub const EYE_AT_SCALE_1: f64 = 1.0;
/// Rise allowed on top of a jump and a step, in metres.
pub const CLIMB_SLACK: f64 = 0.5;
/// Metres per second that a floor moved by scripts may carry a player up, where scripts run (ADR 0309).
pub const RIDE: f64 = 5.0;

/// Where a player without flight may climb (ADR 0147). Walking rises at most as far as it goes horizontally (the
/// client's walkable slope is 45°), plus a jump and a step: over any stretch of applied poses, height minus
/// horizontal path rises by no more than that. `low` is the lowest height minus path so far, raised by what floors may
/// have carried the player since.
#[derive(Debug, Clone, Copy, Default)]
pub struct Climb {
    path: f64,
    low: f64,
}

impl Climb {
    /// A climb starting at `pose`: the first one, or one after a teleport.
    pub fn at(pose: &Pose) -> Climb {
        Climb {
            path: 0.0,
            low: pose.root_metres()[1].into(),
        }
    }

    /// The climb after moving from `from` to `to`, or `None` when that rises more than walking and a jump at the
    /// player's scale allow: flying. `carried` is how far a floor may have carried the player up on the way (ADR 0309);
    /// what is not used is gone with the next pose, so standing saves nothing up.
    pub fn step(&self, from: &Pose, to: &Pose, carried: f64) -> Option<Climb> {
        let d = |i: usize| (f64::from(to.root[i]) - f64::from(from.root[i])) * f64::from(ROOT_STEP);
        let path = self.path + (d(0) * d(0) + d(2) * d(2)).sqrt();
        let height = f64::from(to.root[1]) * f64::from(ROOT_STEP) - path;
        let scale = (f64::from(to.platform.eye_height) / 1000.0 / EYE_AT_SCALE_1).max(1.0);
        let low = self.low + carried;
        (height - low <= (JUMP_HEIGHT + STEP) * scale + CLIMB_SLACK).then_some(Climb {
            path,
            low: low.min(height),
        })
    }
}

/// Why the node dropped a message.
#[derive(Debug, Clone, Copy)]
pub enum Reason {
    /// Bytes that are not a message, or past the protocol's bounds.
    Malformed,
    /// Over its kind's rate.
    Rate,
    /// A pose value out of range, or a time ahead of the node's clock.
    Range,
    /// A root jump past the speed limit with no teleport left.
    Speed,
    /// A pose update not newer than the newest applied, or against a base the node no longer has; a pose or voice frame
    /// held up on the way for longer than [`TIME_SLACK`].
    Stale,
    /// An acknowledgement of a player the client is not sent, or of an update it was not sent.
    Spoofed,
    /// The instance's queue was full.
    Busy,
    /// A rise past what walking and a jump allow, where the world forbids flight.
    Flight,
    /// A voice frame of a player whom the hub has muted.
    Muted,
}

/// Messages dropped since the node started, by reason.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Dropped {
    /// [`Reason::Malformed`].
    pub malformed: u64,
    /// [`Reason::Rate`].
    pub rate: u64,
    /// [`Reason::Range`].
    pub range: u64,
    /// [`Reason::Speed`].
    pub speed: u64,
    /// [`Reason::Stale`].
    pub stale: u64,
    /// [`Reason::Spoofed`].
    pub spoofed: u64,
    /// [`Reason::Busy`].
    pub busy: u64,
    /// [`Reason::Flight`].
    pub flight: u64,
    /// [`Reason::Muted`].
    pub muted: u64,
}

/// The node's drop counters, shared by its connections and instances.
#[derive(Debug, Default)]
pub struct Counters([AtomicU64; 9]);

impl Counters {
    /// Counts one message dropped for `reason`.
    pub fn count(&self, reason: Reason) {
        self.0[reason as usize].fetch_add(1, Ordering::Relaxed);
    }

    /// The counts so far.
    pub fn dropped(&self) -> Dropped {
        let [malformed, rate, range, speed, stale, spoofed, busy, flight, muted] =
            self.0.each_ref().map(|c| c.load(Ordering::Relaxed));
        Dropped {
            malformed,
            rate,
            range,
            speed,
            stale,
            spoofed,
            busy,
            flight,
            muted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(height: f64) -> Pose {
        Pose {
            root: Pose::root_from_metres([0.0, height as f32, 0.0]),
            ..Pose::default()
        }
    }

    /// Rises at `speed` in poses at 30 Hz for `seconds`, each step carried by `carried`: the height reached when a
    /// pose is refused, if one is.
    fn rise(speed: f64, seconds: f64, carried: f64) -> Option<f64> {
        let (mut climb, mut from) = (Climb::at(&at(0.0)), at(0.0));
        for i in 1..=(seconds * 30.0) as u32 {
            let height = speed * f64::from(i) / 30.0;
            let to = at(height);
            let Some(next) = climb.step(&from, &to, carried) else {
                return Some(height);
            };
            (climb, from) = (next, to);
        }
        None
    }

    #[test]
    fn a_rise_at_a_lifts_speed_never_ends() {
        assert_eq!(rise(4.0, 30.0, RIDE / 30.0), None);
        let refused = rise(8.0, 30.0, RIDE / 30.0).expect("faster than a lift") / 8.0;
        assert!((0.3..0.6).contains(&refused), "after {refused} s");
        let refused = rise(1.0, 30.0, 0.0).expect("flying");
        assert!((1.2..1.4).contains(&refused), "at {refused} m");
    }

    #[test]
    fn standing_saves_nothing_up() {
        let mut climb = Climb::at(&at(0.0));
        for _ in 0..60 * 30 {
            climb = climb.step(&at(0.0), &at(0.0), RIDE / 30.0).expect("standing");
        }
        assert!(climb.step(&at(0.0), &at(2.0), RIDE / 30.0).is_none());
    }
}
