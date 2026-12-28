# 0307: Seats go with what scripts move, and one of two who sit down at once gets up

Status: accepted
Date: 2026-12-29

## Context

ADR 0271 gave worlds stations and left open: stations on nodes that move, two who sit down in the same moment, and the reach of small
avatars. Since ADRs 0281 and 0296 scripts move a world's nodes, so a seat in a cart stays behind when the cart leaves. A change to the wire
would make everybody need a new client and node.

## Decision

- **A station is where its nodes are drawn**, seat and exit, in the same frame: after the scripts' changes are taken and before the avatars
  step. Who sits there goes along with the avatar, the camera and the headset's play space. Position counts every axis of the scales above it.
- **Only the turn about +Y is followed**, and it turns the player's view with it. A sitter stays upright, as the wire has a heading only.
- **A seat that is switched off** (its node or one above it) is not sat in, and who sits there gets off at the exit.
- **Two who sat down at once**: the node is not told of seats. For 2 s after sitting down, whoever sees a player with a lower number in the same
  seat gets off at the exit. Later nobody is thrown out, so nobody can clear a seat by claiming it. Not checked once the seat has moved since:
  others are shown some 100 ms late, and a neighbour would pass through one's own seat.
- **Reach** grows with the avatar's scale and never shrinks below that of scale 1, as for pressing (ADR 0293).
- **Content never holds a player**: jump and use always leave. A world's wish for a seat without an exit stays unheard.

## Consequences

- No change of the wire, the node or the format.
- The player's own number decides, not who was first: of two within a moment of each other the later one may keep the seat.
- Two still share a seat where one doesn't show the other (safety), or where it moves as they sit down.
- Others in a moving seat are still shown where their poses say, behind it by the playback's delay, and their seat may look free. To be fixed on
  the viewer's side, by showing them on the seat they sat down in.
- Nodes that a world's own animator moves are not followed; exported worlds have none.
- Not built: walking about in a station, scripts that seat or unseat players or hear of it, a station's own animation.
