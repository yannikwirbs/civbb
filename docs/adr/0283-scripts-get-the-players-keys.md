# 0283: World scripts get the player's keys, buttons and axes

Status: accepted
Date: 2026-12-28

## Context

ADR 0281 runs a world's scripts with an empty input. Worlds ask for keys, buttons and axes by Unity's numbers and names,
and a script's frame comes less often than the client's while an answer is outstanding.

## Decision

- **Where.** `client/src/controls.rs`, resource `Controls`: keyboard and mouse buttons from the window, gamepads from
  gilrs, VR controllers from the headset's poses. Unity's `KeyCode` numbers, keys by position; the pads' and controllers'
  buttons are `JoystickButton0` (330) on. The button table (`Fire1` to `Fire3`, `Jump`, `Submit`, `Cancel`) is made of codes.
- **Edges** count between the frames sent to the scripts, so none is lost while an answer is outstanding. Two presses of one
  key within one such frame are one "down".
- **Axes.** `Horizontal`, `Vertical` (keys, pads and `--walk` on the desktop; the left stick, not turned by the steering, in
  VR), `Mouse X`, `Mouse Y` (up positive, raw counts x 0.05, as Unity's default sensitivity), `Mouse ScrollWheel` (0.1 per
  notch), and in VR the `Oculus_CrossPlatform_*` thumbsticks (up positive), index and hand triggers. Sticks have the
  client's dead zone. Not smoothed as Unity's `GetAxis` is. One-handed VR play gives only that hand's names: nothing is
  put on the other hand's, so `Horizontal` needs the left one.
- **Menus.** While the menu or the start screen has the input, and for the frame after, a script sees no new press; a key
  it was told is held is up once, and stays unpressed until pressed again. A press it never saw gives no release either.
- **Shared.** Keys work for the client and the scripts at once (E sits down and is a key). No rebinding, no input events,
  no text input.

## Consequences

"They get no input" (ADR 0281) no longer holds. A script, which is untrusted, learns only what the tables hold, only while
it runs and the window has the focus; what is typed into the start screen or a menu never reaches it.
