# 0183: Speeds, offsets, normalised durations and directional trees as recorded in Unity

Status: accepted
Date: 2026-12-24

Supersedes ADR 0008's "normalised durations ignore state speed" and ADR 0009's simple directional rule, lengths of nested
trees and "children share the state's time plus their cycle offsets" for children that are trees.

## Context

The review of 2026-12-23 (#252) found negative speeds playing forwards or standing still, and three rules that ADRs 0008 and
0009 marked as unverified. Six local avatars walk backwards, crouched or prone, with the forward clip at a negative time scale.
`tools/unity-truth` recorded them in Unity 6000.3 without the SDK: `speeds`, `exit_time_reversed`, `tree_time_scales`,
`normalised_durations` and `directional_2d` in `crates/anim/tests/golden`.

## Decision

Whatever Unity does, edge cases included:

1. **Sign of a speed.** Time runs forward at the speed's size and the clip is sampled at `1 - n`, after wrapping or clamping. A
   child's negative time scale does the same; the two cancel. Only a negative speed *parameter* runs time backwards: a clip
   that does not loop then stays at its start, and no exit time above 0 is reached. A negative exit time counts as 0.
2. **Cycle offsets** move looping clips only. A state's is kept in 0 to 1, a child's is not.
3. **Children that are trees** ignore their time scale and cycle offset. Time scale 0 counts as 0.01.
4. **Durations that are not fixed** advance with the normalised time of the state being left, frame by frame: with its speed and
   length of that moment, forwards or backwards, and not at all while it stands still. After an interruption the state left
   first still sets the pace. A duration of 0 is immediate.
5. **Simple directional trees**: the best aligned direction on each side of the point, barycentric with the centre. A direction
   the point lies on belongs to one side; with none on the other side the centre takes everything, and without a centre child
   its part is shared by all children. Between two opposite directions the sums are infinite: one side of the line gives the
   centre, the other nothing.

The review wanted weights that sum to 1 between opposite directions. Unity's do not, and avatars were tuned in Unity.

## Consequences

- Opposite directions alone (a strafe tree of left and right) play as badly here as in Unity; native content should use a 1D
  tree or a freeform one.
- Not recorded: the mirror flag of a child that is a tree, and an exit time of 0 under a negative speed parameter (Unity fires it
  at -1, ours does not).
