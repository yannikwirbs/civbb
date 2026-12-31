# 0322: Recorded desk sessions, played again with the recording's own frame lengths

Status: accepted
Date: 2026-12-31

## Context

ADR 0319 records headset sessions. At the desk the owner filmed the window instead, and a session guessed from frames what was pressed (#390).
All desk input goes through `view::Happened` (ADR 0312), so it can be written down and done again. A scenario's clock is fixed; a window's frames
are not evenly long.

Measured: 45 s of walking, running, jumping and turning in the test world, recorded and played again, the largest distance to the recorded player,
taken once a second.

| Frames recorded | Recorded lengths | 60 a second | 144 | 240 | 1000 |
|---|---|---|---|---|---|
| about 7 ms, hitches of 55 ms | 0.0000 m | 0.072 m | 0.033 m | 0.027 m | 0.029 m |
| about 17 ms, hitches of 100 ms | 0.0000 m | 37 m | 37 m | 37 m | 37 m |

One collision that goes otherwise is enough for the 37 m; a finer fixed clock doesn't help.

## Decision

1. `view --record <dir>` without `--xr` writes a desk session: a first line with what was shown (avatars, world and key by path, files with their
   BLAKE3 hash, copies, options, kept settings, the window's size), then a line per frame with its length, what happened before it and, once a
   simulated second, the player's place, view direction and posture. Everything is loaded before the first frame.
2. A scenario's `desk = "<file>"` plays it **with the recorded frame lengths as the clock**. The recording says what `avatars`, `key`, `copies`, `world`, `size`,
   `rate`, `view`, `steps` and `headset` would, so these are errors beside it; `pictures`, `cameras`, `expect` and `limit` are the scenario's. It ends with the
   recording or at `limit`. The log's first line has `"rate":0`.
3. **The player ends within 0.01 m** of the recording in the test. The log has `replay`'s `drift` (metres) and `turned` (degrees); over 0.1 m the run
   says since when.
4. **F9 sets a mark** while recording, shown for two seconds. The replay's log has it as the event `mark` with the name `mark-1`, `mark-2` and so
   on, which `expect` can use as a time.
5. A window's size is a `Happened` too, and an offscreen renderer follows it.
6. Never recorded: what is typed on the start screen (nothing is written while it shows), names of audio devices, voice, other players, what a world's
   scripts decide. A gamepad is not opened while recording. `--record` at the desk is refused with a node, `--items`, `--trackers`, `--walk` and
   `--offscreen`: the menu or the player's place would depend on something the file doesn't have.

## Consequences

- What the owner saw is there again with log and cameras, faster than it was played. A minute at 144 frames a second is about 0.2 MB, more with
  much mouse movement.
- In a window scripts answer when they are done, in a replay in every frame: who stands on something that scripts move can drift. `drift` shows it.
- After a change to walking or collisions an old recording drifts, which is what one wants to see.
- A recording is a person's input: it stays in `scratch/` and is not committed.
- Sessions with a node or things to hold, and gamepads, still need another way.
