# 0134: Depth submission: a depth swapchain per session, reverse Z with an infinite far plane

Status: accepted
Date: 2026-11-29

## Context

#175. Runtimes reproject late frames and smooth motion (SteamVR's motion smoothing, ASW) better when they know each
pixel's depth: from colour alone, near objects (hands, the menu) smear. ADR 0122 point 4 planned a depth swapchain,
ADR 0123 point 6 moved it here. The forward pass draws reverse Z with no far plane (`View::eye`: depth
`near / distance`, cleared to 0) into a transient depth image, multisampled with MSAA (ADR 0120).

## Decision

1. **XR_KHR_composition_layer_depth where offered.** `Xr::new` enables it when the runtime lists it (`Xr::depth`).
   `Session::new(.., near)` with `Some(near)` creates a second swapchain next to the colour one when the extension
   is on and the runtime offers `D32_SFLOAT` (`DEPTH_FORMAT`): the colour one's size, two layers, usage depth
   attachment. Otherwise there is no depth and frames go out as before.
2. **Each projection view chains an `XrCompositionLayerDepthInfoKHR`** naming its layer of the depth image acquired
   with the colour one (`Frames::acquire` returns both indices; `release` releases both): `minDepth` 0, `maxDepth` 1,
   `nearZ` +infinity (depth 0 is infinitely far), `farZ` the near plane (depth 1), as the extension spells reverse Z.
3. **The forward pass keeps its depth when given a target** (`Forward::add(.., depth: Option<ImageId>, ..)`): drawn
   straight into it single-sampled; with MSAA the transient multisampled depth resolves into it by
   `VK_RESOLVE_MODE_SAMPLE_ZERO` (`Pass::resolve_depth`; required of every Vulkan 1.2 device), not stored itself.
   Sample zero rather than a min or max: one real surface per pixel, and min/max resolves are optional.
4. **Depth images use `DEPTH_STENCIL_ATTACHMENT_OPTIMAL`**, the layout OpenXR's Vulkan binding hands depth swapchain
   images out in and wants them back in (`Use::DepthAttachment`, for transients too: same cost, one layout).
   A resolve target is `Use::DepthResolve`: that layout, synchronised at colour attachment output, as Vulkan
   synchronises every attachment resolve. Imported depth images: `Graph::import_depth`.
5. The overlay (menu panel, vignette) writes no depth: the runtime sees the scene's depth behind the menu.

## Consequences

- Reprojection gets depth on runtimes that take it; nothing changes where they don't. Not checked in a headset (#174).
- The menu panel reprojects at the scene's depth behind it. If it smears in a headset, the overlay can write the
  panel's plane depth (a depth attachment for the overlay pass).
- Readback of depth for tests: `Context::read_depth`.
