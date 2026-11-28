# 0128: Body trackers by role through XR_HTCX_vive_tracker_interaction

Status: accepted
Date: 2026-11-28

## Context

#168: design doc §17 tracking takes SteamVR-based trackers (Vive, Tundra, SlimeVR) through the runtime. ADR 0113 has
the `Trackers` resource, its roles and the calibration; ADR 0124 fills the head and hands from OpenXR. OpenXR core has
no body trackers. XR_HTCX_vive_tracker_interaction (SteamVR offers it for every tracker it drives, whatever the
hardware) gives each tracker the role the user assigned in the runtime (SteamVR's "Manage Trackers") as a top-level
path `/user/vive_tracker_htcx/role/<role>`; it can also enumerate trackers by serial and report connections, which
roles make unnecessary. XR_MNDX_xdev_space (Monado) and XR_FB_body_tracking (inferred bodies) are other sources.

## Decision

1. **The extension is enabled when the runtime offers it, never required** (`Xr::trackers`): a runtime without it
   runs with head and hands only.
2. **One pose action, one subaction path per role**, bound to `/interaction_profiles/htc/vive_tracker_htcx`'s
   `.../input/grip/pose`. The roles read are those with an ADR 0113 role: waist (Hips), chest, left and right foot,
   elbow and knee. Shoulders, wrists, ankles, camera and keyboard are not read. No `xrEnumerateViveTrackerPathsHTCX`
   and no connection events: a role without a tracker, or one losing tracking, locates invalid and is `None`.
3. **Trackers are devices like the controllers**: `Poses::trackers` in the session's space, mapped through
   `vr::from_play_space` into `Trackers::devices` by `vr_system` each frame. Calibration stays ADR 0113's (the user
   stands in the avatar's rest pose, the left hand's calibrate button), per package in memory (#155 persists).
4. **`TrackingType` follows the calibration** (`vr::tracking_type`): 6 with hips and both feet, 4 with hips, else 3;
   10 points is still 6, as in the legacy values. A tracker worn but not calibrated sets nothing until the next
   calibration.

## Consequences

- Test `tracking::body_trackers_from_the_headset_calibrate_then_reach_the_6_and_10_point_goals`: scripted tracker
  poses in `HeadsetPoses` calibrate, then the hips and feet bones reach their goals with 6 and 10 points.
- No owner check without trackers; SteamVR must have a role set for each tracker, or it reports none.
- Calibration asks for the avatar's rest pose, a T-pose for most avatars; standing in an A-pose instead leaves the
  hand offsets turned by the arm angle. Not handled until a headset check shows it matters.
- Other sources (SlimeVR over OSC, XR_MNDX_xdev_space, XR_FB_body_tracking) fill the same `Trackers::devices` later.
