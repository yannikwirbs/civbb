# 0261: The export menu entry writes a copy at the origin and runs `civbb` as a program

Status: accepted
Date: 2026-12-27

## Context

Exporting took batch-mode Unity and `civbb build` on a command line (#260). A creator's avatar sits anywhere in a scene,
and the exporter computes some things (standard colliders) in world space. Design doc §9.

## Decision

- *Tools > CIVBB > Export avatar* writes an instantiated copy of the avatar at the origin, unrotated, with the avatar's own
  local scale (not its parents'), and destroys it. The scene object is never touched.
- The compiler stays a separate program (`civbb.exe` from the zip), started by the window; nothing native in the package.
- The signing key is per user (`LocalApplicationData/CIVBB/signing.key`), made on first use, never in the project.
- Left out: hub upload, a Quest option, `--measure`, running NDMF/VRCFury first (#97), cancelling, localisation.

## Consequences

One click for a creator who has the zip. The scale a parent gives an avatar is lost. A compile holds back Unity's script
reload until it ends.
