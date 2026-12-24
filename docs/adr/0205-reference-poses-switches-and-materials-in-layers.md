# 0205: Reference poses, switches and materials in animator layers

Status: accepted
Date: 2026-12-25

Changes ADR 0197's table (switches, material slots) and ADR 0063's point 4 (additive body poses).

## Context

#265 left three differences between Unity's layers and ours (#272). About 3,400 small controllers were recorded in plain Unity
6000.3 (`Goldens.Record`) to find the rules.

## Decision

1. **Switches.** An animated flag (a node's `active`, a renderer's or constraint's `enabled`) is on when its value is more than
   0.001 away from 0 (`civbb_anim::on`), not from 0.5. So a layer at weight 0.1 switches on and one at 0.9 switches nothing off,
   and a cross-fade switches on when it starts and off when it ends. Additive groups follow from the same sum.
2. **Reference pose.** An additive layer adds the difference from `Clip::reference_time`, in seconds, clamped to the clip. The
   exporter writes Unity's *Additive Reference Pose* there. The field is left out when it is 0, the first frame, so existing exports
   and packages are the same bytes and mean the same, and `FORMAT_VERSION` stays; an older client refuses a package that has one.
3. **Additive layers** turn rotations by `normalize(w * xyz, w-component)` and move the body along its own axes, as additive groups do.
   How far it moves is measured along its axes in the reference pose.
4. **Material slots** are never blended, in any layer or group:
   - of the clips and states a layer plays, the heaviest one's material counts, the first of equals;
   - a layer or group replaces what is below when its weight is above 0.5. Up to 0.5 the renderer's own material shows, not the
     one below; a motionless Write Defaults on state takes its share off the layer's weight;
   - additive layers do the same, without a reference pose.

   Before, a fade between materials 1 and 3 showed 2 on its way.
5. **The default fills up** what a slot's sources lack to a weight of 1, but takes nothing off when a direct tree's clips weigh more:
   two clips that switch a node off at weight 1 each gave -1, which rule 1 would show.
6. **The mask of a controller's only layer** holds back muscles but not the body pose. #265 took this for a rule about first layers;
   with a second layer in the controller, even one without states, the mask holds both back. The exporter writes it into the mask:
   it adds the Root part to the layer's own mask, still within the descriptor's. Not for Gesture and FX, whose first mask VRChat
   applies to the whole playable layer. The runtime keeps to the masks it gets, so exports made before are unchanged.

## Known differences from the recordings

- A reference pose taken from another clip: the exporter lists it as lost, and the clip's first frame counts.
- Additive rotations in trees whose weights do not sum to 1, and in fades to a motion without that rotation, where Unity keeps the
  whole turn until the fade ends.
- A clip without any curve in an additive layer: Unity shares its weight among the other clips of the tree, and with Write
  Defaults off adds the layers below once more.
- A Write Defaults off layer at a weight up to 0.5 resets materials it does not animate, also above a layer that holds
  already; there ours keeps them.
- Unity plays a direct tree slower when its weights sum to more than 1 (its length is the weighted sum). Ours divides by the sum.

## Consequences

- Toggles with a fade show both parts during the fade.
- Avatars need a new export for a reference pose or a masked only layer; everything else reaches existing exports.
