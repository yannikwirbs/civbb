# 0266: Hands grab PhysBones

Status: accepted
Date: 2026-12-28

## Context

Design doc section 7 promises that hair and tails can be grabbed and posed, by oneself and by others. The solver can hold a bone (ADR 0015
point 5), but nothing calls it and the wire has nothing for it (#261). Each client simulates every avatar's chains itself (ADR 0256).

## Decision

- **Only who holds what is sent** (protocol 9, `docs/spec/protocol.md` "Grabbing"): player, hand, avatar, chain, bone. Every client pulls the bone
  to the palm of the holder as it shows it, so nothing is sent while something is held and the pull fits the hand on every screen.
- The node keeps the table: one hand holds one bone, one chain is held by one hand, first come first served. It knows no avatars, so it checks only
  presence, reach and rates; clients check chain, bone and `allow_grab`.
- The holder's client shows its own hold at once, before the node answers, and drops it when the node refuses it or hasn't answered after 1 s.
- **Consent:** "Who touches me" (ADR 0246) rules grabbing too. The setting is known to its owner's client only, which therefore sends `ShakeOff`
  for a hold it doesn't allow, and never shows it itself.
- A hand grabs a bone within 0.08 m (times the player's size) of its palm plus the chain's radius; at a desktop, where hands reach nothing by
  themselves, the bone looked at within 1.5 m, and the hand rises as for a thing. Things come before bones: a hand that would take a thing, or has one, grabs none.
- A hand cannot grab a chain that it hangs from: it would pull itself along.
- A hold ends when the hand opens, or when the palm is further from the chain's root than the chain's length and 1 m.
- **Posing:** in VR the trigger is pulled while the grip opens; at a desktop Shift is held while letting go.

## Consequences

- A client that joins later doesn't see shapes that were left by posing. To revisit when people ask.
- The shape a pose keeps is each client's own; the clients agree as far as their simulations do.
- Everybody needs the same new build (wire 9).
- Not verified against the SDK (ADR 0155): how VRChat eases a bone to the hand (`grabMovement`, `snapToHand`) is not built.
- VRChat's "Other" for grabbing and posing (own or others only) is read as "everybody" until the format has a filter for it.
