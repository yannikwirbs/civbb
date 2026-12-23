# 0161: Voice in the client: Opus in Rust, decoded on a voice thread, a delay the network sets

Status: accepted
Date: 2026-12-23

## Context

Design doc §13 wants Opus at 24 to 32 kbit/s in 20 ms frames, nothing sent while silent, and a jitter buffer per speaker.
It leaves open the codec library, the buffer's rules and the talk modes; ADR 0158 left open where Opus is decoded.
Received packets are untrusted input, and by the hard rules parsers of those are Rust.

## Decision

1. **Codec: `ropus` 0.12.18** (BSD-3-Clause), a port of libopus to Rust, behind `civbb_audio::opus`. The bindings to
   libopus build it with CMake, which none of our builds need so far, and would parse strangers' packets in C.
   `opus-decoder` panicked on a valid stream.
   - **It is a young crate:** first release in April 2026, few users. 0.12.18 is not its newest release: 0.14.0 was a day
     old when this was decided. We need nothing from 0.13 or 0.14. Of the bugs fixed since, one is reachable by packets: a
     multiplication in the SILK decoder overflows, which wraps in release and panics in debug builds.
   - **Compared with libopus** (ffmpeg's) on 18 s of synthetic speech: each decodes the other's streams, and both decoders
     agree on the same stream to 64 dB SNR, at most 58 of 32,768 apart.
   - **Our bounds hold whatever it does with a packet:** the protocol caps a packet at 160 bytes and the node a speaker at
     55 a second. `Decoder` always gives one frame of finite samples within ±1; a refused packet is concealed; a panic is
     caught and silences that speaker only. 60,000 hostile packets gave no panic. `voice_decode` fuzzes buffer and decoder.
   - **If it is abandoned:** `opus-rs`, another port, or libopus with CMake. Only `opus.rs` and the avatar clips'
     decoding (#51) would change.
2. **Settings:** mono, 28 kbit/s variable, voice mode, Opus' own DTX. Its refresh frame every 400 ms of silence is not
   sent unless 6 dB louder than that silence, as alone it sounds like a puff. No in-band FEC: it needs the next packet, so
   a longer delay, and takes bits from every frame.
3. **A voice thread encodes and decodes,** not the audio callback, which may not allocate or wait. It wakes every 5 ms in
   Windows' "Pro Audio" class and keeps each speaker's source filled for one callback and 7 ms. The microphone's callback
   only cuts frames into a ring. Voice does not pass through the frame loop, so a slow frame does not interrupt it.
4. **The delay of a speaker** (`playout.rs`) is on the server clock (ADR 0148) and its own, not the poses': the 97 %
   quantile of how late its last 128 packets arrived, plus what is kept queued and 5 ms, at most 500 ms.
   - `seq` counts only frames sent: time without count is a pause, a gap in both is loss. Up to three lost frames are
     concealed by Opus.
   - Within a phrase the delay is corrected by playing up to 1 % faster or slower, which also absorbs clock drift. More than
     100 ms too much is skipped. A phrase starts at the right delay.
   - At most 64 packets are held; those more than 2 s off the clock are dropped.
5. **Microphone:** the default device in its own format, followed when the default changes (ADR 0158 point 5), mixed to mono
   and resampled to 48 kHz by a 32-tap windowed sinc, which also bends the speed for point 4. cpal does not convert
   captured sound as it does played sound.
6. **Talk modes:** off (default; the microphone is not opened), push-to-talk (T held), open (T mutes). Whoever is
   connected hears others in every mode.
7. **`Voice`** is the RMS of what is sent, times 5, at most 1; 0 while muted. **`MuteSelf`** is true when nothing would be
   sent. Without a node both stay 0.

## Consequences

- **Latency from capture to the mixer's output,** measured in real time by `crates/client/tests/voice.rs` (two clients, a
  loopback node, position of a glide in the output): about 65 ms without network delay, about 140 ms when each line adds
  20 to 40 ms and loses 2 % each way. Of the 65 ms, 20 are the frame, 7 the codec's and 2 the limiter's.
- The devices come on top: 11 ms for the microphone and 32 ms for the output, as they report on the reference PC. Mouth to
  ear on a LAN is therefore about 110 ms, a sum and not measured acoustically.
- CPU per 20 ms frame: 0.2 ms to encode, 0.07 ms per speaker to decode (dev profile, optimised dependencies).
- **Known weakness of Opus:** after a lost frame a pure gliding tone (whistling) can come back several times too loud, in
  libopus as well. Speech is not affected; the normaliser and limiter (ADR 0158) bound it.
- Per-user volume, mute and device choice are #225, noise suppression and echo cancellation #224, position #223. Without
  echo cancellation an open microphone near loudspeakers sends the others back.
- VR has no talk button yet.
