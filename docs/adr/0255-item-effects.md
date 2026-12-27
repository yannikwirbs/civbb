# 0255: Items that change the view of who uses them

Status: accepted
Date: 2026-12-27

## Context

#300: a toy-box item may change what its holder or wearer sees. The renderer's half is ADR 0253. A package is untrusted, a
view that flickers can harm, and the player must always have a way out.

## Decision

- The item role gets an optional `effects` (hue, hue_speed, grey, wobble, waves, wobble_speed, blur, blocks, edges). All but
  `waves` are shares, 0 to 1, of the most that a client shows, so the caps can be tuned without building packages again.
  No format version: a package without effects keeps its bytes. An older client refuses one with effects as undecodable.
- They change only the view of this client's own player; nothing goes over the wire. A thing counts once it is in that
  player's hand, and stays on when it is then put on. What another puts on somebody (ADR 0244), or what a player comes back
  wearing, does nothing until taken into the hand: nobody switches effects on for somebody else.
- Things add up, field by field, up to the cap, times the player's strength (menu, kept; default half, 0 is never).
- One guard against strobing, whatever the package says and however fast hands are: what is shown moves towards what is
  asked for by at most its cap per 1.5 s, and a step is at most 0.1 s. Colours swing to and fro instead of going round, so
  nothing wraps.
- The caps and the fastest speeds (`client/src/toys/effects.rs`) are guesses at comfort, to be tuned in a headset.
- The way out ends all at once, without easing: key O, a click of the right stick (one-handed: that hand's), or "Stop
  effects" in the menu. A thing comes back only when let go of or taken off and taken again. The Vive wand has no right
  click: there it is the menu.

## Consequences

- The item's own image over the view (part 3 of #300) is not decided here. Gamepads have the menu only.
- Others can't tell that somebody sees effects.
