# 0246: What a player does alone against others

Status: accepted
Date: 2026-12-27

## Context

Part 4 of #204: hiding an avatar, a panic button and limits on contacts must work without the node or the hub agreeing.

## Decision

- One hidden avatar is replaced by the stand-in: the player still knows where somebody is. It is kept by account, so it holds
  under a new number. The voice goes on (muting is its own control).
- "Friends only" removes all of everybody else: no island (so no sounds, contacts or marks), no voice, what they hold or wear
  is not drawn. Who presses it wants them gone. They stay listed on the voice page. P flips it on the desktop.
- Fail closed: before the hub has answered, when it can't, or without a hub, nobody is a friend. The friends are asked every
  60 s (30 s after a failure; the last answer stays).
- Who touches my contacts is Everyone (default, as before), Friends or Nobody; own senders and things always count. It is the
  one setting kept across starts; "Friends only" and hidden avatars are not.
- It rules only what this client computes. In others' clients the receivers of my avatar are computed by them, but the
  synced parameters come from me.

## Consequences

Nothing is told to the other side, so nobody learns of it. Blocking (#326), which others must honour, needs the hub and node.
Keeping "Friends only" across instances can be added if the owner misses it.
