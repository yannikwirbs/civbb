# 0197: An additive layer group adds its values as they are

Status: accepted
Date: 2026-12-24

Changes ADR 0185's rule 1 (how groups are stacked) for additive groups.

## Context

VRChat always adds its Additive playable layer to Base. Our groups had no blending, so a custom Additive controller replaced what
Base wrote (#265). No avatar of the corpus has one. Unity 6000.3 was recorded with the controller as an additive input of an
`AnimationLayerMixerPlayable`, as the parity references play it: about 1,000 small controllers (`Goldens.Record`).

## Decision

1. `LayerGroup` gets an optional `blending`, left out when it is `override`. Packages without an additive group are the same bytes as
   before, so `FORMAT_VERSION` stays; an older client refuses a package that has one, as an unknown field.
2. The importer marks the group named `Additive` if it has layers (every export of a VRChat avatar lists the group). The Unity
   dialect gives the groups VRChat's names, so existing exports need no change and the exporter writes nothing new.
3. An additive group evaluates like any other (ADR 0185: Write Defaults, fades, masks, whole human pose). What its layers wrote is
   then added to the groups below, times the group's weight:

   | Value | Sum |
   | --- | --- |
   | position, scale, blend shape, material field, muscle | `below + w * value` |
   | rotation | `below * normalize(w * xyz, w-component)` |
   | body position | `below + body rotation below * (w * value)` |
   | node or mesh switched on | on if either is; any value but 0 counts, at any weight |
   | material slot | replaced (Unity shows the additive one at 0.9 and not at 0.5; we switch above 0.5) |
   | entry | the group's own, as before |

**The values are added as they are**, not their difference from the rest pose, a clip's first frame or the reference pose in
its settings. Only layers that are additive themselves subtract the first frame. So a clip with muscles adds its muscles, and
a clip that moves a node adds the node's whole position. A Write Defaults off motion also adds the rest value of every slot it holds.

4. **The body pose** of an additive group starts from zero, not from the rest pose (ADR 0063): a layer with muscles writes the whole
   human pose (ADR 0194), and adding the rest pose's height would lift the avatar by it.

## Known differences from the recordings

- Those of ADR 0194: motionless Write Defaults off states and clips with a body pose but no muscle.
- With no body pose below, Unity adds to 0 and we add to the rest pose.
- Constraint fields are added as numbers; not recorded.

## Consequences

- Avatars with a custom Additive controller must be imported again to profit; all others are unchanged.
- Additive controllers that animate nodes look as odd as in Unity. VRChat's documentation wants humanoid bones only there.
