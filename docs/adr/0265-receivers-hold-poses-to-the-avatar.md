# 0265: Receivers hold a pose to the avatar, the node does not

Status: accepted
Date: 2026-12-28

## Context

#200 asked the node to check reach, eye height and parameter bits against the avatar's manifest, instead of ADR 0146's fixed 8 m. The
node knows only an avatar's id. It would need those facts from the hub for every avatar named, a cache, a rule for avatars that
the hub does not know (hosts without one, ADR 0181), and a decision on what holds until the answer is there.

Every client that shows the avatar has it already. What a stranger's pose could do there:

- `eye_height` was taken as sent: up to 65 m tall.
- The hips' goal moves the body up to 8 m from where the node and the voice take the player to be, much for a small avatar.
- Hands and feet cannot leave the body: IK only turns their bones. Parameter bits past or short of the avatar's are left alone.

## Decision

- `remote::drive` holds the eye height to the client's `EYE_MIN` to `EYE_MAX` (an avatar outside that range may keep its own), and goals
  and bend points to three of the avatar's own eye heights from the origin. It pulls them in and drops nothing: a wrong guess costs an
  honest player a slightly shorter reach, not their pose.
- The node keeps its absolute bounds (ADR 0146) and learns nothing about avatars. #200 is closed with this.

## Consequences

- It holds on nodes without a hub too, and from the first pose with the avatar.
- The sender is not told and gets no strike. Someone whose client lies looks odd for others, and within the bounds.
- If the node ever simulates contacts or grabbing itself, it needs the avatars, and this has to be decided again.
