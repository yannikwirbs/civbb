# 0306: Hands on a world's pickups

Status: accepted
Date: 2026-12-29

## Context

ADR 0303 says what a held object is to the scripts. It leaves open how a hand gets hold of it in the client, beside the toy box (ADR 0222), hair
(ADR 0266) and pressing (ADR 0293), and what happens when two players take the same object.

## Decision

- **Same inputs as things**: Q and R at a desk (again to let go), closing and opening the hand in VR. Of what a hand could take, a toy that is pointed at
  comes first, then a pickup, then hair. E and the trigger still press; in a hand that holds a pickup the trigger uses it (`OnPickupUseDown/Up`), at a
  desk the left mouse button, for the right hand if it holds something, else for the left.
- **Where it sits**: the object keeps its turn to the hand, and the point that was pointed at comes to the palm; what the palm touches stays where it is. At a desk the
  turn is measured against the raised hand. No grip points, no easing.
- **The hand's placement is made after the avatars' step**, in the world's island, so that the object is in the hand in the same frame; the scripts hear of it with
  their next frame. Until that frame is given, the hand's word wins over what they wrote.
- **Pickups never block a player**, held or not, but rays meet them, trigger colliders included. VRChat's pickups don't push players either, and one in the hand would
  push who holds it. Rays go through what one's own hands hold.
- From one hand to the other only in VR and by touch: `OnDrop`, then `OnPickup`.
- **An open menu** takes no hold and ends a use; letting go works.
- **Two take it at once**: the node's last word counts (ADR 0298). In the first second after taking, another's ownership is not acted on, since it may be older than one's own request.
  After that, whoever is not the owner lets go.

## Consequences

- Nothing new on the wire: the node learns of an owner as when a script calls `SetOwner`.
- Two players may both show the object in their hand for up to a second.
- Skinned pickups can be taken by touch only, as collision is the rigid meshes.
- What others see moves only if a script syncs it (ADR 0303); `VRCObjectSync` would be the next step.
