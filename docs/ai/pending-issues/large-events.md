# Large events: hundreds of different avatars in one instance

A long-term goal to optimise towards, not a task to take as it stands. Split it into issues when Phase 3 is planned. Until then, use it to check that decisions made now don't block it.

## Problem

At a rave or concert, hundreds of people with different avatars share one room. Three things stand in the way:

- **Loading and video memory:** a client needs an avatar's whole package before it can show it. #205 measured 13 avatars at 277 MB, 10 to 15 s of loading and 1.5 GB of VRAM. Scaled linearly, 300 would be about 6.4 GB, 4 to 6 minutes and 35 GB of VRAM.
- **Disk:** keeping hundreds of avatars is a burden for people with a small or nearly full disk. The cache has no size limit today (ADR 0142). The owner names a cache that keeps growing as one of the things they hate about VRChat.
- **Server load:** 80 people in one crowd cost a node 16.5 MB/s (`docs/load-test.md`). Scaled by pairs of people, 300 would cost about 235 MB/s (1.9 Gbit/s), before voice.

## Goal

The size of an event is limited by what the server can carry, not by a fixed number of people, and a big event fits in a single instance. Someone who joins soon sees the whole crowd, sees the people who matter to them at their best, and needs neither a top PC nor much free disk space.

## How we can tell

300 people and all numbers here are provisional: 300 is a first step, chosen without a measurement; the owner has also talked of 500.

- [ ] 300 people with different avatars share one instance on one node, without splitting the event, at a bandwidth an ordinary server can pay for.
- [ ] With none of the avatars cached, the whole crowd is visible within 10 s of entering, on a 100 Mbit/s connection.
- [ ] Nobody is shown as a generic placeholder or left out because of loading or memory.
- [ ] From across the room, people can pick out someone they know by shape, colours and current outfit.
- [ ] Walking up to someone adds detail without obvious popping or a freeze.
- [ ] Friends and the people right next to you get the best quality first. "Always show", "always hide" and blocks are still respected.
- [ ] The event holds the headset's frame rate on the reference PC, and stays within video memory on a 6 GB card.
- [ ] Avatars on disk stay under a limit the user can set, also after several events. With a small limit or a full disk the event still works.
- [ ] Creators do nothing extra, and avatars published earlier work too.

## Already planned

- Design doc: §8 (degradation ladder), §9 (LODs, impostors), §12 (join flow, interest management), §15 (lowest detail first, cache with a user-set size limit)
- Up to three simpler mesh levels are already built automatically (ADR 0031), but they ship in the same package and the client doesn't switch between them: #63
- #228 video memory budget, #205 loading speed, #59 GPU culling
- #275 package upload and download, #216 migrating published packages
- #219 node bandwidth in crowds
- #209 Phase 1 gate with 40 avatars: the baseline to compare with

No issue yet: impostors, reduced update rates, choosing who gets the best quality, fetching a cheap version on its own, the disk limit.

**Affects work before Phase 3:** #275 should not rule out fetching part of an avatar, or a cheap version of it, later.

## Decisions to revisit when this starts

- ADR 0150: the ladder waits until Quest needs it. Events are a second reason; the timing stays.
- ADR 0152: creators compile and the hub has no sources, so avatars published earlier don't get cheap versions by themselves.
- ADRs 0142 and 0180: a placeholder for an avatar that isn't loaded, nothing for one that doesn't fit.
- Design doc §9: impostors show the default outfit, not the one being worn. §12 assumes 80 players per instance.

## Open design questions

1. How many people must one instance hold, and what may that cost a node?
2. Who makes the cheap versions, and how do already published avatars get them?
3. How does the hub know a cheap version really shows the same avatar?
4. How do outfit changes, toggles, avatar size and dancing show at a distance?
5. Who counts as "mattering" besides friends and neighbours: speakers, performers on stage?
6. What is shown before even the cheapest version has arrived?
7. What is worth keeping on disk at all, what is the default limit, and what is deleted first?
8. Is Quest part of this goal, or a later step with a smaller crowd?
9. How should voices work in a crowd this size?

## Ideas from an earlier conversation

Suggestions by an AI that had not read the design doc. Input for the planning, not decisions; the sizes are guesses.

- **Server:** full updates only from the nearest people, friends and speakers, and one shared low-rate stream for the rest of the crowd. Several relays for one event, splitting the listeners and not the space (at a rave everyone is in one spot). Parallel rooms only as a last resort.
- **Traffic, scaled from #219 for 1,000 people:** about 21 Gbit/s uncapped, about 1.7 Gbit/s if nobody receives more than in today's crowd of 80. So #219 comes first.
- **Avatars:** a tiny crowd version (100 to 300 KB), a medium and the full one. The smaller one stays visible until the next is ready, and loading starts before people get close.
- **Disk:** drop one-time strangers first and keep friends and regulars. Share common base models and textures between avatars (§15 already plans this by content hash). Fetching every crowd version on joining (50 to 150 MB for 500 people) has to fit the disk limit.
- **Music:** send the DJ as a timestamped stream, so that music and lights stay in sync.
- **First measurement:** 200 to 300 bots in one instance. Nothing above 80 has been tested, so whether server traffic, drawing or video memory gives out first is unknown.

Not part of this: opening events to strangers, which waits for #204 and #211.
