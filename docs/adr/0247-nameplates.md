# 0247: Nameplates

Status: accepted
Date: 2026-12-27

## Context

Names are known (ADR 0242) but only the menus say them: in the world one can't tell who is who (#328).

## Decision

- A plate over every other player shown: the name, "Player N" until it is known. A player that "Friends only" hides has no
  island and so no plate; a hidden avatar's stand-in keeps its name (one wants to know who it is). The own player has none.
- It lies in the world, faces the viewer, just above the talker's mark. Its letters are 0.02 m high per metre from the viewer,
  at least 0.05 m. Whole up to 15 m, gone at 20 m; the 32 nearest at most.
- Drawn over everything, walls and avatars too (the overlay pass has no depth), before the talkers' marks; not in the mirror.
- Glyphs come from the menu's text, as the renderer has one atlas. A name is laid out once and again only when the atlas is
  another (`Text::generation`). Nothing while the start screen is up, nothing before fonts are there.
- "Names" on the menu's Safety page switches them off; on by default, kept across starts.
- Not now: colours for friends, badges, distance or size settings, occlusion, plates for things.

## Consequences

Names show through walls, as talkers' marks do; occlusion needs a depth-tested overlay. Names are at most 20 of
`[A-Za-z0-9_]`, so the atlas holds their glyphs.
