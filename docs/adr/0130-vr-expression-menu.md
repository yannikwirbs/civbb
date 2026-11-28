# 0130: The expression menu in VR: the overlay's triangles placed on a panel in the play space, pointed at by a controller ray

Status: accepted
Date: 2026-11-28

## Context

#170 puts the radial expression menu (ADR 0117) and its locomotion page (ADR 0121) into the headset. On the desktop
the menu is a triangle list in window pixels that the overlay pass draws after the forward pass. With two views
(ADR 0123) nothing draws it. The issue leaves open whether the menu becomes an OpenXR quad layer or a world-space quad
in our own passes, and which controls open, point, act and go back. The design doc's UI row (§4) wants one pipeline
for menus and in-world UI on our renderer.

## Decision

1. **No quad layer and no texture in between.** The overlay pass takes one pixels-to-clip matrix per view (in its
   buffer, picked by `SV_ViewID`) and draws by multiview with the forward pass's view count. On the desktop the matrix
   maps window pixels to the screen as before. In VR it maps the menu's pixels onto a panel in the world, then through
   each eye's view and projection. The pass stays without depth (the menu draws over everything) and single-sampled,
   drawn into the resolved image. A quad layer would be sharper, since the compositor samples it at display
   resolution, but it needs its own swapchain, its own submission and its own capture path for tests, and nothing
   else would share it. A texture drawn first and then put on a quad costs a pass and a target for the same result.
2. **The panel**: a square of `PANEL` (1024) pixels on a side, 0.5 m wide in the play space (ADR 0124's metres, so
   it scales with the player as the play space does). The ring's outer radius (0.3 of the side) is then 15 cm, and a
   label 10 mm high. On opening, the panel is placed 0.45 m from the head along its look, upright and facing the
   head. It keeps that place in the play space until the menu closes. Stick locomotion carries it with the player;
   room-scale walking and the body turning after the head leave it where it is in the room.
3. **Pointer**: the right controller's aim ray, or the left one's while the right has none. The ray's hit on the
   panel's front is the pointer's position in panel pixels; without a hit (pointing away or behind) the pointer
   stays where it was. The pointing hand's trigger is the press: down at a pull of 0.5 or more, up below it
   (`CURLED`, ADR 0126).
4. **Opening and back**: a new `menu` action, pressed since the last sync (`Poses::menu`). The left Y on Touch, the
   left A on Index, the right menu button on the simple controller. It opens a closed menu and goes back one step
   in an open one (ADR 0117 point 4's back: out of a puppet, out of a submenu, then closed). The centre disc does
   the same with the trigger. The Vive wand has no free button (the left menu calibrates, the right one jumps, the
   trackpads run and use, the grips are the gesture), so it gets no binding for now (#177).
5. **The desktop path is unchanged**: without `HeadsetPoses` the menu reads the mouse or a stick in window pixels.
   With them it ignores the mouse, Tab and the pad's stick, and draws for the panel.

## Consequences

- One overlay pipeline for screen and world. Further world-space UI (canvases, nameplates) gives its lists a
  matrix of their own.
- Edges and glyphs alias a little: there is no MSAA in the overlay pass, and glyphs come from ADR 0116's bitmap atlas
  sampled bilinearly at about 0.5 mm per pixel. Revisit with the SDF atlas, or a quad layer, if the owner's headset
  check (#174) finds the menu hard to read.
- The panel occludes the avatar's own hands when they are behind it, and the hands never occlude the panel. That is
  usual for menus and needs no depth.
