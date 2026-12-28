# 0303: Holding a world's objects

Status: accepted
Date: 2026-12-28

## Context

Worlds have things to pick up: a cue, a pen, a card. In Unity the component `VRC_Pickup` says so; scripts hear `OnPickup`, `OnDrop`,
`OnPickupUseDown` and `OnPickupUseUp` (ADR 0290), read who holds a thing and make a hand let go. Nothing in the client raises these events,
and `VRC_Pickup` is no component for the compiler (#349, #340). The toy box (ADR 0222) has hands that take things, but its things are the
node's; a world's objects belong to its scripts and to who owns them (ADR 0298).

## Decision

- **One more kind of component**, 11 `VRC_Pickup`, in ADR 0291's table, with these properties:

  | number | property | type | default |
  | --- | --- | --- | --- |
  | 19 | pickupable | number | 1 |
  | 20 | DisallowTheft | number | 0 |
  | 21 | InteractionText | text | empty |
  | 22 | UseText | text | empty |
  | 23 | holder: the number of the player who holds it | number | 0 |
  | 24 | hand: 1 left, 2 right | number | 0 |

  23 and 24 are the host's: scripts only read them (`IsHeld`, `currentPlayer`, `currentHand`), and a write stops the module, as other
  misuse of an import does.
- **One more import**, `drop(object)`: a deed, `Deed::Drop`. A thing that nobody here holds ignores it.
- **A frame brings** what hands did: `Frame::moved`, local transforms the host sets before anything runs, which don't come back as the scripts' own changes, and
  `Frame::held`, every object held with its holder and hand; what isn't in the list is not held.
- **Who moves a held object** is the client of who holds it: it keeps its place to the hand, whatever its parent does. If a script moves it too, the hand wins with the next frame.
- **Taking it makes the player its owner**, as VRChat does, before `OnPickup`. Others see it move only if a script syncs it: that is Udon's rule too, where `VRCObjectSync` is a component of its own (not built yet).
- **Letting go leaves it where it is.** There are no rigid bodies (ADR 0291 only keeps their values), so nothing falls or flies.
- **It is let go of** by the hand, by `drop`, when it is switched off, and when somebody else becomes its owner. Each time `OnDrop` follows.
- `pickupable` counts for taking only; who holds the thing keeps it.

## Consequences

- `DisallowTheft` is carried and read, but holding is known only to the client that holds: `IsHeld` is false in the others' worlds until objects are synced.
- Not built: `orientation`, `ExactGun`, `ExactGrip`, `proximity`, `AutoHold`, throwing, `GenerateHapticEvent`, `GetPickupInHand`, and the two texts are not shown.
