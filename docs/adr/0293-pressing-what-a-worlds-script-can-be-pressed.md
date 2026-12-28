# 0293: Pressing what a world's script can be pressed

Status: accepted
Date: 2026-12-28

## Context

A world's scripts have `Interact` (ADRs 0281, 0290), and nothing in the client raises it (#349). Unity presses the
object whose own collider is hit, with the script on it. Our collision is the drawn mesh (ADR 0110, 0285), often on a
child of the object that has the script.

## Decision

- **What can be pressed** is asked once, on the scripts' thread after loading: `wants` for every object, 1 s in all. What
  was not asked in that time cannot be pressed. A module stopped while asked counts as not loaded.
- **What is meant** is the first triangle of a world mesh on a ray of 3 m (longer for the tall, as hands reach): from the
  eyes along the view on the desktop, not in orbit view; from each controller's aim in VR. Walls hide. The object is the
  hit mesh's node, or the nearest above it that can be pressed.
- **Pressing:** E or gamepad West on the desktop, taken so that no station is sat in; in a seat E still gets up and
  nothing is pressed. In VR the pull of an index trigger (on at 0.5, off below 0.3), with a pulse; the trigger stays
  `Fire1` and a gesture. None of it under the menu or the start screen. The event goes with the next frame the scripts
  get, 16 at most waiting.
- **Shown** by the white ring of things to take, around the box of the object's meshes.

## Consequences

A button works without a collider of its own. A mesh anywhere below a pressable object presses it, more than Unity
would; a world with colliders that are not drawn, or drawn things without one, differs until there are colliders.
`Interact` added to a script while the world runs does not exist. Proximity and the interaction text of VRChat are not
there. Holding things is the other part of #349.
