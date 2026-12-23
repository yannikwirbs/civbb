# 0169: Avatar sounds: played by a thread of their own, never louder than a voice

Status: accepted
Date: 2026-12-23

## Context

Design doc §13: avatar audio is capped in volume, distance and number of sources, and every user can switch it off. Packages
hold Opus clips and sources (ADR 0162), the animator reports what its audio actions do, and the mixer places sources (ADR
0165). Open are who keeps track of what plays, where strangers' clips are decoded, and the numbers.

## Decision

1. **What plays is part of the island step** (`sounds/sources.rs`). Every step applies the animator's events to the sources
   and moves the playing ones on by the clock, heard or not. No event is lost however often an island steps between two
   frames, "only while stopped" is answered in place, and a sound that comes within earshot is where it would have been.
   - A source starts when its node becomes active if it says so, and stops when the node goes inactive. An event that plays
     a source whose node becomes active in the same step works; Unity should refuse it, as it writes activity after a state's
     entry. This and the next point are how we understand Unity's documentation, not recorded.
   - Choosing another clip stops the source.
   - Backwards (negative pitch) and speeds under 1/16 are silent.
2. **Each frame picks what is heard** and hands the whole list over. Avatars that leave, are swapped or reset, and sounds
   switched off, are simply not in it any more; what is missing is faded out over 10 ms.
3. **Limits:** one rule, **an avatar is never louder than a voice from the same place.**
   - *Volume:* each 20 ms of a clip is brought down to the loudness of a voice (-20 dBFS RMS) if it is above, before it
     starts, never up. If the volumes of an avatar's sounds add up to more than 1 they are divided by that sum.
   - *Distance:* a source's own rolloff applies, but never above the voices' (`WorldRules::voice`: 2 m, silent at 25 m),
     whatever its distances or its spatial blend say. Whoever cannot be heard talking cannot be heard sounding either.
   - *Number:* 4 at once per avatar, 16 in all, the loudest at the listener's ear; one already heard keeps its place until
     another is 3.5 dB louder. 4 are ambience, music and two effects; 16 cost what the numbers below say.
   - *Voices:* avatars' sounds hold at most 24 of the mixer's 64 sources, those that still fade out included. The other 40
     are for speakers, more than three times what the node forwards at once (ADR 0159). If more than 40 have talked within
     a minute, the one heard longest ago gives way.
4. **Off switch:** `AvatarSounds::volume`, 0 (off) to 1, on top of all that; `view --avatar-sounds 0..1`. The menu is #225.
5. **A thread of their own decodes** (`civbb-sounds`, every 10 ms, at normal priority), not the voice thread: a stranger's
   clip can delay other sounds, but no voice. `mixer::Control` can be cloned for it, with a lock the callback never takes.
   - **Clips stay encoded,** 8 kB per second and channel, shared by all copies of an avatar. They are decoded packet by packet
     while heard, about 60 ms ahead. Loops start over with a fresh decoder, so they have no gap.
   - **Untrusted:** `check_clips` comes first; an avatar whose clips fail it is shown silent, not refused, as unstaged
     packages hold WAV files. At most 4 packets per sound and wake-up are decoded, whatever the clip, its loops or its
     speed ask for. The decoder is that of ADR 0161, which gives bounded samples for any bytes. `clip_play` fuzzes the way.
6. **Spatial blend** (`Spec::spatial`, 0 to 1): 0 keeps stereo and ignores the direction. In between, that share of the
   ear's response and delay is used and the rest passes unchanged, in the same filter, so it costs nothing more.
7. **The viewer opens the default output** even without a node; `measure`, tests and, unless connected, `--offscreen` do not.

## Consequences

- Memory: at the caps a package keeps 10 MB of clips (hostile ones 16) instead of 230 MB decoded; a sound being heard takes 120 kB (mono) or
  180 kB (stereo), so 3 MB for all 16.
- CPU: on the reference PC decoding takes 27 µs (mono) or 53 µs (stereo) per sound and 10 ms, twice that at triple speed
  (`cargo bench -p civbb-audio --bench clip`): 9 % of one core for 16 stereo sounds. The packet limit bounds hostile clips at
  about 40 %, of this thread only. In the callback a sound costs what a voice does (ADR 0165).
- A full-scale burst that lies across two packets can be up to 3 dB above a voice for its 20 ms.
- Distances are not scaled with the avatar.
- Every client runs the animators itself, so random picks differ between listeners, and who joins later hears a loop from its
  beginning. Accepted: nothing about sounds is sent.
- A world's own sources, once worlds have any, would fall under the same limits; Phase 2 has to tell them apart.
- Not built: doppler and curves on AudioSource fields.
