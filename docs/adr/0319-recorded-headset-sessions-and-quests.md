# 0319: Recorded headset sessions, played again as scenarios, and quests in the headset

Status: accepted
Date: 2026-12-31

## Context

Only the owner can wear the headset, and telling what looked wrong in it takes many words (#174: "the elbow moves weirdly"). A session of the
viewer in the headset has no window, and a video of the headset's view shows neither the body from outside nor what the controllers told.
Scenarios (ADR 0312) already have cameras, pictures and a log for the avatar (ADR 0314, 0317).

## Decision

1. `view --xr --record <dir>` writes every frame's `civbb_xr::Poses` with its time into a new file there, one line of JSON each: head, grips,
   aims, hand joints, body trackers, sticks, fingers and buttons in the play space. No pictures. Gaze and face are left out until somebody has
   the hardware. The file is flushed twice a second or more, and a cut last line is accepted.
2. A scenario's `headset = "<file>"` makes its player a VR player moved by the recording, on the scenario's clock: each frame takes the last
   poses recorded by then and every button that went down since the frame before. Avatar, world and options are the scenario's to give; the
   recording doesn't hold them, so record with a fresh `--data` folder.
3. `view --xr --quests <file>` hangs a board beside the player with things to do, from a TOML file. One is ticked off by doing it (`done`), when
   its time is up (`seconds`), or by a click of the right stick, which ticks off any; tracked hands have no stick, so theirs go by time. The
   recording gets a line for each, which says what the movements around it were meant to be.
4. The board hangs in the world 34 degrees to the left of where the body faces, not on the head, so that it can be looked away from.

## Consequences

A fix of the arms or the body is tried on the owner's own movements, from any side, without the owner. A recording is about 0.5 MB a second.
It is a person's movements: it stays in `scratch/` and is not committed. On another clock than the headset's the player walks a little
differently, so long walks drift; the poses themselves are exact. Scripts, the network and other players are not recorded.
