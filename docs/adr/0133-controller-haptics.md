# 0133: Controller haptics: one vibration action per hand, asked for by systems, sent after the frame

Status: accepted
Date: 2026-11-29

## Context

#173 asks for haptics on controllers (design doc §17, "Haptics on controllers plus OSC-driven vests and bands"). The
OpenXR session lives on the simulation thread (ADR 0123); systems that decide what to feel (the VR menu, ADR 0130)
run inside `Viewer::frame` and have no session. Contacts touching a hand are the other user the issue names, but no
avatar has volumes that mark its hands yet (the contact pass knows receivers and senders, not hands).

## Decision

1. **One `haptic` output action per hand** in the player action set (subaction paths left and right), bound to
   `/user/hand/<hand>/output/haptic` on every suggested profile (simple, Touch, Vive, Index).
   `civbb_xr::Pulse { seconds, frequency, amplitude }` and `Session::pulse(hand, pulse)` apply an
   `XrHapticVibration`: 0 seconds is the runtime's shortest (`XR_MIN_HAPTIC_DURATION`), frequency 0 the runtime's
   choice, amplitude clamped to 0..1. A new pulse replaces one still running on that hand (OpenXR's rule).
2. **Systems ask, the XR loop sends.** The client's `Haptics` resource (added with the headset) holds at most one
   pulse per hand per frame, the strongest asked for. `xr::frame_loop` takes it after `Viewer::frame` and calls
   `Session::pulse`, on the same thread as the session, before the next wait. The desktop has no `Haptics` resource,
   so systems there ask for nothing (gamepad rumble is not part of this).
3. **The VR menu** ticks the pointing controller (`HOVER_PULSE`: 10 ms, amplitude 0.25) when the hover moves onto
   another sector or the centre, a new page included, and pulses it (`PRESS_PULSE`: 20 ms, amplitude 0.6) when the
   trigger presses while the menu is open. Resting on a sector and holding the trigger feel like nothing.
4. **Contacts on the hands** wait for a rule naming which volumes are hands (#179). OSC haptics bridges keep
   working through contact parameters once OSC exists (design doc §17).

## Consequences

- Any later system (contacts, grabbing, world scripts) asks through `Haptics::pulse` without touching the session.
- One pulse per hand per frame: overlapping requests within a frame collapse to the strongest; patterns longer than
  one pulse need their own state across frames.
- The durations and amplitudes are guesses; the owner's headset check (#174) decides whether they feel right.
