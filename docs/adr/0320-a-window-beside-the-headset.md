# 0320: A window on the desktop beside the headset

Status: accepted
Date: 2026-12-31

## Context

`view --xr` and the start screen in the headset opened no window (ADR 0122). The owner started it, saw nothing on the desktop, and had nothing to
close it by (#174).

## Decision

1. With a headset a window opens too, before the OpenXR runtime is asked for anything. It shows what the left eye sees, cut to the window's shape;
   closing it ends the session. It takes no keyboard or mouse for the game.
2. It is a copy, not a view of its own: `civbb_render::Monitor` blits the eye's first layer before the image goes back to the runtime, whose
   swapchain gets the usage `TRANSFER_SRC` for it. It acquires with no waiting time and leaves a frame out when the window has no room, so
   the monitor's refresh rate never paces the headset. If it fails, the headset goes on without it.
3. The window has a thread of its own: Windows holds a window's thread while it is moved or resized, and the main thread paces the headset.
4. Windows only for now; elsewhere there is no window, as before. Without a window the session goes on too.

## Consequences

The device has to be able to present to the window: the runtime names the device, and on the reference PC it is the one with the monitor. The
window's pictures can be recorded like any window's. What the copy costs in a headset is not measured yet.
