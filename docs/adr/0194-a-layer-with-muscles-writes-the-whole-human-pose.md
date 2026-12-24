# 0194: A layer with muscles writes the whole human pose

Status: accepted
Date: 2026-12-24

Supersedes ADR 0185's rule 8 for layers whose motions have muscles, and the first two of its "Known differences". The rest of
ADR 0185 stands, as does ADR 0056 (Write Defaults off never holds muscles).

## Context

Two differences were left open by #263: a layer with one muscle curve writes every muscle in Unity, and a motionless Write
Defaults off state that wrote nothing yet sets all muscles to 0 in small recordings, but not in the parity references. #264
recorded 844 small controllers (`Goldens.Record`, Unity 6000.3; 500 of them also in 2022.3, the references' version, with equal
results).

## Decision

1. **While an override layer plays a clip with a muscle curve at a weight above 0, it writes the whole human pose** its mask
   passes: every muscle and the body pose, those without a curve at their default. In a cross-fade one such side is enough; the
   other gives the default if it has a motion, or what lies below if it is motionless with Write Defaults on. Write
   Defaults make no other difference. The layer's weight blends the whole pose. Once no such clip plays any more the layer below
   shows again. A state that freezes keeps the whole pose.
2. **An additive layer** adds only the muscles its clips have.
3. **The body pose** without a curve is the rest pose's, not Unity's 0, which would sink the avatar into the floor (ADR 0063).
4. **Motionless Write Defaults off states that wrote no muscles still write none**, unlike in Unity. See below.

What costs time is per layer: the slots to fill are listed when the controller is compiled, and the list is empty for layers
without muscles.

## Why the references stand although small recordings do not

The hypothesis that a controller without a muscle clip writes no muscles is wrong: the state sets all muscles to 0 whatever else
its controller has, also with nothing, also when it only follows a clip without muscles. The references' layers have no such
state. They have **no state at all**: the exporter writes a layer without states as one motionless state named `(empty)` with
Write Defaults off. Ten of the eleven exports with an animator have such a layer. Recorded, a layer without states
writes nothing and equals a motionless state with Write Defaults *on* in all 43 set-ups tried.

Unity's rule is not modelled now, because

- existing exports would collapse to muscle zero until they are made again with an exporter that writes `(empty)` with Write
  Defaults on;
- VRChat's documentation (creators.vrchat.com, Playable Layers) says that an FX layer whose first mask is empty gets a default mask that disables
  all muscles. Neither the exporter nor the parity references apply it, so the rule would flatten avatars that stand in VRChat;
- no avatar of the corpus has a state it would change at rest.

It should follow together with that default mask.

## Known differences from the recordings

- Point 4.
- In Unity a whole controller replaces the human pose of those below as soon as one of its layers writes muscles, also where
  its layers' masks do not pass them and also if that layer is additive. We keep to the masks: the exporter merges the mask of the
  whole playable layer into them, so the two cannot be told apart.
- A clip with body pose curves but no muscle curve is no human motion for Unity and writes nothing; ours writes the body pose.
- Fades interrupted on their way from or to a motionless Write Defaults on state (ADR 0185), and the end of an interrupted fade
  from muscles to a Write Defaults off motion without any: Unity keeps muscles at 0 there, ours shows the layer below.

## Consequences

- Jaw, eyes and fingers that an upper layer's clip leaves out go to 0 instead of showing the lower layer's. In the corpus that
  is Inuinu's FX.
- The automatic eyes and the voice's mouth go on: they give way to values away from the default, not to written ones.
