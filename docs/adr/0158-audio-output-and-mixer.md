# 0158: Audio output: cpal, a wait-free mixer at 48 kHz, protection on the sum

Status: accepted
Date: 2026-12-22

## Context

Design doc §13 wants voices and avatar sounds mixed on the listener's side behind a normaliser and a hard limiter, and
§5 one audio thread with real-time priority. It leaves open the device library, how other threads reach the audio thread,
and the numbers.

## Decision

1. **Devices: `cpal`** (Apache-2.0), WASAPI shared mode on Windows, ALSA on Linux. Its `realtime` feature pulls in an
   MPL-2.0 crate, so it is off and our callback puts its thread into Windows' "Pro Audio" class itself.
2. **One format:** 48 kHz (Opus' rate), 32-bit float, stereo. Windows converts to the device's own rate and channels. A
   Linux device that refuses the format counts as no device until someone needs more.
3. **The callback never allocates, frees, locks or waits.** A source is a wait-free ring (`rtrb`) whose writing end any
   thread holds; new sources and ended ones travel through two more rings, so memory is made and freed by the thread
   that adds sources. Gains are atomics, ramped over 10 ms. At most 64 sources sound at once, further ones wait. A
   source with too little queued is silent for the rest of the callback.
4. **Loudness protection** (`level.rs`): each voice is brought to -20 dBFS RMS, amplified by 12 dB at most, down in about
   10 ms and up over seconds, unchanged in pauses. A user's volume applies after that. The sum goes through a limiter
   that looks 2 ms ahead and never exceeds -1 dBFS; samples that are not finite become silence first.
5. **Device changes:** cpal ends a stream when the default device changes or goes; the output thread then opens the new
   default. Without a device it steps the mixer by the clock and tries again every second, so sources drain at the same
   pace and nothing stale plays when a device returns. Machines without audio (CI) take this path.
6. **Buffer: the platform's default.** In shared mode the callback period is the system's, 10 ms; a larger buffer only adds
   latency.

## Consequences

- Measured on the reference PC (USB wireless headset, Windows): 32 ms from the callback to the speaker as the device
  reports it, plus 2 ms in the limiter. Exclusive mode or `IAudioClient3` periods below 10 ms could take some 10 ms off;
  revisit if voice feels late.
- Builds on Linux need `libasound2-dev`; both Linux CI jobs install it.
- Two dependencies: `cpal` and `rtrb`.
- Spatialisation (#223) and avatar sources (#226) sit between a source's ring and the sum. Where Opus is decoded is
  decided with the voice path (#222).
- Loudness is a plain RMS, not weighted as hearing is (ITU-R BS.1770); enough to stop a blast, may be refined.
