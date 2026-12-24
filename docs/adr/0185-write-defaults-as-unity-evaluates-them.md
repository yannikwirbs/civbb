# 0185: Write Defaults as Unity evaluates them: controllers on their own, layers that hold, freeze and pass through

Status: accepted
Date: 2026-12-24

Supersedes ADR 0010 (rules 1 and 2, "all playable layers together"), ADR 0065 point 2, ADR 0184's rule for holding layers
(its results stay) and ADR 0028 point 4's Write Defaults.

## Context

Our frames started from the last pose as soon as any state of the avatar had Write Defaults off, and states without a motion
held for ever. Recordings of plain Unity 6000.3 (#263; about 2,100 small controllers, `Goldens.Record`) show another
mechanism. They play each controller in an `AnimationLayerMixerPlayable`, as VRChat's playable layers and our parity
references are; one controller without a mixer differs only in fades out of motionless Write Defaults off states.

## Decision

One rule set reproduces the recordings:

1. **Each layer group evaluates on its own**, from the defaults, every frame. Then the groups are stacked in the order of their
   first layers: a group replaces the slots its layers wrote, by the group's weight.
2. **What a state gives a slot its motion does not animate:**

   | State | gives |
   | --- | --- |
   | motion, Write Defaults on | the default |
   | motion, Write Defaults off | what the layers below in its group wrote, else the group's last value ("holds") |
   | no motion, Write Defaults on | what the layers below give (default if nothing) |
   | no motion, Write Defaults off | what its own layer wrote last ("freezes"), nothing if it wrote nothing |

3. **A layer writes** the slots a playing state animates; while a Write Defaults off motion plays, every other slot too; while a
   state freezes, what it froze. It blends into its group by its weight and within its mask. So a held value fades with
   the layer's weight, and a cross-fade between Write Defaults off and on pulls every slot of the group towards its default.
4. **In the first layer of a group** a motionless Write Defaults on state leaves the other state of a fade alone, and in the
   update a transition ends the state left still counts: such a toggle resets one frame late.
5. **An interrupted fade** goes on from what the layer wrote last.
6. **No transition starts in the update a fade ends**, and an exit time above 1 reached in it is missed.
7. **Animated entries** belong to the groups whose clips write them: those write them every frame, at rest when no layer does, so
   nothing else can set them. Only the group's first layer holds one.
8. **Muscles and the body pose** are never held (ADR 0056): against a motion without them they fade to the default, not to the
   layer below. A motionless Write Defaults on state passes the layer below through.

Rule 1 has a harsh side: a Write Defaults off motion in FX overwrites what Gesture or Action animate, with FX's own last value,
unless FX is masked. We follow it, as the parity references are rendered this way and avatars are built against it.

**Toggles collapse** (ADR 0028) only with toggles of the same Write Defaults, and never when they animate muscles. With it off, a
layer `Hold` with an empty clip before `Toggles` holds what they held, so three toggles are the least worth collapsing, and
additive layers no longer prevent it.

## Known differences from the recordings

- A motionless Write Defaults off state that wrote nothing yet sets all muscles to 0 in the small recordings. In the parity
  references it does not: Yumeka's FX starts with one, without a mask, and it stands. We write nothing.
- A layer that animates one muscle writes the whole human pose in Unity, the rest at 0; ours writes the muscles it animates.
- Fades interrupted on their way from or to a motionless Write Defaults on state, and an entry set by hand in the middle of a
  fade to a freezing state.

## Consequences

- Avatars that rely on a motionless Write Defaults on state to reset a toggle work.
- A layer that freezes, or that holds first in its group, costs a pass over all slots of the avatar, others only their own.
- A viewer who joins late still doesn't know what others hold (ADR 0010's last consequence stands).
