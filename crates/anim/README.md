# civbb-anim

The avatar animation runtime (design doc §7 "Animation"). Engine crate: depends only on `civbb-format` and
`civbb-core` (whose `math` it uses).

- `curve`: evaluates one curve of Hermite keys exactly as Unity's `AnimationCurve` does.
- `bind`: compile-time binding. Every animated property of an avatar gets a slot in one flat `f32` buffer with its
  default value; clips become lists of slot curves. No string paths at runtime (ADR 0007).
- `clip`: samples a bound clip into the slot buffer.
- `motion`: what a state plays: blend tree weights (1D, 2D simple directional, freeform cartesian and polar
  gradient bands, direct; ADR 0009), synced times and lengths.
- `machine`: per-layer Mecanim state machines (entry, any-state, exit, exit time, interruption, triggers; ADRs 0008, 0211).
- `action`: platform values at rest and state actions (entry operations, pose sources, layer and group weights,
  locomotion; ADRs 0011, 0085).
- `muscle`: Unity's 95 humanoid muscles and muscle space: muscle values to local bone rotations through each bone's
  muscle frame, and back (ADR 0014, verified against Unity recordings).
- `constraint`: position, rotation, scale, parent, aim and look-at constraints, ordered by dependency at load and
  applied in one pass (ADR 0018, verified against Unity recordings).
- `mix` and `controller`: a `Controller` (compiled, shared) and per-avatar `Instance`s that update parameters,
  layers and the pose, with `unwritten` rules `Rest`, `Hold` and mixed (ADR 0010); `Instance::write_nodes` writes the pose
  into node transforms and activity.
- `ik`: full-body IK (ADRs 0111, 0112): 3-, 6- and 10-point goals in avatar space and the desktop view pitch, met by
  a FABRIK spine, the hips and two-bone limbs on top of the animated pose, gated by the pose sources (tracking control).

Conformance: `tests/curve.rs` (key semantics), `tests/machine.rs` (state machine), `tests/blend.rs` (weights),
`tests/action.rs` (platform values and actions), `tests/ik.rs` (targets met, bone lengths kept), `tests/muscle.rs` and `tests/constraint.rs` (muscle space and
constraints against `tests/unity/*.json`, recorded by `tools/unity-truth`),
`tests/golden/*.json` run by `tests/golden.rs` (frame-by-frame cases citing their sources).

Input is an avatar that passed `civbb_format::validate`; indices are not re-checked.
