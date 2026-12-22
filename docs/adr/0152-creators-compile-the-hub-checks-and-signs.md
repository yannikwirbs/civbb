# 0152: Creators compile their avatars; the hub checks and signs them

Status: accepted
Date: 2026-12-22

## Context

Design doc §2, §9 and §15 let the platform compile everything: creators upload sources, throwaway microVMs with a GPU
pool compile, measure and render them, and the sources are kept so that content can be recompiled. #212 has creators
upload packages they compiled and signed themselves. Both cannot be true, and a creator's signature says who made a
package, not that it is safe to load.

| Option | For | Against |
| --- | --- | --- |
| Hub compiles sources | One compiler version; old content recompiles by itself | A compile farm with GPUs; the hub stores everybody's bought Booth sources, whose licences may forbid the upload |
| Creator compiles, clients trust creators | No hub work | Every client faces every creator's bytes |
| **Creator compiles, hub checks and signs** | A cheap hub, no sources on it, clients trust one key | A format change needs a migration on the hub or the creator's rebuild |

An avatar package holds data only (a document, meshes, textures), no shader or script, so it can be checked completely
without knowing its source.

## Decision

1. **Creators compile** with `civbb` on their own machine, for every platform variant. Sources never have to leave it.
   Keeping a source on the hub may come later as an opt-in; nothing may depend on it.
2. **The hub treats an upload as hostile.** In a separate process with memory and time limits it decodes the package
   with the bounded reader, validates the document against the caps, and decodes every texture once, so a file that
   breaks a decoder breaks there and not in a client. It counts the static cost itself; an upload that claims a
   measured cost is refused. Moderation scans (§15) read the decoded textures.
3. **The hub signs what passed** with its own key, over the same manifest: the content id does not change. Clients trust
   the hub's public key and, for local work, keys their user lists (#201). No client reads a signing key.
4. **Parity is the creator's tool**, shown in their report before they upload. It is no condition for publishing: the
   hub has no reference images it could believe.
5. **Code is never accepted compiled by a creator.** When packages can carry shaders or scripts (Phase 2), the hub
   compiles them from source or validates the Wasm; that decision gets its own ADR before the first one loads.
6. **Published packages survive a format change.** While only invited testers have packages, a new `FORMAT_VERSION`
   means rebuilding. Before anybody else can publish, the hub migrates stored packages to the new version, checks and
   signs them again, and maps the old content id to the new one.

## Consequences

- Supersedes design doc §2 rule 3 for where avatars are compiled (not that clients only load what the platform signed),
  §9's kept sources and server-side measure and parity stages, and §15's compile and GPU stages. Point 6 supersedes
  ADR 0087 point 4 once others can publish.
- No Firecracker, job queue or GPU pool for avatars. The hub of ADR 0151 can do the checks itself.
- A compiler improvement reaches old avatars only when their creators rebuild. The exporter can offer that.
- A modified compiler can produce an ugly avatar or one at the caps, nothing worse than a bad source could.
- Re-upload detection compares compiled meshes and textures, which atlasing changes; exact source matching is lost.
