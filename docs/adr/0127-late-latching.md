# 0127: Late latching: the eyes located after the swapchain wait, before recording; the head's latency measured

Status: accepted
Date: 2026-11-28

## Context

#167: design doc §5 step 10 has the submit thread re-read the head pose at the last moment to cut motion-to-photon
latency. Since ADR 0123 the render thread locates the eyes (`Frames::views`) for the frame's predicted display time
after the simulation stepped it, and ADR 0124's head pose, sampled on the simulation thread right after
`xrWaitFrame`, poses only the avatar (IK, the VR player). Two things were left: the render thread located the eyes
before `Frames::acquire`, whose `xrWaitSwapchainImage` can block while the compositor holds the image, and nothing
proved or measured the re-read. Later still is possible: record with the view matrices in a buffer and write them
just before `vkQueueSubmit` (what "late latching" means in some engines), with culling done for the earlier pose
plus a margin.

## Decision

1. **The eyes are located after the swapchain image is acquired and waited for, right before culling and
   recording.** Frames the runtime does not want rendered are begun and ended without acquiring; a frame whose eyes
   cannot be located (tracking lost) releases the unwritten image and ends with no layers.
2. **The projection layer carries the poses drawn with**, the same `located` views, so the compositor's
   reprojection corrects from exactly the pose the frame shows. The simulation's head pose never reaches the
   camera: the stage (`Camera::stage`) is the simulation's, only the head within the play space is re-read.
3. **No patching of view matrices after recording.** Recording both eyes takes the render thread's time from the
   re-read to the submit (measured below); the compositor's reprojection covers what moves in that time. Revisit if
   the located-to-submit time grows past a few milliseconds (many avatars) or a headset check shows judder.
4. **A seam to prove it**: `Headset` draws through a `Swapchain` trait (begin, views, acquire, release, end),
   implemented by `civbb_xr::Frames` and by a fake in tests. Each frame handed to the render thread carries when
   the simulation thread sampled its head (`render_thread::Pace`); the headset reports, per shown frame, the time from
   that sample to `xrEndFrame` (the latency without the re-read) and from its own location of the eyes to
   `xrEndFrame` (with it). `view --xr` prints their means; `Summary::latency_ms` holds them.

## Consequences

- Test `xr::tests::the_eyes_are_located_again_before_drawing`: one snapshot drawn twice by the headset, the fake's
  head moved 10 cm between the two; the avatar moves by `focal * shift / distance` in both layers and the moved
  poses are submitted.
- The ignored `xr::tests::late_latching_latency` measures both latencies through the viewer's two threads with the
  runtime's calls faked and frames paced at 90 Hz (release build; numbers in `docs/ai/STATE.md`). On a headset the
  acquire wait adds to the sampled-to-submit time but no longer to the located-to-submit time; #174's run prints
  the real ones.
- Controllers are not re-read: hands drawn by the avatar keep the simulation's poses (a pointer or held object drawn
  from the aim pose would want the same re-read; with #170's world-space menu).
