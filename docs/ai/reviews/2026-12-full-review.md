# Full review, December 2026

Date: 2026-12-23, at `1b8a55a`. Five reviewers, each with one area read in full: data from strangers, renderer and XR,
client runtime and audio, animation to exporter, plan and tests. They proved most findings with a test that fails.

Checked on 2026-12-24: the proofs of all high code findings (U1 to U8, R1, scale, negative speeds, MToon 0.x) were run again
and fail as described; the failed GPU allocation was confirmed by reading. The others are as the reviewers left them: the
issue's first step is to run its proof.

## Verdict

Nothing crashes or loses data with ordinary content that was tried. Two weak spots: an avatar or a client made to do harm
can end everybody's session (nothing had ever *run* a hostile avatar, only parsed one), and what people meet
first (a program to start, a second person) has had less care than the parts.

## Findings and their issues

| Finding | Severity | Issue |
| --- | --- | --- |
| A client floods an instance with joins, keeps a seat without reading, hears everyone without a place | high | #244 |
| Avatars with extreme numbers or endless lists panic or stall every client; a box contact on a mirrored node does too | high | #245 |
| One avatar that panics while loading or does not fit in video memory ends the client | high | #246 |
| Node scale reduced to X: mirrored and stretched parts drawn wrong (15 mm on Megumi's hair) | high | #253 |
| Negative speeds play forwards or stand still; additive layers run away with Write Defaults off | high | #252 |
| MToon 0.x values taken as 1.0; normal maps without tangents dropped; glTF texture extensions ignored | high for VRM | #251 |
| Render thread errors hidden by a panic; minimised window at full load; depth for the headset in the wrong unit | medium | #247 |
| Falling for ever; the body spins when looking past straight up in VR; seats, seated height, growing under a ceiling | medium | #248 |
| A node can announce 65,536 players; no avatar is ever freed | medium | #249 |
| A package root takes 46 times its size before validation | medium | #250 |
| PhysBones under mirrored or zero scale; contacts of senders switched on again | medium | #254 |
| Int parameters read as floats clamp for others; renamed siblings; hostile sources in the importer | medium | #255 |
| Exporter: root scale, disabled components, `EditorOnly`, animator losses without a word | medium | #256 |

## Plan, tests, automation

| Finding | What became of it |
| --- | --- |
| No friend can be handed a client; certificate new at every start; wire changes without a new version | #257, before #202 |
| No test runs the assembled client: deleting voice, eyes or other players leaves the gate green | #258 |
| A red `ci` run was invisible after a docs push; red nights hidden by a green one | `tools/ci.sh` shows both |
| GitHub's gate reported 0 tests and would have passed with none | Fixed in `xtask`; fails on 0 |
| Nightly fuzzing started from nothing each night | `fuzz.yml` keeps the corpus |
| Parity's summary hid states getting worse | `tools/parity.sh --against` lists them |
| No licence or advisory check | #259 |
| Render tests don't run on GitHub | #210, should come before the end of Phase 1 |
| #212 hides the client's front end; saved parameters, settings and the age field were in no issue | Comment on #212: three parts |
| Contact permissions, personal space bubble | Comment on #204 |
| Grabbing PhysBones is promised and untracked | #261 |
| No menu entry in the exporter | #260 |
| #109 compares poses users don't see; #104 is settled; #77 fails its own condition | Comments there |
| `corpus/local` exists on one disk | STATUS, needs-user |

Low findings without an issue: compiled shaders are compared with their source by hash of the source only; Actions are
pinned by tag; GitHub shows the repository's licence as AGPL; lip tests use synthetic vowels only.
