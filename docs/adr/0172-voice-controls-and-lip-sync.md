# 0172: Voice controls, and visemes from the outline of a voice's spectrum

Status: accepted
Date: 2026-12-23

## Context

#225, design doc §13 Voice features: volume and mute per user, earmuffs, choice of devices, who is talking. §7 Lip sync: "a
small on-device model turns voice audio into the 15 standard visemes", on decoded audio for remote users, so that visemes are
never sent. Nothing drove `Viseme` or the face's viseme shapes. Open are how visemes are found, what mute and earmuffs do to
what is seen and to avatars' sounds, and how the menu lists players without names (accounts come with M1.7).

## Decision

1. **Visemes by rules, not by a trained model** (`civbb_audio::lips`), which deviates from §7. Every 20 ms: the voice at 16 kHz, a
   linear prediction of order 16 over 30 ms, which gives the outline of the spectrum without its harmonics, then
   - about as much power above 3.5 kHz as below 1.5 or more: `SS`, `CH` or `FF` by where it is and how loud;
   - 15 dB below how loud the voice gets: shut lips, `PP`; almost only below 0.5 kHz: `NN`;
   - else the nearest of six outlines made from the resonances of men's and women's vowels (Peterson and Barney, 1952): `aa`, `E`,
     `I`, `O`, `U`, `RR`.
   - Below -50 dBFS or 32 dB under the voice: silence. A shape is taken on once two frames in a row show it.
   - `TH`, `DD` and `kk` never come: they last one or two frames and look like their neighbours.
2. **Every client finds them itself,** for others in the decoded voice, for its own player in what is sent. `Viseme` and
   `Voice` of a remote avatar follow what is played here, not the pose; the wire's `viseme` stays 0. Of who is too far away to
   be forwarded (ADR 0159) the mouth rests.
3. **The face's viseme shapes** (`civbb_anim::mouth`) fade from one viseme to the next in about 30 ms and open wider with
   loudness, from half on. Silence moves nothing. As with the eyes (ADR 0168), a shape the animation holds away from rest is
   the animation's, and the whole mouth is left alone while the animator has the `Mouth` pose part on Animation or the
   avatar's `LipTrackingActive` or `ExpressionTrackingActive` is on.
4. **Mute silences, it does not hide.** A muted player's mouth and mark go on, so one sees being talked to and why nothing is
   heard. Its avatar's sounds are silent too. To make someone disappear is blocking (#204).
5. **Volume per player:** 0 to 2 (+6 dB) of the voice as the normaliser leaves it. Its avatar's sounds follow downwards only.
   Kept by player id, also after it left; the node numbers players on, so nobody inherits a setting before 65,536 joins. Who
   joins again has a new number and starts afresh.
6. **Volume of everything:** 0 to 1, in the mixer after the sum and before the limiter. The order is normaliser, the
   user's volumes, limiter: nothing passes -1 dBFS, whatever is set.
7. **Earmuffs:** others are full to 1.5 m, fade, and end at 4 m, on top of what the world says. The distance counts from the
   player's own head, not the camera, which may stand metres behind. Avatars' sounds likewise.
8. **Who is talking:** a disc with bars above the head, in the world and over everything in front of it, of one apparent
   size from 2 m on: bright green while heard, dim and struck through while muted or out of earshot. It stays 0.4 s after the
   mouth last moved.
9. **Devices:** the default one, followed as before, or one chosen for the session. While the chosen one is away the default
   takes over; it is looked for every 3 s.
10. **The menu's page "Voice",** after Locomotion: Players, Microphone (off, push to talk, always on; which one), Speakers,
    Volume, Avatar sounds, Earmuffs, and last "Talk" (held, push to talk) or "Mute me" (always on), which one-handed players
    without a talk button use (ADR 0170). Players are listed by number and distance, nearest first, seven to a page, with
    "talking" and "muted" in the label. Who is listed is fixed when the menu opens: a list that shifts under the pointer
    would mute the wrong one.

## Consequences

- **How good:** measured against the timings three Windows voices (British, German, American, all women) report for 97 s of
  speech, the same slowed down to a man's pitch, and through Opus: the right one of six in 52 % of the vowels' frames, most
  others a neighbour (`E` for `I`, `O` for `aa`). `s` came as `SS` in 78 % of its frames, slowed down mostly as `CH`. Silence
  between sentences was always `sil`. Eight to nine changes a second, as speech
  has sounds. No recordings of people were tried. A trained model would do better on vowels; it can replace `Lips::read` alone.
- CPU: about 25 µs per 20 ms and voice on the voice thread, a third of decoding it.
- The mouth is ahead of the sound by what is queued and the device's latency, some 50 ms, less the frame's own way to the
  display.
- A steady hum near the microphone louder than -50 dBFS moves the mouth unless Opus' DTX already took it out; noise
  suppression (#224) helps.
- The volume of everything adds a multiplication per sample to the audio callback, only while it is not 1.
- Nothing is kept across sessions; the client has no settings file yet.
- A headset that comes back while the default device plays interrupts the sound for the moment of the change.
