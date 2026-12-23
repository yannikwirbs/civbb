//! A voice from packets to the mixer (ADR 0161), stepped by hand: it plays without a gap, as far behind as the jitter buffer
//! aims for, stays there when packets are lost, and fades out when they end.

use std::f32::consts::TAU;

use civbb_audio::level::Limiter;
use civbb_audio::mixer::{Spec, mixer};
use civbb_audio::opus::{Encoder, FRAME};
use civbb_audio::spatial::Place;
use civbb_audio::speaker::Speaker;
use civbb_audio::{CHANNELS, RATE};

/// What the mixer takes at once: 10 ms.
const BLOCK: usize = RATE as usize / 100;

const AHEAD: Place = Place {
    towards: [0.0, 0.0, -1.0],
    gain: 1.0,
};

/// A tone gliding between 300 and 1,500 Hz every second, so that every moment of it can be told from the others.
fn tone(seconds: usize) -> Vec<f32> {
    let mut phase = 0.0f32;
    (0..RATE as usize * seconds)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            phase = (phase + (900.0 - 600.0 * (TAU * t).cos()) / RATE as f32).fract();
            0.1 * (TAU * phase).sin()
        })
        .collect()
}

/// What the mixer gives when `sound` is sent from 0 s on over a network that takes 1 ms and loses the packets `lost` says.
fn heard(sound: &[f32], lost: impl Fn(usize) -> bool) -> Vec<f32> {
    let (mut control, mut mixer) = mixer();
    let mut speaker = Speaker::new(&mut control).expect("room for a speaker");
    speaker.place(AHEAD);
    let mut encoder = Encoder::default();
    let mut packets = (sound.as_chunks::<FRAME>().0.iter().enumerate())
        .filter_map(|(i, frame)| Some((i, encoder.encode(frame)?.to_vec())))
        .filter(|(i, _)| !lost(*i))
        .peekable();
    let mut all = Vec::new();
    let mut out = [0.0; BLOCK * CHANNELS];
    for now in (0..(sound.len() / BLOCK + 50) as i64 * 10_000).step_by(5_000) {
        while let Some((i, packet)) = packets.next_if(|(i, _)| *i as i64 * 20_000 + 21_000 <= now) {
            speaker.push(i as u16, i as i64 * 20_000, now, packet);
        }
        speaker.fill(now, control.callback());
        if now % 10_000 == 0 {
            mixer.render(&mut out);
            all.extend(out.iter().step_by(CHANNELS));
        }
    }
    all
}

/// `sound` as the ear hears it from straight ahead, without the voice's way there: what [`heard`] is to be compared with.
fn from_ahead(sound: &[f32]) -> Vec<f32> {
    let (mut control, mut mixer) = mixer();
    let spec = Spec {
        stereo: false,
        normalise: false,
        spatial: true,
        capacity: sound.len(),
    };
    let mut source = control.add(spec, 1.0).expect("room for a source");
    source.push(sound);
    source.place(AHEAD);
    let mut out = vec![0.0; (sound.len() + Limiter::DELAY) * CHANNELS];
    mixer.render(&mut out);
    out.iter().step_by(CHANNELS).skip(Limiter::DELAY).copied().collect()
}

/// How many samples `heard` is behind `said` around its sample `at`, and how alike they are there, over 100 ms.
fn behind(said: &[f32], heard: &[f32], at: usize) -> (usize, f32) {
    let window = &heard[at..at + RATE as usize / 10];
    (0..RATE as usize / 5)
        .step_by(2)
        .map(|lag| {
            let (mut both, mut a, mut b) = (0.0f32, 1e-9f32, 1e-9f32);
            for (x, y) in window.iter().zip(&said[at - lag..]).step_by(4) {
                (both, a, b) = (both + x * y, a + x * x, b + y * y);
            }
            (lag, both / (a * b).sqrt())
        })
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .expect("lags")
}

#[test]
fn a_voice_plays_without_gaps_and_ends_softly() {
    let said = tone(4);
    let heard = heard(&said, |_| false);
    let said = from_ahead(&said);
    let ms = |samples: usize| samples as f32 * 1e3 / RATE as f32;
    for at in (RATE as usize..said.len() - RATE as usize / 5).step_by(4_000) {
        let (lag, alike) = behind(&said, &heard, at);
        // 25 ms until a packet is here (it is looked for every 5 ms), 17 ahead of the mixer, 5 of margin, 6.5 in the codec,
        // 2 in the limiter, and up to 5 as the mixer's next turn is later than now.
        assert!(
            (50.0..62.0).contains(&ms(lag)),
            "{} ms behind at {} ms",
            ms(lag),
            ms(at)
        );
        assert!(alike > 0.95, "{alike} alike at {} ms", ms(at));
    }
    let loudest = |part: &[f32]| part.iter().fold(0.0f32, |p, s| p.max(s.abs()));
    let end = said.len() + RATE as usize * 55 / 1000;
    // The codec makes up three frames that fade; then silence.
    assert!(loudest(&heard[end..end + FRAME]) > 0.01);
    assert_eq!(loudest(&heard[end + 4 * FRAME..]), 0.0);
    let last = heard.iter().rposition(|s| *s != 0.0).expect("a voice");
    let end = loudest(&heard[last - 48..=last]);
    assert!(end < 0.02, "cut off at {end}");
}

/// After a loss the codec bends a pure tone for a while, by how much hangs on the last bits of the input. Once it has
/// settled, the voice must be where it is without losses.
#[test]
fn lost_packets_do_not_move_the_voice() {
    // One, two in a row, and three, a second apart.
    const LOST: [usize; 3] = [40, 90, 140];
    /// Frames the codec takes to settle.
    const SETTLED: usize = 35;
    let said = tone(4);
    let whole = heard(&said, |_| false);
    let holed = heard(&said, |i| {
        LOST.iter().enumerate().any(|(n, &l)| (l..=l + n).contains(&i))
    });
    let said = from_ahead(&said);
    for (n, last) in LOST.iter().enumerate().map(|(n, l)| (n + 1, l + n)) {
        // The window of `behind` ends before the next loss is heard.
        for frame in (last + SETTLED..last + SETTLED + 10).step_by(2) {
            let at = (frame + 3) * FRAME;
            let ((wanted, _), (lag, alike)) = (behind(&said, &whole, at), behind(&said, &holed, at));
            assert!(alike > 0.9, "{alike} alike, {} frames after {n} lost", frame - last);
            assert!(
                lag.abs_diff(wanted) <= RATE as usize * 5 / 1000,
                "{lag} samples behind instead of {wanted}, {} frames after {n} lost",
                frame - last
            );
        }
    }
}
