# 0132: Face and eye tracking as VRCFaceTracking's Unified Expressions parameters

Status: accepted
Date: 2026-11-29

## Context

Design doc §7: face and eye tracking through OpenXR extensions, normalised to the Unified Expressions parameter set,
so face-tracking avatars work unchanged; OSC input from VRCFaceTracking too (Phase 2, §17). Such avatars read
VRCFaceTracking's (VRCFT) avatar parameters (`v2/JawOpen`, `v2/EyeLidLeft`, `v2/EyeX`, ...; docs.vrcft.io,
"Parameters" and "Unified Expressions"), often under a prefix (`FT/v2/JawOpen`) and often as binary bools to save
sync bits. #172 asks for XR_EXT_eye_gaze_interaction and for XR_FB_face_tracking2 and XR_HTC_facial_tracking where
offered. The `openxr` crate has the extensions' function tables but no wrappers for the face ones. No headset with
face or eye tracking is at hand.

## Decision

1. **Extensions.** `civbb_xr::Xr::new` enables XR_EXT_eye_gaze_interaction, XR_FB_face_tracking2 and
   XR_HTC_facial_tracking when offered. Eye gaze is one pose action on `/user/eyes_ext/input/gaze_ext/pose`,
   located into `Poses::gaze`. Face (`crates/xr/src/face.rs`): FB's tracker of the default 70-weight set with the
   visual source, else HTC's eye and lip trackers; a tracker whose creation fails is absent (no system-properties
   query). Each frame's weights go into `Poses::face` in the runtime's order (`Face::Fb`, `Face::Htc`); FB's eye
   look weights are dropped unless the runtime says they follow the eyes.
2. **Mapping.** The client (`civbb_client::face`) maps the weights to the 77 Unified Expressions shapes they can
   reach, by VRCFT's Meta and SRanipal compatibility tables (FB's `LID_TIGHTENER` as the squint, `UPPER_LID_RAISER`
   as the widening; one source weight may feed several shapes, sums clamped to 1). HTC's ape shape also opens the
   jaw; its two tongue steps average to `TongueOut`.
3. **Parameters.** Written each frame: every shape as `v2/<Shape>`; VRCFT's simplified parameters, defined here
   because its docs give descriptions, not formulas: sides and halves averaged, signed pairs as differences
   (`BrowExpression* = up - down`, `SmileSad* = smile - sad`, `CheekPuffSuck* = puff - suck`, `MouthX`, `JawX`,
   `TongueX/Y`), `EyeLid* = 0.75 (1 - closed) + 0.25 wide` (0 shut, 0.75 open, 1 wide); the gaze as `v2/EyeX/Y` and
   both eyes' `v2/Eye{Left,Right}X/Y` = the gaze direction's right and up components in the head's frame (the one
   gaze of XR_EXT_eye_gaze_interaction for both eyes); and the bools `EyeTrackingActive`, `LipTrackingActive`,
   `ExpressionTrackingActive`. While a source is lost its values hold and its bool is false.
4. **Binding.** A parameter goes to every external entry (ADR 0085's outside input) named exactly so or ending in
   `/` plus the name; and to binary bools `name1`, `name2`, `name4`.. (up to 8 bits, contiguous from 1) with
   `nameNegative` for the sign, the magnitude as `round(|v| (2^n - 1))`. Binds are found on the first frame of each
   package and kept by name; afterwards a frame allocates nothing.
5. **Placement.** `face_system` runs in `PosesIn` right after `vr_system` (both from `Runtime::add_headset`), on the
   player's island only. Remote users get the values through synced parameters (M1.5), as on legacy platforms.

## Consequences

- Face-tracking avatars built for VRCFT animate from the headset without VRCFT running. The simplified formulas and
  the binary step are ours: if an avatar's animator expects a different scale (VRCFT's docs say both `1/2^n` and
  `0..2^n-1`), the owner's headset check (#174, optional) or an avatar test shows it.
- The fallback of §7 (automatic blinking and look-at without eye tracking) does not exist in the runtime yet: the
  format carries `Face::blink` and `Face::eyes`, nothing drives them. That is #178; it should read
  `EyeTrackingActive`'s source to step aside when the eyes are tracked.
- OSC input (Phase 2) can feed the same writer with VRCFT's parameter names.
- No eye gaze from FB's or HTC's eye look weights when the gaze extension is missing; add it if a runtime offers
  face tracking without XR_EXT_eye_gaze_interaction.
