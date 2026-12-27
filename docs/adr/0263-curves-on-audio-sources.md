# 0263: Curves on audio sources

Status: accepted
Date: 2026-12-27

## Context

Avatars toggle, fade and tune their sounds with curves on `AudioSource` fields (#238). ADR 0162 left these out: the
importer dropped them and disabled sources were not exported.

## Decision

- A curve target `audio` (source index; `volume`, `pitch` or `enabled`) and a field `AudioSource.enabled`, true unless
  written. Becoming enabled counts as the node becoming active.
- A property some clip animates takes the animator's value in every step, after that step's audio events, as switched
  renderers do: Unity's Animator writes a bound property each frame, over what a play audio behaviour set. A property
  no clip animates stays under the events. Volume is clamped to 0 to 1, pitch to -3 to 3.
- Unity dialect 1 is unchanged: the importer types the `Component` curves `AudioSource.m_Volume`, `m_Pitch` and
  `m_Enabled` and drives the first source on the node, so earlier exports need no new export.
- Not carried over: curves on other AudioSource fields, muted sources, VRChat's own spatial audio settings.

## Consequences

Format version 41. A source disabled in an earlier export is absent from it until exported again.
