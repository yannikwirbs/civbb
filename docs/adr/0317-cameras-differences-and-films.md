# 0317: Cameras of a scenario, differences of two moments, contact sheets, videos and curves

Status: accepted
Date: 2026-12-31

## Context

Scenarios (ADR 0312) take pictures of the run's own view. ADR 0314 gives pictures of one moment from other cameras, with the avatar, mesh and material of each pixel. #381 wants to see what changed between two
moments and to look at a part of an avatar without working out coordinates.

## Decision

**Cameras** have names, and every picture is taken from each of them too: `<frame>-<name>-<camera>.png` beside the own view's `<frame>-<name>.png`.

    cameras = [
        { name = "eyes2", frame = "eyes", of = 2 },
        { name = "side", frame = "whole", of = 1, yaw = 90, up = 10 },
        { name = "round", frame = "whole", of = 1, yaw = 30, away = 4 },
        { name = "gate", at = [0, 2, 6], to = [0, 1, 0], fov = 40 },
        { name = "behind", view = "third" },
    ]

- `frame` is `eyes`, `head`, `hands`, `left_hand`, `right_hand`, `feet` or `whole`. The camera follows that part of avatar `of` and keeps just so far away that it fills the picture. It looks from the
  front: of the face for `eyes` and `head`, else of the avatar. `yaw` goes round to the avatar's left, `up` above it, in degrees. `away`, in metres, holds the distance instead: that is the orbit camera.
- `at` and `to` is a camera that stands still, `view = "third"` the player's third person. First person is only the run's own view (`view = "first"`): another camera sees the player with its head and would look out
  from inside it.
- `fov` is vertical, in degrees: 30 for `frame`, else the viewer's.

**Differences:** `diffs = [{ name = "blink", between = [14.0, 14.1], camera = "eyes2" }]`. A moment is a time in seconds or the name of a `picture` step; without `camera` it is the own view.

- A pixel has changed when a colour channel is more than 8 of 255 off, as in ADR 0316. FLIP isn't used: it spreads an error over the pixels beside it, and the parts and the box would be wrong.
- It counts for the part it shows in the first picture and for the one in the second. A part's share is its changed pixels over all pixels that show it in either.
- `diffs.jsonl` in the run folder has a line for each: frames, camera, share, box, and the parts with the most changed first. The heat image is `<second frame>-diff-<name>.png`.

**Contact sheets, videos, curves**, each with `name`, and `camera`, `from`, `to` that may be left out:

    sheets = [{ name = "blinks", camera = "eyes2", from = 14, to = 15, every = 0.1 }]
    videos = [{ name = "walk", from = 2, to = 8 }]
    curves = [{ name = "lids", camera = "eyes2", who = "avatar 2", material = "EyeWhite" }]

- A sheet is `sheet-<name>.png`, small pictures in rows with the time above each.
- A video is `<name>.mp4`. Every frame goes to `ffmpeg` through a pipe, so frame n of it is frame n after `from`. Without ffmpeg, or when it fails, there is a message on stderr and no video; the run doesn't fail.
- A curve is `<name>.csv`: for each frame the pixels of that part, their mean colour and brightness. `who` is `avatar n` or `world`, `mesh` and `material` are names in its document.

**An expectation can look at a difference:** `{ diff = "blink", who = "avatar 2", material = "EyeWhite", least = 0.5 }` is the share of that part, without `who` that of the picture.

**None of it is in `log.jsonl`:** a run repeats its log byte for byte, which isn't promised of pictures. The log only has the names of the files.

## Consequences

- A camera that follows hides that its part moves. Whether an avatar moved is asked of the log or of a camera that stands still.
- Cameras go through walls and look through what stands between.
- ffmpeg is run as a program if it is there, never linked or shipped.
- The generated `eyes` avatar has eyes that can be seen: whites and pupils on its first mesh, which a blink closes.
