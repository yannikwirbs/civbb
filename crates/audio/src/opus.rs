//! Opus for voices (ADR 0161): mono 20 ms frames at 48 kHz, nothing for silence, and a decoder that takes any bytes, also
//! for clips (ADR 0169).

use std::panic::{AssertUnwindSafe, catch_unwind};

use ropus::{Application, Bitrate, Channels, DecodeMode, Signal};

use crate::RATE;

/// Samples of one frame: 20 ms.
pub const FRAME: usize = 960;
/// The longest packet [`Encoder::encode`] makes, in bytes.
pub const MAX_PACKET: usize = 160;
/// Bits per second while talking (design doc §13: 24 to 32 kbit/s).
const BITRATE: u32 = 28_000;
/// The share of packets the encoder is told to expect lost, in percent, so that a frame leans less on those before it and the
/// voice recovers sooner after a loss (ADR 0191). Any value from 2 to 20 does the same.
const EXPECTED_LOSS: u8 = 5;
/// The longest packet that says "silence goes on" instead of holding sound (RFC 6716 §2.1.9).
const SILENCE: usize = 2;
/// How much more power than the silence before it a single frame needs to count as the start of speech: 6 dB.
const ONSET: f32 = 4.0;

/// The mean square of `samples`.
pub fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32
}

/// Encodes one voice.
pub struct Encoder {
    inner: ropus::Encoder,
    packet: [u8; MAX_PACKET],
    /// The power of the last silent frame, while the last frame was silent.
    silent: Option<f32>,
}

impl Default for Encoder {
    fn default() -> Self {
        let inner = ropus::Encoder::builder(RATE, Channels::Mono, Application::Voip)
            .bitrate(Bitrate::Bits(BITRATE))
            .signal(Signal::Voice)
            .dtx(true)
            .packet_loss_perc(EXPECTED_LOSS)
            .build()
            .expect("Opus takes these constants");
        Encoder {
            inner,
            packet: [0; MAX_PACKET],
            silent: None,
        }
    }
}

impl Encoder {
    /// The packet for the next frame, or `None` when there is nothing to send: the voice has been silent for 200 ms.
    pub fn encode(&mut self, frame: &[f32; FRAME]) -> Option<&[u8]> {
        let frame = frame.map(|s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 });
        let n = self.inner.encode_float(&frame, &mut self.packet).ok()?;
        let power = power(&frame);
        if n <= SILENCE {
            self.silent = Some(power);
            return None;
        }
        // Every 400 ms of silence Opus sends a frame of the background noise. Alone it would be heard as a puff.
        if self.silent.take().is_some_and(|silent| power < silent * ONSET) {
            return None;
        }
        Some(&self.packet[..n])
    }
}

/// Decodes one voice or clip. Packets are untrusted: whatever they hold, exactly one frame comes out.
pub struct Decoder {
    /// `None` after a packet made the codec panic: silent from then on.
    inner: Option<ropus::Decoder>,
}

impl Default for Decoder {
    fn default() -> Self {
        Decoder::new(1)
    }
}

impl Decoder {
    /// A decoder of `channels`, 1 or 2; two come interleaved, left first.
    pub fn new(channels: usize) -> Self {
        let layout = if channels == 1 {
            Channels::Mono
        } else {
            Channels::Stereo
        };
        Decoder {
            inner: ropus::Decoder::new(RATE, layout).ok(),
        }
    }

    /// Decodes `packet` into `out`, which holds [`FRAME`] samples of each channel. A lost packet (`None`) or a broken one is concealed: the voice goes on for a moment
    /// and fades. Returns whether `packet` was decoded.
    pub fn decode(&mut self, packet: Option<&[u8]>, out: &mut [f32]) -> bool {
        out.fill(0.0);
        let packet = packet.unwrap_or_default();
        if self.run(packet, out) {
            return !packet.is_empty();
        }
        self.run(&[], out);
        false
    }

    /// Runs the codec on `packet`, or conceals when it is empty; false when it refuses.
    fn run(&mut self, packet: &[u8], out: &mut [f32]) -> bool {
        let done = guarded(&mut self.inner, |codec| {
            codec.decode_float(packet, out, DecodeMode::Normal).is_ok()
        });
        if self.inner.is_none() {
            out.fill(0.0);
        }
        done
    }
}

/// Whether `run` succeeds with what is in `codec`. A panic is caught, and drops the codec, so nothing sees its broken state.
fn guarded<T>(codec: &mut Option<T>, run: impl FnOnce(&mut T) -> bool) -> bool {
    let Some(inner) = codec else {
        return false;
    };
    let done = catch_unwind(AssertUnwindSafe(|| run(inner)));
    if done.is_err() {
        *codec = None;
    }
    done.unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_in_the_codec_ends_that_codec_only() {
        let mut codec = Some(1);
        assert!(guarded(&mut codec, |c| *c == 1));
        assert!(!guarded(&mut codec, |_| panic!("a packet the codec cannot take")));
        assert_eq!(codec, None);
        assert!(!guarded(&mut codec, |_| unreachable!("the codec is gone")));
        // A decoder without its codec gives silence.
        let (mut decoder, mut out) = (Decoder { inner: None }, [1.0; FRAME]);
        assert!(!decoder.decode(Some(&[0x78; 40]), &mut out));
        assert_eq!(out, [0.0; FRAME]);
    }
}
