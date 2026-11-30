# 0147: The node drops climbing past walking and jumping where flight is forbidden

Status: accepted
Date: 2026-11-30

## Context

ADR 0119 point 5 gates flight on the client by `WorldRules` and leaves the instance server to reject flying
movement where the world forbids it (#159), with the tolerance set by the ADR that brings movement validation
(0146). The node holds no world geometry: it cannot tell standing on a ledge from hovering, or walking up a ramp
from flying along it. Worlds carry no flight rule yet (Phase 2).

## Decision

1. **A server setting** `Config::flight` (`civbb-node serve --flight`), off by default, for every instance of the
   node, until the world document carries the rule and the instance reads it.
2. **What the node checks: climbing.** The client's controller walks slopes up to 45° and steps 0.3 m, and jumps
   3 m/s under 9.81 m/s² (0.46 m), all times the avatar scale. So over any stretch of applied poses the root rises at
   most the horizontal path walked plus a jump and a step. `validate::Climb` keeps the path walked and the lowest
   *height minus path* seen; a pose whose height minus path exceeds that lowest by more than `(0.46 + 0.3) × scale
   + 0.5 m` is flying. Scale is estimated from the pose's eye height over 1 m (at least 1), high for usual avatars;
   #200 replaces it with the avatar's own eye height.
3. **On violation: drop**, unacknowledged and not relayed, counted as `flight`; no strike (honest steep stairs can
   trip it). Moving on horizontally or down brings the player back within the bound, so honest false positives heal.
4. **Teleports restart the climb.** The first pose and a jump past the speed limit that spends a teleport (ADR 0146
   point 4) start a new climb there, so respawns above the fall point pass. With flight allowed a failed check also
   restarts the climb, so the setting can change without stale state.

## Consequences

- Caught: rising straight up or steeper than 45° beyond a jump, at any speed. Not caught: hovering, flying level,
  or rising at 45° or flatter, which look like ledges and ramps to a node without geometry; those need the world's
  colliders on the node (Phase 2). A flyer can also hop by teleports (over 2 m at once, one per 2 s after three).
- Entering a station whose seat is more than about 1.3 m above the ground (scale 1) is dropped until the player
  moves; stations get their own handling when the node knows world objects.
- The client's test world allows flight (ADR 0119): run the node with `--flight` for manual tests that fly.
