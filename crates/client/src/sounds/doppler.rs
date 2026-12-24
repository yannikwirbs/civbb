//! How far the Doppler effect shifts a sound (ADR 0195): from how its distance to the listener changes from frame to frame,
//! smooth however unevenly it does.

/// The speed of sound in metres per second.
const SOUND: f32 = 343.0;
/// The most a sound is shifted, as a share of its speed, up or down.
const MOST: f32 = 0.5;
/// Closer than about this, in metres, passing the listener's middle is no sudden turn from coming to going.
const NEAR: f32 = 0.25;
/// Frames the middle speed is taken from, so that a jump of one or two frames is none.
const FRAMES: usize = 5;
/// Seconds in which the speed goes 63 % of the way to a new one.
const SMOOTH: f32 = 0.1;

/// The speed of one source away from the listener. At first it has none.
#[derive(Default)]
pub(crate) struct Doppler {
    distance: Option<f32>,
    /// Of the last frames, in metres per second, in a ring.
    speeds: [f32; FRAMES],
    next: usize,
    speed: f32,
}

impl Doppler {
    /// The source is `distance` metres away, `dt` seconds after the last time.
    pub(crate) fn step(&mut self, distance: f32, dt: f32) {
        let distance = distance.hypot(NEAR);
        if !distance.is_finite() {
            *self = Doppler::default();
        } else if dt > 0.0 {
            let fastest = MOST * SOUND;
            let speed = (self.distance.replace(distance)).map_or(0.0, |last| (distance - last) / dt);
            self.speeds[self.next] = speed.clamp(-fastest, fastest);
            self.next = (self.next + 1) % FRAMES;
            let mut sorted = self.speeds;
            sorted.sort_unstable_by(f32::total_cmp);
            self.speed += (sorted[FRAMES / 2] - self.speed) * (1.0 - (-dt / SMOOTH).exp());
        }
    }

    /// What the sound's own speed is multiplied by at `level`, Unity's Doppler level times the spatial blend. This is how much
    /// faster or slower a sound arrives that is late by `level` times its way; so in and out again it keeps its time.
    pub(crate) fn factor(&self, level: f32) -> f32 {
        1.0 - (level * self.speed / SOUND).clamp(-MOST, MOST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::buffer::Buffer;
    use civbb_protocol::pose::Pose;
    use std::f32::consts::PI;

    const DT: f32 = 1.0 / 90.0;

    fn cents(factor: f32) -> f32 {
        1200.0 * factor.log2()
    }

    /// A number in [0, 1), another each time.
    fn random(seed: &mut u64) -> f64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed >> 11) as f64 / (1u64 << 53) as f64
    }

    /// The factors at `level` for a source `at` metres away by seconds, seen in frames of `dt()` seconds.
    fn follow(level: f32, seconds: f32, mut dt: impl FnMut() -> f32, at: impl Fn(f32) -> f32) -> Vec<(f32, f32)> {
        let (mut doppler, mut now) = (Doppler::default(), 0.0);
        let mut out = Vec::new();
        while now < seconds {
            let dt = dt();
            now += dt;
            doppler.step(at(now), dt);
            out.push((now, doppler.factor(level)));
        }
        out
    }

    #[test]
    fn what_passes_glides_from_higher_to_lower() {
        // 20 m/s, 2 m to the side, nearest after 2 s.
        let pass = |t: f32| (20.0 * (t - 2.0)).hypot(2.0);
        for level in [1.0, 3.0] {
            let factors = follow(level, 4.0, || DT, pass);
            let shift = level * 20.0 / SOUND;
            let at = |t: f32| factors.iter().find(|f| f.0 >= t).expect("in time").1;
            assert!((cents(at(1.0)) - cents(1.0 + shift)).abs() < 3.0, "{}", at(1.0));
            assert!((cents(at(3.0)) - cents(1.0 - shift)).abs() < 3.0, "{}", at(3.0));
            // Down all the way, and through the middle soon after it has passed.
            let glide: Vec<_> = factors.iter().filter(|f| (1.0..3.0).contains(&f.0)).collect();
            assert!(glide.windows(2).all(|w| w[1].1 <= w[0].1 + 1e-4));
            let middle = glide.iter().find(|f| f.1 < 1.0).expect("falls").0 - 2.0;
            eprintln!("level {level}: through the middle {middle:.3} s late");
            assert!((0.0..0.15).contains(&middle), "{middle}");
        }
    }

    #[test]
    fn jitter_of_remote_poses_is_not_heard() {
        // Swaying past the listener's side at a walk, sent at 30 Hz: delay up to the jitter, some lost, as in tests/jitter.rs.
        for (jitter, loss) in [(2_000.0, 0.0), (40_000.0, 0.05), (150_000.0, 0.1)] {
            let mut seed = 0x9e37_79b9_7f4a_7c15;
            let walk = |t: f64| [1.5 * t as f32 - 15.0, 0.0, 3.0 + 0.5 * (PI * t as f32).sin()];
            let mut sent: Vec<(i64, i64)> = (0..600)
                .map(|i| i * 33_333)
                .filter_map(|t| {
                    let late = (random(&mut seed) * jitter) as i64;
                    (random(&mut seed) >= loss).then_some((t + 20_000 + late, t))
                })
                .collect();
            sent.sort_unstable();
            let (mut buffer, mut pose, mut arrivals) =
                (Buffer::default(), Pose::default(), sent.into_iter().peekable());
            let (mut doppler, mut ideal, mut worst) = (Doppler::default(), Doppler::default(), 0.0f32);
            for frame in 1..1_700 {
                let now = frame * 11_111;
                while let Some((arrival, time)) = arrivals.next_if(|a| a.0 <= now) {
                    let root = Pose::root_from_metres(walk(time as f64 / 1e6));
                    buffer.push(
                        time,
                        arrival,
                        Box::new(Pose {
                            root,
                            ..Pose::default()
                        }),
                    );
                }
                let Some(playback) = buffer.play(now) else { continue };
                playback.lerp(&mut pose);
                let [x, _, z] = pose.root_metres();
                doppler.step(x.hypot(z), DT);
                let [x, _, z] = walk((now - buffer.delay()) as f64 / 1e6);
                ideal.step(x.hypot(z), DT);
                if frame > 270 {
                    worst = worst.max((cents(doppler.factor(1.0)) - cents(ideal.factor(1.0))).abs());
                }
            }
            eprintln!("{} ms jitter: {worst:.2} cents off", jitter / 1e3);
            assert!(worst < 1.0, "{worst}");
        }
    }

    #[test]
    fn teleports_are_no_movement() {
        // Walking away at 1.5 m/s; after 1 s somewhere else, by a lot or a little, and in a frame that took long.
        for by in [-1.0, 0.3, 3.0, 20.0, 1e3] {
            for hitch in [DT, 0.1] {
                let mut frame = 0;
                let dt = || {
                    frame += 1;
                    if frame == 90 { hitch } else { DT }
                };
                let factors = follow(5.0, 3.0, dt, |t| 2.0 + 1.5 * t + if t >= 0.995 { by } else { 0.0 });
                let steady = cents(1.0 - 5.0 * 1.5 / SOUND);
                for (t, f) in factors.iter().filter(|f| f.0 > 0.8) {
                    assert!((cents(*f) - steady).abs() < 1.0, "{by} m: {} cents at {t}", cents(*f));
                }
            }
        }
    }

    #[test]
    fn frames_of_uneven_length_do_not_count() {
        let mut seed = 7;
        let uneven = || 0.005 + 0.03 * random(&mut seed) as f32;
        for (t, f) in follow(1.0, 5.0, uneven, |t| 1.0 + 4.0 * t) {
            assert!(t < 1.0 || (cents(f) - cents(1.0 - 4.0 / SOUND)).abs() < 0.5, "{t}: {f}");
        }
    }

    #[test]
    fn it_keeps_its_time_and_its_bounds() {
        // Away and back, however fast: what it falls behind it makes good, and that is never more than its way takes.
        let factors = follow(5.0, 8.0, || DT, |t| 10.0 - 10.0 * (t * 2.0).cos().max(-1.0));
        let mut behind = 0.0;
        for (t, f) in factors {
            behind += (1.0 - f) * DT;
            assert!(
                (-0.05..5.0 * 20.0 / SOUND + 0.05).contains(&behind),
                "{behind} s at {t}"
            );
        }
        // Whatever a hostile avatar does.
        let mut seed = 3;
        let mut doppler = Doppler::default();
        for i in 0..10_000 {
            let odd = [f32::NAN, f32::INFINITY, f32::MAX, 0.0, -1.0];
            let distance = odd.get(i % 50).copied().unwrap_or(1e4 * random(&mut seed) as f32);
            let dt = odd.get(i % 70).copied().unwrap_or(DT);
            doppler.step(distance, dt);
            let factor = doppler.factor(5.0);
            assert!((1.0 - MOST..=1.0 + MOST).contains(&factor), "{factor}");
        }
        // Once it stands still, so does the pitch.
        (0..200).for_each(|_| doppler.step(3.0, DT));
        assert!(cents(doppler.factor(5.0)).abs() < 0.1);
    }
}
