# 0235: Worn items and tracker calibrations are kept, and two more settings

Status: accepted
Date: 2026-12-26

## Context

ADR 0230, point 8, left the adjustments of worn items (#317) and tracker calibrations (#155, design doc §7) as later additions to the
settings' file. #319 asks for a way back to an avatar's defaults and for a gamepad's turning in the desktop menu.

## Decision

1. **Worn items:** `items`, beside `avatars`, by the item's content id: per part it was worn on, the seven numbers of its `Adjust`, so
   each hand has its own. An item built again starts anew; nothing is taken over by name. At most 100 items, those dialled last. A part
   with a number that doesn't fit counts as not set. Only what the player dialled while wearing the item is kept.
2. **Calibrations:** `trackers` in the avatar's record: role, position and rotation of each body tracker; head and hands follow from
   the avatar. An empty list means calibrated without any. By content id only, never by name: another build may have other bones.
   A position over 10 m, a rotation that is no unit quaternion or an unknown role is left out. With scripted trackers (`--trackers`)
   nothing is given or kept.
3. **Reset an avatar:** a button in the menu, behind a second one, sets every parameter the menu may write (`external`, no trigger) to
   its default. The defaults are then kept like any other value; nothing is deleted from the file.
4. **Desktop turning:** `turning` beside the headset's `headset.turning`, each with its own menu entry. A flag wins over both.

## Consequences

- No new version of the file: old clients leave the new keys alone.
- A reset keeps the defaults as they were: an avatar built again with other defaults takes over the old ones by name.
- Kept calibrations are wrong if the trackers are strapped on elsewhere; calibrating again replaces them.
