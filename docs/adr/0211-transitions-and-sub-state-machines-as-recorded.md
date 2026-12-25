# 0211: Transitions and sub-state machines as recorded in Unity

Status: accepted
Date: 2026-12-25

Supersedes for any-state and entry transitions ADR 0008's list and ADR 0066's "source `None` lets nothing but any-state
transitions in" and "any-state transitions keep ADR 0008's rule", ADR 0085's "flattened" for sub-state machines, and ADR 0198's "Not
here: playing sub-state machines by their own rules".

## Context

The exporter flattened sub-state machines and listed what that lost (#278). About 2,300 controllers, most of them random, were
recorded in plain Unity 6000.3 (`tools/unity-truth/Assets/Editor/Machines.cs`), and about 1,200 of them again in 2022.3, which
VRChat uses, with the same result. They showed that some of our rules for layers without sub-state machines were wrong too: those
ADR 0008 had taken from the manual and a blog post, and nobody had recorded.

## Decision

**All layers:**

1. A layer starts in its default state. Only an exit asks the entry transitions, by an `Animator` or a playable alike.
2. A cross-fade whose interruption source is `None` is interrupted by nothing, any-state transitions included. With another
   source, any-state transitions are asked first. The source's and destination's follow.
3. An any-state transition is treated like the others: ordered, it shuts out itself and those after it; unordered, it restarts
   while its conditions hold. An ordered `DestinationThenSource` transition that belongs to an earlier destination leaves the source out.
4. After an interruption, the source's transitions are still those of the state left first, whoever fired. Its time stands
   still, so exit times on it are not reached, nor those of any-state transitions.
5. "Can transition to self" also counts for a state's own transition to itself. It is not asked during a cross-fade.
6. In the update that would end a cross-fade it can still be interrupted.
7. A destination's exit times are met one update late, and the time it starts at counts.
8. What is left of a frame after an exit time counts for any-state transitions and interruptions as well. If the last transition
   asked during a fade reached its exit time but not its conditions, the running fade gets that time. That looks like an
   oversight in Unity, but avatars show it.
9. All conditions on the way are tested before their triggers are consumed, so an exit and the entry after it can use the same one.
10. Unity ignores any-state transitions to the exit. Solo on a muted transition still silences the others. The exporter does the same.

**Sub-state machines:**

1. Entering one takes its first entry transition whose conditions hold, else its default state. This repeats for machines in it.
2. Leaving one takes the first transition from it, in its parent, whose conditions hold; from there on, into states, other
   machines or the parent's exit. If none holds, the *layer's* default state is entered; if there are none at all, the parent's.
3. A machine without any state leads to the layer's default state.
4. All of it is one transition: it has the first one's exit time, duration and interruption, and the state is found when it fires.
5. An any-state transition into a machine may lead to the current state, whatever "can transition to self" says.
6. Unity ignores any-state transitions of sub-state machines, and Mute and Solo on the transitions from a machine.
7. The behaviours of a machine run for every state in it: the layer's first, inwards, then the state's own.

**The format gets junctions** (`StateMachine::junctions`): a list of branches with conditions, and a default state. A transition can
lead to one instead of a state. The exporter writes one for each entry and exit that is used, and copies behaviours to the states.
A junction leads only to earlier ones, so every way ends, and a layer follows at most one way per update: the cost is bounded by
the caps on transitions, which count branches and junctions.

Not chosen: plain transitions, one per way through, with the conditions of all steps. They are exact except where a transition is
interrupted: an ordered one shuts out those after it, but would now be shut out by, or let in, its own siblings. Their number is also
the product of the branches. Machines in the format would say the same as junctions with more kinds of things.

The field is left out when empty, so other packages are the same bytes, and `FORMAT_VERSION` stays (as in ADR 0205). An older client
refuses a package that has junctions.

## Known differences

- A way through sub-state machines that leads back to itself: Unity hangs. The exporter leaves out the branch that closes the circle
  and lists it.
- `If not` on a trigger, which Unity's window does not offer: never true in Unity, true without the trigger in ours.
- A behaviour's `OnStateMachineEnter` and `OnStateMachineExit`: ours run when a state is entered (or left, for audio), as VRChat documents them.

## Consequences

- Avatars change without a new export: any-state transitions wait for a running fade to end, and layers start in their default
  state. Sub-state machines need a new export.
- Our own gesture layers (ADR 0108) change gestures with any-state transitions, so a gesture made within the 0.1 s fade of
  the last one waits for its end.
- `tests/unity/transitions.txt` and `machines.txt` hold the hand-made cases and 100 random ones. New cases are cheap to add: a few lines
  of text, and Unity plays hundreds in half a minute.
