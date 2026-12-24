# 0187: What the microphone goes through: echo cancellation, noise suppression, automatic gain

Status: accepted
Date: 2026-12-24

## Context

#224, design doc §13 Voice pipeline point 1: an RNNoise-class noise suppressor, the echo cancellation of WebRTC's audio processing
module for people on speakers, automatic gain. Open are the libraries, where the parts run, how the echo canceller learns what is
played, what is on by default, and how the sender's gain and the listener's normaliser (ADR 0158) share the work.

## Decision

1. **Echo cancellation and gain: `sonora` 0.3.0** (BSD-3-Clause), a port of WebRTC's module (AEC3, AGC2) to Rust. **Noise:
   `nnnoiseless` 0.5.2** (BSD-3-Clause, the trained weights of RNNoise included), a port of RNNoise to Rust.
   - **Build:** both need only cargo, on Windows and Linux: no C++ compiler, meson, CMake or system library, so nothing changes in
     `ci.yml` and `fuzz.yml`. 17 crates come along, all under licences `deny.toml` allows.
   - **`sonora`** is ten months old, by one author, much used and maintained; 0.3.0 is seven weeks old. Its `unsafe` is SIMD, and
     flushing denormal numbers to zero during a call. `sonora-aec3` carries no licence file; the notices of a release take the
     text of `sonora`.
   - **`nnnoiseless`** is six years old and stable.
   - **Not taken:** `webrtc-audio-processing` binds the C++ module and builds it with meson, or needs it installed. `aec3` is
     another port, less used. WebRTC's own noise suppressor, also in `sonora`, takes out steady noise but hardly any typing
     (4 to 5 dB with recorded voices, where RNNoise took 6 to 15). DeepFilterNet3 (`dfn3_rs`) is 30 ms late where RNNoise is 10,
     costs two to three times as much, and in that port took 4 to 7 dB of the voice along with noise.
2. **Order:** echo, noise, gain (`civbb_audio::process::Processor`). The echo canceller needs the microphone as it is, and the gain
   should measure and raise the voice, not the noise.
3. **On the voice thread** (ADR 0161), before Opus and before the player's own mouth is read, so noise and echo do not move it. The
   parts run whenever the microphone is open, also while nothing is sent: push to talk begins with settled parts.
4. **What is played** is what the mixer hands to the device, after the limiter, left and right in one. `Mixer::render` puts it into
   a wait-free ring of half a second, `Control::played` takes it out. One channel serves as well as two, even with a voice on
   each side or one that moves, costs less and settles sooner.
5. **Delay and drift:** AEC3 finds the delay between the two streams itself, up to half a second, and follows it. When either
   device is opened anew the canceller starts afresh (`Control::device`, `Captured::device`). Otherwise it lets nearly everything
   through for about 2 s if the new delay is shorter.
6. **Headphones:** AEC3 notices that there is no echo and then leaves the voice alone; of its two ways to notice we take the newer
   (`Hmm`), which got there seconds sooner with recorded voices.
7. **The gain** raises only, by 30 dB at most and 6 dB a second, while it hears speech, and never lifts noise over -50 dBFS. It
   aims at peaks of -8 dBFS, which gives an RMS of -27 to -20 dBFS.
   - **The sender raises, the listener lowers.** The sender knows its noise and can tell a voice from it; the listener must not
     trust a sender, so its normaliser (to -20 dBFS, at most +12 dB, unchanged below -50 dBFS) stays as it is.
   - They cannot fight: each looks only at what comes in, nothing goes back. What the sender has settled leaves the listener a few
     dB. A voice louder than the aim is sent as it is, and the listener turns it down.
   - The gain starts at 0 dB. In the seconds until it knows the voice, the listener's 12 dB carry it.
8. **All three are on by default,** and each is a toggle in the menu's voice page under Microphone. Whoever causes echo or noise
   does not hear it, so an option that must be found first would help nobody. Off, a part costs nothing and adds no delay; with
   all off the samples are not touched. Like the other controls (ADR 0172) they are not kept across sessions.
9. **A panic in a part** is caught, the block passes unprocessed, and the part starts afresh: what is played comes from strangers, and
   the same thread plays everyone's voice. Samples that are not finite are silence, as one would stay in AEC3's filters for ever.

## Consequences

- **Measured by the tests** (`crates/audio/tests/process.rs`), on generated voices, which RNNoise takes for speech without any tuning:

  | | Taken out | Voice |
  | --- | --- | --- |
  | Hiss, 20 dB below the voice | 21 to 25 dB | within 0.1 dB |
  | A fan | 23 to 24 dB | within 0.1 dB |
  | Typing | 14 to 16 dB | within 0.4 dB |
  | Echo alone, from 1 to 3 s | about 20 dB | |
  | Echo alone, after 4 s | 33 dB and more | |
  | Both talk, echo 10 dB below the voice | 47 dB in the voice's pauses | loses 2 dB |
  | Both talk, echo as loud as the voice | 54 dB in the voice's pauses | loses 4 dB |
  | Headphones, others talk | | loses 0.7 dB |

  Voices of -50 to -14 dBFS are sent at -23 to -12 and heard, after the normaliser, at -22.
- **With recordings** of six people reading (LibriVox, public domain; tried once, not in the repository): noise 24 to 28 dB less and
  typing 6 to 15, voice within 0.5 dB (but for one recording that was mostly rumble, which went too); echo about 30 to 57 dB less once settled. While both talk, an echo as loud as the voice
  takes 1 to 5 dB of it, single syllables more. With headphones up to 2.5 dB are lost in the first eight seconds in which others
  talk, about 1 dB later. The room was simulated; no real speaker and microphone, and no ear, have judged it.
- **Latency:** 19 ms more with everything on: 9 for echo, 10 for noise, none for gain. Mouth to ear on a LAN goes from about 110 to
  about 130 ms (ADR 0161, a sum). Playing on headphones, switching echo cancellation off saves its 9.
- **CPU,** preliminary, on a busy PC: about 0.2 ms per 20 ms frame, 1 % of a core, at most 0.5 ms: echo 80 µs, noise 80, gain 40
  (`cargo bench -p civbb-audio --bench process`). The audio callback only adds two channels and writes the ring.
- **Known limit: clocks that differ by more than about 50 millionths,** as a USB microphone and another sound card may. The canceller
  then loses track now and then: at 100 millionths the echo is only 7 to 15 dB less for a second or two. Bending the reference's
  speed (`resample`) to the measured drift would mend it; to be done if someone's echo comes and goes.
- **Music** and singing into the microphone are taken for noise in part, as RNNoise knows speech; who wants that switches noise
  suppression off.
- Sounds of other programs on the same speakers are not in the reference, so their echo stays.
