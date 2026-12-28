# 0277: The node in a container

Status: accepted
Date: 2026-12-28

## Context

Hosting on a server (#194): the owner has one with Docker and with Pelican. Until now the node ran from the zip's
`host.cmd` and ended when it was killed. As process 1 of a container it would even ignore `docker stop`'s signal.

## Decision

- SIGTERM and Ctrl-C stop the node: it closes its connections as "node closing" and waits for that at most a second. It does
  not close its instances (`Refusal::Closed`): a node that stops is mostly being restarted, and clients come back by
  themselves (ADR 0190).
- One image (`tools/docker/`) for Docker and Pelican. It keeps everything in `/home/container`, where Pelican mounts a
  server's files, takes any user id and writes nowhere else.
- The image is tagged with the commit, `wire-<version>` and `latest`. `compose.yml` and the egg name `wire-<version>`, so
  that a restart never locks out players with the zip they have.
- The licences, the third-party notices and where the source is lie in the image, in `/usr/share/doc/civbb-node/`.
- A workflow runs the image both ways and joins it before it pushes it (no Docker on the development PC).

## Consequences

A new wire version needs the new tag in `compose.yml` and the egg (a test fails until then), and hosts change theirs when
their players have the new zip. There is no image for ARM.
