# Lessons: animation and dynamics

Read before working on `civbb-anim`, `civbb-dynamics`, constraints, muscles or their tests. Add a line whenever something costs more than one attempt.

- serde_json `Number` equality is type-sensitive: integer `0` != float `0.0`. Compare JSON numbers via `as_f64()`.
- Unity muscle space is not "angle-axis swing then twist": it is half-angle tangents (`zyroll`). Check reconstructions found online against recordings before trusting them.
- Comparing rotations by `acos(|dot|)` in f32 is noisy near 0 (0.05 degrees); compare components with a sign flip instead.
- Discrete collision tunnels when a particle moves further than a collider per step; test contacts with gentle forces, and remember single-pass collide-then-length can settle through a surface (iterate them).
- To identify an unknown blend in recordings, fit the output as a linear combination of the inputs (least squares, all sign choices): a near-zero residual proves linearity and gives the effective weights (how Unity's sequential nlerp of constraint sources showed up).
- Boundary tests in f32: `0.15 + 0.05` is not exactly `0.2`. Test "touching counts" with binary-exact values (0.25 + 0.25 at 0.5) and keep other cases clear of the boundary.
- Corpus toggles have Write Defaults off: a value a clip once wrote persists after switching state. Tests that
  compare islands must start from a toggle that defaults off (`parameters` with `default == 0.0`).
- Measure a compile-time optimisation in our runtime before shipping it: collapsing toggle layers into a blend tree
  (a big win in Unity) made our animator 4x slower until blend tree weights stopped allocating. Time it with a
  throwaway release test (`Instance::update` in a loop) and delete the test afterwards.
- `serde_json` writes non-finite floats as `null` and refuses `null` for an `f32`: Unity's step tangents (infinity)
  need `Key`'s `null`-as-infinity reader (ADR 0041). Other format floats must be finite.
- Fitting the SDK's PhysBones (#75): a throwaway numpy model of the chain in Unity space against
  `vrc_physbones.json` (max bone distance over all frames per case) finds the model fast; try one force at a time
  on the cases that isolate it (`pull_high` has no spring or gravity). The SDK takes two steps on a chain's first
  frame (built in edit mode, the first was even at an unpinned frame time: build cases in play mode).
- To identify a step's force terms when the parent is pinned (bone 1), regress the pre-length-step point on candidate
  vectors with the condition `cross(P - parent, recorded direction) = 0` (linear in the coefficients): it gave
  stiffness as "carried with the parent" (residual 2e-6) at once. It is degenerate near equilibrium; use frames
  with motion (sway).
- Teacher forcing (one model step from the recorded previous frame, spring 0 cases) isolates a contact rule: the
  chord a bone moves equals the collider depth at its closest point, so the SDK pushes the end by that depth.
- Python `from a import x` followed by `from b import *` silently replaces `x` with `b.x`: a scratch model ran a
  different driver for an hour. Keep one driver in one module.
- Frame-rate questions: record the same cases at other frame times (`-civbbDt`). 30 Hz equal to every second 60 Hz
  frame bit for bit proved fixed 1/60 s steps; compare with exact equality, not tolerances.
- VRChat's engine sets built-ins every frame: a runtime that leaves them at the creator's defaults starts
  `Grounded` at 0 and plays the falling states (`Builtin::at_rest`, ADR 0055).
- Hand-derived animator rules (#54) have been wrong twice against Unity probes (ADR 0056: Write Defaults off on
  muscles, exit times on non-looping and empty states). Probe a rule before relying on it for parity.
- Compare collider and bone radii in world space before blaming a rule: HAOLAN's inside capsule sits under a node
  scaled 100 inside the 0.01 armature (0.3 m) while its chains' bones are 0.0126 m; the issue's "bone radius above
  the capsule's" guess was 25x off. A Python walk of the GLB's node scales answers it in one call.
- Cases inserted mid-list in `VrcPhysBones.cs` move later cases on the grid: bounds within a few µm of their limit
  can trip on float noise after a re-record (`simplified_p10_s100` 0.0007 to 0.000702).
- Every PhysBone length or radius in the SDK is in some node's units: check which scale each field takes (record a
  case with only that node scaled) before trusting a replay that passes. HAOLAN's 1.26 bone radius was used as
  metres under a 0.01 armature, which put every tip on the far side of its inside capsule; the `scaled` case had
  scaled chain and collider together, which hid it.
- Before fitting a Unity quantity freely, search its internals by reflection for the table it uses (a probe listing
  members named `*Mass*` found `HumanTrait.GetBoneDefaultHierarchyMass`): free least-squares weights over rigidly
  linked bones are degenerate (hips, spine and upper legs fitted -224, 75, 75) and do not generalise. Then fit the
  structure (where each mass sits, which points span a frame) against cases that move one muscle group at a time.
- A rotation blend whose axis is right but whose angle grows faster than linear in the weight is Unity's
  `normalize(w * q.xyz, q.w)` (loop pose, ADR 0063), not slerp or nlerp: compare `2 atan(w tan(a/2))`.
- Before modelling a missing-bone case, check which bones the corpus actually lacks (13 exports: UpperChest in 9,
  toes in 4, never neck or shoulders) and record exactly those skeletons.
- Community Write Defaults rules are about empty *clips*: a WD-on state with no motion at all writes nothing in
  Unity (2022.3 and 6000.3, ADR 0065). Record a rule in `Goldens.cs` (a JSON case, 5 s run) before building on it.
- Interruption cases: ordered interruption hides any source transition listed after the running one, and an unordered
  running transition whose condition still holds restarts itself every frame (recorded, ADR 0066). Clear its
  parameter once the fade starts when a case or test wants the fade to progress.
- Changing when the first update advances shifts every frame-counting test by one frame: count from the recorded
  time, not from "enter" frames, and rerun `collapse.rs` (the collapsed toggle layer mirrors first-frame semantics).
- Fitting a PhysBone rule from positions alone is ill-conditioned (one direction per bone per frame, and any term along
  the bone keeps the equilibrium): #83 spent an hour on that. The SDK's per-bone state is readable by reflection
  (`PhysBoneManager.Inst.boneBuffer.bones`: `endPoint`, `prevEndPoint`, `prevVector`, `prevVelocity`; field names from
  an `ApiProbe` run): log it per frame from a scratch copy of `VrcPhysBones.cs` and regress the step against the
  observed displacement. `prevVelocity` is the pre-length displacement in simplified integration, the post-length
  one in advanced.
- A rule that fits bone 1 (pinned parent) exactly but drifts on deeper bones usually reads a parent quantity at the
  wrong time: tabulate the needed value next to every bone's per-step change (falloff's cosine was off by exactly the
  parent's turn in that step, ADR 0068).
- Fitting how an engine combines two vectors (#84): for each candidate pair (normalised or raw, from which parent,
  before or after limits/colliders), solve per sample for the one blend parameter that pair would need. The right pair
  gives the same parameter on every frame and bone; near misses drift with the motion (a parameter falling as
  `|P - parent|` grew showed the "from" vector was raw, not normalised). A free linear regression over the same
  vectors stayed ill-conditioned for an hour.
- Frame-rate behaviour depends on the engine's own float bookkeeping: the SDK skips a step when its f32 time sum lands
  at 0.99999976 of one. Compare the step count per frame with its recorded `executions` before fitting outputs; a
  `+1e-6` tolerance looked harmless and moved the falloff state on 90 of 135 frames.
- "Last" in an SDK rule can mean last shown, not last stepped: at 60 Hz the two coincide, so 60 Hz fits cannot tell
  them apart. Check rules against a 90 Hz recording (`PbState.cs -civbbDt 0.0111111114`).
- PhysBone limit rotations compose as `qz qy qx` (X first), not in Unity's Euler order; recordings that rotate
  about one axis cannot tell the orders apart. Record a rule with every input non-zero (#108: all three angles).
- Finding why a PhysBone chain rests elsewhere than in Unity (#108): dump bone world positions on both sides
  (`Reference.Render -civbbBones`, and a scratch crate stepping an `Island`), render Unity once with the PhysBones
  disabled (the animated pose: ours matched it exactly), then override one PhysBone field on every chain per run
  until the offset goes. Radius 0 removed Yumeka's skirt flare: `allowCollision` chains collide with the avatar's
  own hand colliders in play mode (#92), although the chain lists no colliders.
- `VrcPhysBones.cs` cases take `boneAxis` and `rootRotation` settings (not PhysBone fields) for chains that hang
  like a real avatar's; append new cases at the end of the list.
- Unit conversions of material curves couple components: Unity's V offset is measured from the bottom, so the stored
  offset is `1 - v_scale - v_offset`. Zeroing (baking) a V scale must add the old scale to the stored offset, or the
  `material_first_default` golden reads 1.2 for 0.2. And a slot's default is a Write Defaults value: a value Unity
  holds where no clip writes cannot become a constant curve; bake it into the material (ADR 0099).
- Muscle signs are not what the names suggest: on our rig (Unity's frames) arm and spine front-back are positive
  backwards, so a generated walk first swung the arms with the legs (#143). Before writing poses, probe each muscle:
  `Rig::rotations` on the lean corpus skeleton with `frames::derive`, `world_poses`, print a child bone's position
  (a bone's own position does not move with its rotation). Corpus clips give the absolute scale (standing legs 0.6).
- Test IK with goals taken from a scripted pose of the same skeleton (always reachable, and every bone has a known
  answer). It showed that distributed CCD stalls on goals nearly in line with a straight chain (7 mm short after 16
  passes) and that FABRIK from a straight rest chain needs ~40 passes near full extension; 3-point tests missed both
  because the hips absorbed the remainder.
- "The animator wrote this slot" (`Instance::written`) is no sign that an animation wants the value: with Write Defaults on,
  every state writes every bound slot at rest. Compare with the rest value instead (ADR 0168).
- A test that a source switches something off must remove the other sources: the eye-tracking test's avatar also had an
  `EyeTrackingActive` entry, which could hide a missing `track_eyes` (#178).
- Record several frames after a change: ADR 0065's rule for motionless states came from a case that ended one frame after it, and Unity
  resets the value one frame later (#263). Give hidden state time to show.
- Write a probe grid, not a case: `scratch/write-defaults/probe3.py` generates 540 controllers from a few factors, `Goldens.Record`
  plays them in 8 s, and grouping equal outcomes shows the rule at once. Single hand-made cases suggested three wrong rules
  for additive layers (#252).
- Put independent questions about one rule on layers with a node each in one case, except where layers interact: Write Defaults
  and additive layers do, so each such case needs its own controller (#252).
- Small recordings and the parity references can disagree (#263: a motionless state zeroes all muscles in the one, not in the other).
  Look at a reference image of a real avatar that has the set-up before modelling a harsh rule.
- To fit a model to many recordings, write the recorded values into the cases as expectations and run them all through
  `golden.rs` in a temporary test that catches panics and lists mismatches: 2,144 cases take 0.4 s, and grouping the names shows
  which rule is missing (#263). Such recordings belong in a mixer, as playable layers are; `Goldens.cs` always uses one now.
- `Pose` with scale -1 is a point inversion, not a mirror: a chain along the mirrored axis looks right and one across it is upside
  down. Test mirrors by comparing the whole motion with the unmirrored part's, written three ways: (-1,1,1), (1,-1,1) with a half
  turn about Z, (-1,-1,-1) with a half turn about X. A test below an uneven scale needs the scaled node turned as well: with the
  scale's axes along gravity the old solver passed (#254).
- When recordings and a real avatar disagree, look at the avatar's `.controller` file, not only at our export: the exporter writes a
  layer without states as a state `(empty)`, which sent #263 and #264 after a rule that was never at work.
- Probe recordings (#265): give nodes a rest value and clips a first frame other than 0, else "adds the value", "the difference from rest"
  and "from the first frame" look the same. A Unity position curve on one axis writes the other two as 0: put probe clips on different
  axes on different nodes. Record body poses over a turned body; over an identity rotation the position seems to add plainly.
- VRChat's documentation has a rule per path: mismatched types round like `Mathf.Round`, a parameter driver's Copy rounds down. Read
  both *Animator Parameters* and *State Behaviors*. `curl` on creators.vrchat.com gets a 403; WebFetch works, and State Behaviors is
  also raw in GitHub `vrchat-community/creator-docs`.
- A bound animator target may have no reader at runtime (`RendererEnabled` had none, #256): test the effect, not the binding.
- A cubic between two keys follows an sRGB-encoded curve badly once it is made linear: a smooth 0 to 1 is off by 0.29 in the middle.
  Keep the encoding and scale the keys, or add three keys between two (#239).
- Vary the number of layers and controllers in a Unity probe: a controller with one layer takes another path, which #265 took for a rule
  about first layers (#272).
- A clip without curves behaves specially in an additive layer: for "another motion" use a clip with a curve on something else. In
  `scratch/265/lib.py` a clip named "0" means no motion.
- Random controllers against Unity found rules that hand-made cases missed. The generator is `scratch/278/gen.py` in the worktree `slot-a`; compare
  with `CIVBB_MACHINES=<path without extension>` and the ignored test `a_recording_of_machines` (#278).
- A transition of a state to itself with duration 0 cannot be seen in a recording: give it a duration (#278).
- `unity-dialect-1.gltf` as a base for playing a state: remove `X_dynamics` and `X_contacts` (they write `Toggle` every step), and set the
  copied transitions' `interruption` to `None` (an unordered `Source` restarts the fade in every frame its conditions hold) (#293).
- A rule that compares two animated values must not decide by their current values: they can meet for one frame and stay together. Decide by
  something no curve changes (#293).
- The body rotation of a humanoid clip is the hips-to-shoulders axis: bending the spine at a fixed body rotation swings hips and legs instead of the torso. A pose
  that leans needs the body's pitch (#151).
- `civbb_corpus::gltf::to_glb` writes no `CIVBB_*` extensions, `to_source_glb` does; `civbb_corpus::lean()` has no chains (#92).
- "Looks the same in Unity's old and new images" is a claim to count, not to see: a pixel difference per state showed at once where PhysBones had run (#107).
  Then remove the suspected chains from the GLB's `X_dynamics` and score that too: it tells a wrong pose from a wrong chain.
- The generated `lean` avatar has no muscle frames, so no sit pose: derive the frames and call `defaults::apply` in tests that need one (#156).
- An exit time up to and including 1 is asked every cycle, one above 1 only once: if it is reached during the fade into the state, the state is never left (recorded, ADR 0318).
- "Skinned to a human bone" isn't "body": tails are often skinned to Hips or Chest (Blackbird lies 15 cm up on its tail, #406). Look at a side view of the vertices before explaining a height (#370).
- Validated numbers from a package are finite, not sane: after multiplying them (weights of 1e30, inverse binds near 3e38) check the result again before it goes into a clip (#370).
- A clip filled at run time (`defaults::apply`) has muscles the importer never saw, so rules by a clip's content must run again after it (#405).
