# `CIVBB_behaviour`

Root-level. The document's behaviour: a layered state machine (ADR 0085 point 4) and the clips it plays. Schema:
[`schema/CIVBB_behaviour.schema.json`](schema/CIVBB_behaviour.schema.json).

## Fields

- `animator` (optional; absent when nothing plays):
  - `groups`: layer groups, each weighted as a whole (`name`, initial `weight`, optional `blending`, by default
    `override`).
  - `layers`: in evaluation order. A layer has a `group`, a `weight`, `blending` (`override` or `additive`), an
    optional `mask` (body parts and/or nodes) and a `state_machine`: `states`, `default_state`, `entry_transitions`,
    `any_state_transitions` and optional `junctions`. Sub-state machines are flattened by the writer: their states are the
    layer's, and what a transition passes when it enters or leaves one is a junction. The layer starts in its default state; only
    `exit` runs the entry transitions.
  - A state plays an optional `motion` (`{"type": "clip", "clip": n}` or a blend tree: `simple_1d`,
    `simple_directional_2d`, `freeform_directional_2d`, `freeform_cartesian_2d` or `direct`, children nesting further
    motions), has `transitions`, optional speed, cycle offset, time and mirror parameters, `actions` run on entry and
    an `unwritten` rule: while a state with `hold` plays, what nothing in its group writes keeps its last value; `rest`
    returns it to its rest value. A state without a motion freezes what its layer wrote last (`hold`) or writes nothing
    (`rest`). Each group is evaluated on its own and then laid over the groups before it (ADR 0185).
  - A group with the `blending` `additive` adds what its layers wrote, times its weight, to the groups before it (ADR 0197): the
    values as they are, not their difference from the rest pose or a clip's start. Rotations are multiplied on the right, a
    body position moves along the axes of the body rotation below, a node or mesh is switched on by any value but 0
    and never off, and a material slot is replaced above weight 0.5.
  - A transition goes to `{"type": "state", "state": n}` in the same layer `{"type": "exit"}` (leave through the
    exit, then run the entry transitions) or `{"type": "junction", "junction": n}`, when all its `conditions` hold (an entry compared by `mode` with a
    `threshold`) and its exit time, if any, has passed; it blends over `duration` and may be interrupted per
    `interruption` (ADRs 0066, 0211).
  - A junction (ADR 0211) has `branches`, each a `dest` and `conditions`, and a `default_state`: when a transition to it fires, the
    first branch whose conditions hold is followed, else the default state entered. It is one transition all the way, also for
    interruption; triggers tested on the way are consumed after all of it.
  - Actions: `entries` (set, add, random or copy state entries, optionally only for the owner), `pose_source` (body
    parts from tracking or animation), `layer_weight` and `group_weight` (blend a weight to a goal over a duration),
    `locomotion` (enable or disable), `audio` (below).
  - An `audio` action changes a source of `CIVBB_audio` (ADR 0162). On entry it stops the source (`stop_on_enter`),
    applies its settings and plays the source after `delay` seconds (`play_on_enter`); on exit it stops
    (`stop_on_exit`) and plays it (`play_on_exit`). A state exits when the cross-fade out of it ends. Settings, each
    optional and skipped with `if_stopped` while the source plays: `clip` (one of `clips` by `order`: `random`,
    `random_no_repeat`, `cycle`, or `entry`, whose value is a position in `clips`; a value outside plays nothing),
    `volume` and `pitch` (random between `min` and `max`) and `looping`.
- `clips`: each with a `name`, `length` in seconds, optional root-motion settings and `curves`. A curve has a
  `target` and Hermite `keys` (`time`, `value`, `in_tangent`, `out_tangent`). A `null` tangent is infinite: the
  segment holds its value (a step). Targets and their units (ADRs 0089, 0099):
  - `node`: translation, rotation (quaternion component), Euler rotation, scale or activity of a node;
  - `mesh`: a morph target weight, visibility, a material field or a material slot of the mesh on a node;
  - `humanoid`: a muscle (`bone`, `axis`) or a body position and rotation component;
  - `entry`: a state entry;
  - `constraint`: a field of a constraint (weight, active, a source's weight, freeze);
  - `audio`: the `volume`, `pitch` or `enabled` flag of a `CIVBB_audio` source. An animated property takes the curve's
    value in every step, over what an audio action set.

## Rules

- Clip indices count the file's glTF animations first: clip `n` of a motion is glTF animation `n`, or
  `clips[n - animations]`.
- Every layer names an existing group; every state machine has a state and its `default_state` exists; a junction's
  branches lead to states and to junctions before it in the list, never to `exit`; transition destinations, condition, blend, direct, speed, cycle offset, time and mirror parameters, and driver entries
  resolve; drivers do not write platform values. Layer and group actions name existing layers and groups; audio
  actions an existing source and 1 to 256 existing clips, with volumes 0 to 1, pitches -3 to 3, `min` no more than
  `max` and delays 0 to 60 seconds. Mask
  nodes exist.
- Blend trees nest at most 16 deep.
- Clips: `length` is finite and 0 or more. Keys have finite times and values in strictly ascending time. A curve's
  target resolves (node, mesh carried by a node, morph target on that mesh, entry, constraint, audio source) and its component
  index fits the property (3 for translation, Euler rotation and scale, 4 for rotation, 3 muscle axes, 7 body
  components, a material field's components; `srgb` only on colour fields). Entry curves do not write platform values.
- Caps: 512 layers, 16,384 states, 65,536 transitions (branches and junctions included) and 4,096 audio actions over all layers, 16,384 clips,
  500,000 curves and
  10,000,000 keys over all clips.
