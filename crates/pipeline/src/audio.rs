//! Compiler stage for audio: every clip decoded from WAV, resampled to 48 kHz and encoded as Opus (design doc §13,
//! ADR 0162).

use std::collections::BTreeMap;
use std::io::Cursor;

use civbb_format::audio::{ClipFormat, MAX_PACKET, OpusClip, PACKET_SAMPLES, SAMPLE_RATE};
use civbb_format::{BlobId, Caps};
use ropus::{Application, Bitrate, Channels};

use crate::Imported;

/// What the stage did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sounds {
    /// Clips encoded.
    pub clips: usize,
    /// Clips left silent: unreadable, or past the cap on the length of all clips.
    pub silent: usize,
    /// Clip bytes before.
    pub bytes_before: usize,
    /// Clip bytes after.
    pub bytes_after: usize,
}

/// Samples of one clip, interleaved, at 48 kHz.
#[derive(Clone, Debug, PartialEq)]
pub struct Pcm {
    /// 1 or 2.
    pub channels: u8,
    /// Samples, -1 to 1.
    pub samples: Vec<f32>,
}

/// Encodes every WAV clip of a validated import as Opus. A clip that cannot be read or is too long becomes an empty
/// one, with a warning, so every index still means the same clip.
///
/// The WAV blobs go and the new ones are returned, not added: the texture stage, which runs next, drops every blob no
/// texture holds.
pub fn encode_clips(imported: &mut Imported, caps: &Caps) -> (Sounds, BTreeMap<BlobId, Vec<u8>>) {
    let mut s = Sounds::default();
    let mut encoded = BTreeMap::new();
    let mut wavs = Vec::new();
    let mut left = caps.audio_seconds as usize * SAMPLE_RATE as usize;
    for c in &mut imported.avatar.audio.clips {
        if c.format != ClipFormat::Wav {
            continue;
        }
        let wav = imported.blobs.get(&c.blob).map_or(&[][..], Vec::as_slice);
        s.bytes_before += wav.len();
        let opus = decode_wav(wav, left).and_then(|pcm| {
            let blob = encode_opus(&pcm)?;
            left -= pcm.samples.len() / usize::from(pcm.channels);
            Ok(blob)
        });
        let opus = opus.unwrap_or_else(|e| {
            imported
                .warnings
                .push(format!("audio clip {:?} is silent: {e}", c.name));
            s.silent += 1;
            OpusClip::write(1, 0, 0, &[]).expect("an empty clip is valid")
        });
        s.clips += 1;
        s.bytes_after += opus.len();
        wavs.push(c.blob);
        c.format = ClipFormat::Opus;
        c.blob = BlobId::of(&opus);
        encoded.insert(c.blob, opus);
    }
    for id in wavs {
        imported.blobs.remove(&id);
    }
    (s, encoded)
}

/// Decodes an untrusted WAV file of at most `longest` samples per channel, counted at 48 kHz.
pub fn decode_wav(bytes: &[u8], longest: usize) -> Result<Pcm, String> {
    let reader = hound::WavReader::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    let (channels, rate) = (usize::from(spec.channels), spec.sample_rate);
    if !(1..=2).contains(&channels) {
        return Err(format!("{channels} channels, not 1 or 2"));
    }
    if !(8_000..=192_000).contains(&rate) {
        return Err(format!("{rate} samples per second, not 8,000 to 192,000"));
    }
    // The header states the length; a file that lies about it ends early below.
    if u64::from(reader.duration()) * u64::from(SAMPLE_RATE) > longest as u64 * u64::from(rate) {
        let seconds = |samples: f64| samples / f64::from(SAMPLE_RATE);
        return Err(format!(
            "{:.0} seconds, with {:.0} left of what all clips may take",
            f64::from(reader.duration()) / f64::from(rate),
            seconds(longest as f64)
        ));
    }
    let samples: Result<Vec<f32>, hound::Error> = match spec.sample_format {
        hound::SampleFormat::Float => reader.into_samples::<f32>().collect(),
        hound::SampleFormat::Int => {
            let scale = 0.5f32.powi(i32::from(spec.bits_per_sample) - 1);
            let ints = reader.into_samples::<i32>();
            ints.map(|s| Ok(s? as f32 * scale)).collect()
        }
    };
    let mut samples = samples.map_err(|e| e.to_string())?;
    for s in &mut samples {
        *s = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
    }
    Ok(Pcm {
        channels: spec.channels as u8,
        samples: resample(&samples, channels, rate),
    })
}

/// Bits per second and channel: where Opus is hard to tell from the source.
const BITRATE: u32 = 64_000;

/// Zero crossings of the resampling filter on each side.
const CROSSINGS: f64 = 32.0;

/// Interleaved `input` at `from` samples per second, at 48 kHz: a sinc filter under a Blackman window, one set of
/// weights per position an output sample can have between two input samples.
fn resample(input: &[f32], channels: usize, from: u32) -> Vec<f32> {
    if from == SAMPLE_RATE {
        return input.to_vec();
    }
    let g = gcd(from, SAMPLE_RATE);
    let (up, down) = ((SAMPLE_RATE / g) as usize, (from / g) as usize);
    // Of the input's bandwidth, what both rates can hold, less the filter's slope.
    let cutoff = 0.95 * (up as f64 / down as f64).min(1.0);
    let half = (CROSSINGS / cutoff).ceil() as usize;
    let weights: Vec<f32> = (0..up)
        .flat_map(|phase| {
            let at = |k: usize| k as f64 - (half - 1) as f64 - phase as f64 / up as f64;
            let w: Vec<f64> = (0..2 * half).map(|k| filter(at(k), cutoff, half as f64)).collect();
            let sum: f64 = w.iter().sum();
            w.into_iter().map(move |w| (w / sum) as f32)
        })
        .collect();
    let frames = input.len() / channels;
    let mut out = Vec::with_capacity((frames * up).div_ceil(down) * channels);
    for m in 0..(frames * up).div_ceil(down) {
        let (i, phase) = (m * down / up, m * down % up);
        let w = &weights[phase * 2 * half..][..2 * half];
        // Input frame `i + 1 + k - half` has weight `k`.
        let first = (half - 1).saturating_sub(i);
        let last = (frames + half - 1 - i).min(2 * half);
        for c in 0..channels {
            let sum: f32 = (first..last)
                .map(|k| w[k] * input[(i + 1 + k - half) * channels + c])
                .sum();
            out.push(sum.clamp(-1.0, 1.0));
        }
    }
    out
}

/// The filter's weight `t` input samples from its middle.
fn filter(t: f64, cutoff: f64, half: f64) -> f64 {
    use std::f64::consts::PI;
    if t.abs() >= half {
        return 0.0;
    }
    let x = PI * cutoff * t;
    let sinc = if x == 0.0 { 1.0 } else { x.sin() / x };
    let w = PI * t / half;
    sinc * (0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos())
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Encodes a clip into its blob.
fn encode_opus(pcm: &Pcm) -> Result<Vec<u8>, String> {
    let samples = pcm.samples.len() / usize::from(pcm.channels);
    let samples = u32::try_from(samples).map_err(|e| e.to_string())?;
    let (pre_skip, packets) = opus_packets(pcm)?;
    OpusClip::write(pcm.channels, pre_skip, samples, &packets).map_err(|e| e.to_string())
}

/// The encoder: its delay in samples, and [`OpusClip::packets_for`] packets of one 20 ms frame each, the input padded
/// with silence to fill them.
fn opus_packets(pcm: &Pcm) -> Result<(u16, Vec<Vec<u8>>), String> {
    let layout = if pcm.channels == 1 {
        Channels::Mono
    } else {
        Channels::Stereo
    };
    let channels = usize::from(pcm.channels);
    let mut encoder = ropus::Encoder::builder(SAMPLE_RATE, layout, Application::Audio)
        .bitrate(Bitrate::Bits(BITRATE * u32::from(pcm.channels)))
        .build()
        .map_err(|e| e.to_string())?;
    let pre_skip = u16::try_from(encoder.lookahead()).map_err(|e| e.to_string())?;
    let samples = u32::try_from(pcm.samples.len() / channels).map_err(|e| e.to_string())?;
    let mut frame = vec![0.0; PACKET_SAMPLES as usize * channels];
    let mut packet = [0; MAX_PACKET];
    let mut input = pcm.samples.as_slice();
    let packets = (0..OpusClip::packets_for(pre_skip, samples)).map(|_| {
        let (now, later) = input.split_at(frame.len().min(input.len()));
        input = later;
        frame.fill(0.0);
        frame[..now.len()].copy_from_slice(now);
        let n = encoder.encode_float(&frame, &mut packet).map_err(|e| e.to_string())?;
        Ok(packet[..n].to_vec())
    });
    Ok((pre_skip, packets.collect::<Result<_, String>>()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(spec: hound::WavSpec, write: impl Fn(&mut hound::WavWriter<&mut Cursor<Vec<u8>>>)) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let mut w = hound::WavWriter::new(&mut out, spec).unwrap();
        write(&mut w);
        w.finalize().unwrap();
        out.into_inner()
    }

    fn spec(channels: u16, sample_rate: u32, bits_per_sample: u16) -> hound::WavSpec {
        hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample,
            sample_format: if bits_per_sample == 32 {
                hound::SampleFormat::Float
            } else {
                hound::SampleFormat::Int
            },
        }
    }

    #[test]
    fn every_sample_size_decodes() {
        for bits in [8, 16, 24] {
            let file = wav(spec(2, 48_000, bits), |w| {
                for s in [1i32 << (bits - 2), -(1 << (bits - 1))] {
                    w.write_sample(s).unwrap();
                }
            });
            let pcm = decode_wav(&file, 10).unwrap();
            assert_eq!((pcm.channels, pcm.samples), (2, vec![0.5, -1.0]), "{bits} bits");
        }
        let file = wav(spec(1, 48_000, 32), |w| {
            for s in [0.25f32, 7.0, f32::NAN] {
                w.write_sample(s).unwrap();
            }
        });
        assert_eq!(decode_wav(&file, 10).unwrap().samples, [0.25, 1.0, 0.0]);
    }

    /// A tone keeps its pitch, level and phase, in each channel by itself, at any rate.
    #[test]
    fn resampling_keeps_a_tone() {
        use std::f64::consts::TAU;
        for rate in [8_000u32, 22_050, 44_100, 44_101, 96_000, 192_000] {
            let tone = |hz: f64, n: usize, rate: u32| (TAU * hz * n as f64 / f64::from(rate)).sin() as f32 * 0.5;
            let input: Vec<f32> = (0..rate as usize / 5)
                .flat_map(|n| [tone(1000.0, n, rate), tone(3000.0, n, rate)])
                .collect();
            let out = resample(&input, 2, rate);
            assert_eq!(
                out.len(),
                2 * (48_000 * (rate as usize / 5)).div_ceil(rate as usize),
                "{rate}"
            );
            // Away from the ends, where the filter reaches past the clip.
            for n in 1000..out.len() / 2 - 1000 {
                for (c, hz) in [1000.0, 3000.0].into_iter().enumerate() {
                    let (got, want) = (out[2 * n + c], tone(hz, n, 48_000));
                    assert!(
                        (got - want).abs() < 2e-3,
                        "{rate} Hz, sample {n}, channel {c}: {got} {want}"
                    );
                }
            }
        }
    }

    /// A tone above what 48 kHz can hold goes instead of folding down.
    #[test]
    fn resampling_does_not_alias() {
        let input: Vec<f32> = (0..19_200)
            .map(|n| (std::f64::consts::TAU * 30_000.0 * n as f64 / 96_000.0).sin() as f32)
            .collect();
        let out = resample(&input, 1, 96_000);
        assert!(out[200..out.len() - 200].iter().all(|s| s.abs() < 1e-3));
    }

    /// What a player hears is the clip, sample for sample in place, each channel by itself; any length and silence
    /// work too.
    #[test]
    fn opus_keeps_the_sound_and_its_place() {
        for channels in [1u8, 2] {
            for length in [0usize, 1, 648, 649, 9_600] {
                let ch = usize::from(channels);
                let samples: Vec<f32> = (0..length)
                    .flat_map(|n| [0.05f32, 0.02].map(|w| (n as f32 * w).sin() * 0.5).into_iter().take(ch))
                    .collect();
                let blob = encode_opus(&Pcm {
                    channels,
                    samples: samples.clone(),
                })
                .unwrap();
                let clip = OpusClip::parse(&blob).unwrap();
                assert_eq!((clip.channels, clip.samples as usize), (channels, length));
                let layout = if ch == 1 { Channels::Mono } else { Channels::Stereo };
                let mut decoder = ropus::Decoder::new(SAMPLE_RATE, layout).unwrap();
                let mut out = Vec::new();
                for p in clip.packets() {
                    let mut frame = vec![0.0; PACKET_SAMPLES as usize * ch];
                    let n = decoder.decode_float(p, &mut frame, ropus::DecodeMode::Normal).unwrap();
                    assert_eq!(n, PACKET_SAMPLES as usize);
                    out.extend(frame);
                }
                let out = &out[usize::from(clip.pre_skip) * ch..][..length * ch];
                if length < 9_600 {
                    continue;
                }
                for c in 0..ch {
                    let of = |v: &[f32]| v.iter().skip(c).step_by(ch).copied().collect::<Vec<f32>>();
                    let (got, want) = (of(out), of(&samples));
                    let power = |v: &mut dyn Iterator<Item = f32>| v.map(|x| x * x).sum::<f32>();
                    let error = power(&mut got.iter().zip(&want).map(|(g, w)| g - w));
                    let ratio = error / power(&mut want.iter().copied());
                    assert!(ratio < 0.01, "{channels} channels, channel {c}: error {ratio}");
                }
            }
        }
        let silence = Pcm {
            channels: 2,
            samples: vec![0.0; 96_000],
        };
        assert!(encode_opus(&silence).unwrap().len() < 5_000);
    }

    #[test]
    fn hostile_files_are_refused() {
        let silence = |spec: hound::WavSpec, n: usize| {
            wav(spec, |w| {
                for _ in 0..n {
                    w.write_sample(0i32).unwrap();
                }
            })
        };
        for (file, expected) in [
            (silence(spec(3, 48_000, 16), 3), "3 channels"),
            (silence(spec(1, 1_000, 16), 3), "1000 samples per second"),
            (silence(spec(1, 24_000, 16), 51), "seconds, with"),
            (b"RIFF".to_vec(), ""),
        ] {
            let e = decode_wav(&file, 100).unwrap_err();
            assert!(e.contains(expected), "{e}");
        }
        assert_eq!(
            decode_wav(&silence(spec(1, 24_000, 16), 50), 100)
                .unwrap()
                .samples
                .len(),
            100
        );
        // Truncated and flipped files give an error or samples, never a panic or a long output.
        let good = silence(spec(2, 44_100, 16), 64);
        for at in 0..good.len() {
            let _ = decode_wav(&good[..at], 100);
            for bit in 0..8 {
                let mut b = good.clone();
                b[at] ^= 1 << bit;
                if let Ok(pcm) = decode_wav(&b, 100) {
                    assert!(pcm.samples.len() <= 2 * 101, "byte {at} bit {bit}");
                }
            }
        }
    }
}
