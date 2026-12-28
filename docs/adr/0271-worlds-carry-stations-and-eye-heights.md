# 0271: Worlds carry stations and eye-height limits

Status: accepted
Date: 2026-12-28

## Context

Design doc §7: a world has seats that players use, and may narrow how big visitors are. ADR 0114 built stations in the
client, with the test world's bench written into `main.rs`, and left world content and eye-height limits open (points 1
and 5, amended here). ADR 0270 gave documents a world role.

## Decision

- `World { rules, stations }`, `Station { seat, exit, seated }` with node indices (`seated` true unless said),
  `Rules::eye_height: Option<EyeHeights { min, max }>` in metres. Unknown fields are refused, at most 256 stations,
  `FORMAT_VERSION` stays. Nodes count at rest.
- The seat node is a point on the seat's surface below the hips; its +Z on the ground is where the sitter faces. With
  `seated: false` the avatar's origin goes there. The exit node is where the player stands afterwards.
- A seated avatar's origin is `seat - (sit_height - 0.1 * rest_hips_height) * scale` in y, worked out every frame.
  `sit_height` is the hips' height in the built-in sit pose; the tenth stands for thigh and pelvis. Without a humanoid
  the origin is the seat. An avatar with a sit animation of its own is fitted by the built-in pose too: good enough.
  A big avatar's feet go through the floor and a small one's hang, as on a chair of the wrong size.
- A world's eye heights, cut to 0.2 to 5 m (ignored where that leaves nothing), clamp the shown height, chosen or the
  avatar's own. The chosen height is kept and changes only when the player resizes.
- A seat is taken while a remote island in a station stands within 0.3 m of it on the ground. No change to the wire or
  the node: two who sit down in the same moment both sit, and somebody this client doesn't show (safety) takes none.
- Not built: a station that the player cannot leave (content must not hold a player; needs scripts to make sense),
  moving in a station, a station's own animation (needs controllers in worlds), stations on animated nodes, the node
  checking seats, a glTF extension or exporter for worlds.

## Consequences

The reach of use is measured from the player's feet to the seat's surface, so somebody scaled below about 0.3 cannot
reach a 0.45 m bench. Sit animations of an avatar's own that place the hips elsewhere are off by that much. Where a
world's lower limit would make the player grow and there is no room, the player stays as it was.
