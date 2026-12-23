# Architecture decision records

One file per decision, `NNNN-title.md`, from `0000-template.md`. Accepted ADRs are not edited; a later ADR supersedes
them in whole or in part. Read an ADR together with the ones that supersede parts of it:

- 0035 supersedes the codec, mip and gutter parts of 0029.
- 0036: the rig bounds of 0033.
- 0044: the session-state and orientation bullets of 0005.
- 0046: the capture frame and rebaking of 0040.
- 0047 refines 0017's shapes and proximity.
- 0049 supersedes 0015 and the solver points of 0016.
- 0055: the frame count of 0033.
- 0062: the HDR conversion and reference time of 0052.
- 0065: 0010's WD-on empty states and 0028's `Start` state.
- 0066: the interruption points of 0008.
- 0067: the material default of 0025.
- 0068: the version 1.0 gravity of 0049.
- 0070: the collider velocity of 0049.
- 0072 corrects 0064's thumb account.
- 0074: the partial output step and in-frame interpolation of 0049.
- 0077 defers 0023 point 7's GPU culling to Phase 2 (#59).
- 0085: points 1 and 5 of 0041.
- 0092: the session start, end and handover parts of 0044.
- 0099: the constant curves of 0089 point 3 (unanimated vector components are baked) and 0025's flat name table.
- 0101: the node-level placement of 0086 point 4 (components stay root lists).
- 0102: point 2 of 0085 (fork on divergence) for shape-only changes: dialect 1 is rewritten as JSON.
- 0103 supersedes 0003 and the `jobs` part of 0020 point 1 (bevy_tasks pools instead of rayon, with a fallback).
- 0105: point 3 of 0103 for island and extract jobs (an own fork-join pool, no ComputeTaskPool or rayon fallback).
- 0109: 0108's consequence that an empty Gesture group shows no hand gestures (a default Gesture layer per hand).
- 0112: point 2 of 0111's spine solver (FABRIK instead of distributed CCD).
- 0118: the last sentence of 0110 point 2 (the capsule's height follows the posture).
- 0123: point 4 of 0122 (no per-eye swapchains; the depth swapchain is #175, not #163).
- 0125: point 3 of 0124 (the play space moves relative to the avatar: room scale and the body turning after the head).
- 0129: point 5 of 0126 (tracked hands write the finger muscles over the Gesture layer).
- 0135: the last sentence of 0130 point 4 (the Vive wand's left menu button opens the menu on a short press).
- 0139: point 3 of 0138 (pose updates are re-encoded per receiver, not relayed as received) and the "local only" of tracked fingers in 0129.
- 0143: for Touch, the `calibrate` binding of 0124 (left menu button) and "the left Y on Touch" of 0130 point 4 (Y is shared, as 0135).
- 0144: point 5 of 0124, the head, hands and ratio of 0113 point 2, the calibration's ratio in 0125 points 1, 2 and 5, and 0129 point 5 (head and hands need no calibration; the user's height is a setting or estimate).
- 0150: the phases 0004 gives LOD switching (#63), lights and shadows (#62) and the build-time tools of #97.
- 0152 supersedes point 4 of 0087 once others than invited testers publish (the hub migrates packages).
- 0153: the Phase 2 and 3 contents of 0004 (two spikes first, two script languages) and the language order of D2 (0001).
- 0156: the acknowledgement of every pose in point 5 of 0139 (the node acknowledges the newest per tick).
- 0157: the connection cap of 0149 point 3 (the node's player limit plus 64).
- 0155 supersedes 0154 and ends the SDK recordings of 0046, 0047, 0049 and 0068 (existing tests stay).
- 0148: the pose datagram sizes in the consequences of 0139 (4 bytes more for the sample time) and, for version 1 only, the version rule of 0137 point 6 (version 1 changed in place before any release).
- 0160: "No subagent definitions for now" in 0092 (sprints with parallel workers).
- 0163: rebuilding the scene (point 4 of 0104) and the per-package free lists of its point 3.
- 0167: the last sentence of 0141 point 3 for players without a pose yet (they are shown from their first pose on).
- 0164: the removal of a sprint worktree after its merge in 0160 (kept and seeded instead).
- 0159: speaking as an input of 0156's rates, and 0156's order of senders within a tick (it rotates).
