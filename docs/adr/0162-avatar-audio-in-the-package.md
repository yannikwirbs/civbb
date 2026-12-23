# 0162: Avatar audio in the package

Status: accepted
Date: 2026-12-23

## Context

Design doc §7 maps avatar AudioSources and the state behaviour that plays them; §13 "World and avatar audio" wants clips
as Opus. #51 adds the format, the exporter mapping and the events the animator emits, #226 playback and its limits. The
clips are untrusted content.

## Decision

1. **Model.** A document has `audio`: clips and sources (node, clip, play on active, loop, volume, pitch, spatial blend,
   rolloff, distances, doppler). A state action `audio` changes one source: clip by random, random without repeat, cycle
   or entry value, volume and pitch ranges, loop, stop and play on entry and exit, delay. Settings are optional, each
   with "only while stopped". Sources: Unity's documentation, VRChat's public documentation and public MIT-licensed
   tools; no SDK code (ADR 0155).
2. **The compiler makes every clip Opus** at 48 kHz and 64 kbit/s per channel, with `ropus` (ADR 0161). Only `--unstaged` packages hold the source's WAV files.
3. **Own container instead of Ogg**: channels, pre-skip, length, then length-prefixed packets, each one 20 ms frame. Only
   our compiler writes it, so its parser is a page of code, knows the decoded length without decoding, and no player
   needs an Ogg parser for untrusted files.
4. **Sources bring WAV only.** The Unity exporter lets the Editor decode every clip and writes 16-bit WAV. MP3 or Vorbis
   decoders in the compiler would be more untrusted parsing for files the Editor already reads. WAV is read with `hound`,
   resampling is our own windowed sinc.
5. **Caps**: 256 clips, 256 sources, 4,096 audio actions, 600 seconds and 16 MiB for all clips together. `validate` sees
   only the document; `check_clips` checks the clips' bytes, and whoever plays or signs a package calls it first.
6. **A clip that fails stays as an empty clip** with a warning, so no index shifts and a broken sound does not cost the
   avatar.
7. **The animator only reports.** `Instance::audio` holds the events of the last update for everyone's instance, not only
   the owner's; its size is fixed when the instance is made. Whether a source is playing is known to the player, so "only
   while stopped" travels in the event. A state exits when the cross-fade out of it ends, as recorded from Unity 2022.3.
8. **`CIVBB_audio` v1** is a new native extension and `X_audio` its Unity twin of the same shape. Both are additions; no
   other extension's version changes.

## Consequences

- `FORMAT_VERSION` 37: packages built before are refused and have to be rebuilt from their source.
- Not carried over, each reported by the exporter: disabled or muted sources, curves on AudioSource fields, blend curves,
  VRChat's own spatial audio settings.
- Random picks differ between viewers of the same avatar, as the platform does not sync them. Revisit with #226 if that
  is audible.
