# 0230: What a player sets is kept in one file on the PC

Status: accepted
Date: 2026-12-26

## Context

Volumes, comfort settings, heights and an avatar's `saved` parameters were gone at the next start (#306). Tracker calibrations (#155,
design doc §7) and adjustments of worn items (#317) will want the same place. Two clients on one PC are normal for tests.

## Decision

1. **One JSON file, `settings.json`,** in `%LOCALAPPDATA%\CIVBB\client`, elsewhere `~/.local/share/civbb/client`; `--data <dir>` names
   another folder. It belongs to the user of the PC, not to an account: a second person uses `--data`.
2. **Which runs use it:** `view` in a window or a headset. With `--frames`, which every `--offscreen` run has, only if `--data` is given;
   `bench`, `measure`, `parity` and `rig` never do, nor do tests, which use folders of their own. The library opens nothing by itself
   (`view::Config::kept`).
3. **Only what changes during a session is kept,** found by comparing the values after each frame with those after the last. So
   a flag wins over the file and isn't kept, also when something else is; what the player then changes in the menu is, though a flag was given.
4. **Kept:** the volume, the avatars' volume, speakers, microphone, its processing and talk mode, eye height, vignette (the headset's
   apart from the desktop's, as the defaults differ), and for the headset own height, turning, steering, seated and one-handed.
   The last two of the sticks could only be flags so far; the headset's menu gets a page for them. A gamepad's turning on the desktop stays a flag.
   Without `--voice` the microphone so is as it was left, no longer always closed (ADR 0161); one that was always open but muted starts muted. Not kept: earmuffs, floor poses, flying, and whom one muted,
   until the client knows accounts.
5. **Saved parameters** are kept per avatar by the content id of its package. Only parameters that ever changed are, by name, so
   the others follow the avatar's defaults.
   - An avatar built again is another package. The first time it is worn it takes over the values of the avatar with its name that was
     worn last; from then on each has its own. Two different avatars of one name can so inherit from each other, once.
   - A value holds only if the parameter is still there, still `saved`, and can hold it as it is: finite, in the range, whole for an int,
     0 or 1 for a bool. Else the avatar's default does. Nothing is rounded or clamped, as another range most likely means something else.
   - At most 100 avatars, four of one name, those worn last; at most about 32 KiB for each.
6. **Writing** is a thread's job: a second after the last change, at most ten after the first, and at once when the client ends. It takes a lock
   (`settings.lock`), reads the file again, puts only its own changes in, writes a temporary file and renames it. Two clients so keep
   each other's changes; for the same setting the last one counts, and each sees the other's at its next start. If the lock can't be
   had for three seconds, it goes on without: the file stays whole.
7. **A file that can't be read as settings** is renamed to `settings.damaged.json`, one with a higher `version` to `settings.newer.json`,
   and the defaults hold. A newer file that appears while the client runs is left alone, and nothing more is kept. A single value out of
   its bounds counts as not set.
8. **Later additions** are new keys, which clients that don't know them leave in place: calibrations in the avatar's record, worn
   items beside `avatars`. `version` counts up only when an old client would misread the file.

## Consequences

- A client that is killed loses the last seconds.
- Deleting the file resets everything, but only while no client runs.
- A saved parameter that an animation changes all the time writes the file every ten seconds.
- `join.cmd` passes `--voice push`, so there the talk mode is always that.
- Calibrations (#155) can't simply be taken over by name: the new build may have other bones.
