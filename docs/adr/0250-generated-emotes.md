# 0250: Emotes for the SDK's empty clips are generated from key poses

Status: accepted
Date: 2026-12-27

## Context

Avatars' Action layers play the SDK's emote clips (`proxy_stand_wave`, `proxy_dance`, `proxy_seated_clap`, ...) from
their menus. They export as empty clips that keep their name (ADR 0042). ADR 0108 fills the empty locomotion clips, but
its point 4 left the emotes out, so a chosen emote did nothing (#151). The options are the same as there: CC0 motion
capture (a licence trail and retargeting per clip, megabytes) or poses generated in code.

## Decision

This adds to ADR 0108, whose other points hold for emotes too.

1. **Generated.** `civbb_anim::defaults` makes 17 emote clips from a few key poses in muscle space, with sines for what
   repeats, sampled at 12 keys a second. Nothing is captured or copied from VRChat's animations.
2. **Timed for the states that play them.** Standing one-shots are over before avatars' states leave them: the hand
   stops waving at 0.6 of the clip (the arm is down at 0.72, or sooner in the state's blend), pointing, the sad kick and
   getting up end at 0.75, the backflip at 0.8. Seated one-shots use the whole clip and end sitting. Clap, cheer, dance,
   drum and raise hand loop. Die holds its last pose, and getting up starts from it.
3. **Seated emotes leave hips and feet on the chair**: the body pose is solved for the hips of the sitting clip instead
   of being put on the floor.
4. **Fingers stay with the player's gestures**, except the right hand's when pointing or shaking a fist.
5. **Only where the avatar plays them.** An avatar without an Action layer of its own gets no emotes, and nothing gets a
   menu entry.

## Consequences

- Emotes in creators' menus move the avatar, on every humanoid, at no download or package size.
- They look generic, and nobody has looked at them in a window yet: the tests judge only where bones end up (hands,
  floor, chair, no jumps). Better motion replaces a pose function, not the mechanism.
- Clients of different versions show different emotes when the generator changes.
