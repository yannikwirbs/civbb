# 0165: Voices from where they are: measured ear responses in our mixer, not Steam Audio yet

Status: accepted
Date: 2026-12-23

## Context

Design doc §13 and #223: every voice is heard from the speaker's head with an HRTF and gets quieter with distance, by
Steam Audio. ADR 0158 left the place between a source's ring and the sum for it: in the audio callback, which may not
allocate or wait. Occlusion and reverb come with worlds in Phase 2.

What Steam Audio would need now:

- The maintained bindings are `audionimbus` 0.18 with `audionimbus-sys` 4.8.2-rc.6. The build runs bindgen, so every
  machine needs libclang and, on Windows, a variable saying where it is. The library itself is either installed by hand or
  fetched by the build script from GitHub: a 181 MB archive, without a checksum, per target directory, in CI and the fuzz
  workspace too.
- Building the library from source needs CMake, `flatc`, pffft and libmysofa; no build of ours needs CMake.
- Players would get another shared library beside the client.

All that for what #223 needs of it: two filters of some hundred samples per voice.

## Decision

1. **We filter ourselves,** in `civbb-audio::spatial` (about 350 lines with the table's build, no run-time dependency): one FIR
   filter of 136 samples per ear and source, in the time domain. This deviates from the design doc for the HRTF only.
   **Steam Audio is decided again with Phase 2's worlds,** for reverb and occlusion, where it has no small replacement. Its
   place is ready: the filter sits behind `Source::place`, and Steam Audio's simulation can also feed our mixer.
2. **Measurements: SADIE II, subject D1** (a Neumann KU 100 dummy head; University of York, Apache-2.0,
   doi:10.5281/zenodo.12092466). They come through the crate `openjoc-hrtf-sadie-ii-d1-ku100`, pinned exactly and checked by
   `Cargo.lock`, as a build dependency only: no third-party asset enters the repository, and a clean clone builds without
   other tools. The crate is weeks old with hardly a user. That is acceptable for bytes read at build time and code small
   enough to have been read; if it goes bad, our 180 kB table can be committed instead, by a decision about the rule that
   only CC0 or generated assets are.
3. **The table** (`build.rs`): 36 directions around by 13 heights, 96 samples, left ear only; the right ear is its mirror
   image, so that straight ahead is exactly the middle. The arrival delay at a rigid sphere of 8.75 cm radius (Woodworth) is
   taken out before and put back after interpolating between four neighbours. Against 300 measured directions between
   the table's, that is 1.7 dB off (RMS, 0.5 to 10 kHz); without taking out the delay 3.6 dB, and by detecting the onset
   2.8 dB.
4. **Hand-over:** `Source::place(Place { towards, gain })`: direction in the listener's head frame and what distance leaves,
   packed into one atomic word, so the callback never sees half a change. It takes a new place when the last fade is over
   and fades from the old filters to the new ones over 10 ms, whatever the callback's size. A source without a place is
   silent.
5. **Falloff** (`Falloff`, `WorldRules::voice`): full up to `near`, then as `near / distance`, times `(1 - (d / far)^4)^2`,
   which ends at `far` with no step. Default 2 m and 25 m: -8 dB at 5 m, -14 dB at 10 m, -24 dB at 18 m. 25 m is where the
   node stops forwarding (ADR 0159), so nobody is cut off audibly. A world that sets more needs the node to know
   (Phase 2).
6. **The mixer knows no distances or curves.** Whoever places a source works out its gain, so avatar sounds (#226) can
   have any rolloff without touching the callback. `Source::set_gain` stays the user's volume (#225). A stereo source with a
   place is mixed to one channel.
7. **Who is where:** at the end of each frame the client places every remote player's voice at its avatar's head bone, as
   shown, heard from the headset while it is tracked, else the camera (in third person that is behind the player). The voice
   thread passes it on and only tries the lock, so a frame never holds it up.

## Consequences

- Straight from the side the nearer ear hears a voice-like buzz 10 dB louder and 0.8 ms earlier. Adds under 1 ms of latency.
- CPU per 10 ms callback on the reference PC (median): 8 µs per voice, 17 µs while it moves; 12 voices, the node's cap, 0.25 ms
  if all move, of which 0.05 are the mixer's without this; 64 sources 1.3 ms. Beside parallel builds about twice that.
  `cargo bench -p civbb-audio --bench callback`.
- One dummy head for everyone: up and down, ahead and behind are told apart less well than with one's own ears. Turning the
  head helps.
- No near field: a voice at the ear is as loud as at 2 m. No air absorption, no Doppler.
- The client contains data under Apache-2.0 alone; its notice (`crates/audio/README.md`) must ship with it.
