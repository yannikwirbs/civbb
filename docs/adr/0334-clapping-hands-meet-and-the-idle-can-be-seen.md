# 0334: Clapping hands meet, disapproving raises a finger, the idle can be seen, and filled clips in FX move no muscle

Status: accepted
Date: 2027-01-01

Adds to ADRs 0108, 0250 and 0262.

## Context

The owner's checks of 2026-12-30 and 31: in the clap Cokoro's hands go into each other (#369), disapproving raises a loosely
closed hand (#388), and the idle can't be seen (#377). Measured on 12 avatars: closed, the fingers, curled as the idle gesture has
them, are 5 to 13 cm inside each other, and palms up to 7 cm inside each other (Tessakuchan) or 6 cm apart (Inuinu). Avatars that
get our Base layer have no idle at all: its standing tree rests on a walk without motion. And HAOLAN keeps one pose whatever it does (#405).

## Decision

1. **Clapping hands close until they touch.** When the clip is made, the share of the way from apart to closed is solved on the avatar
   so that the skin of the two hands, thumbs left out, meets in the middle. It may be more than the whole way, up to twice. Without
   skin on the hands the wrists stay 0.12 of a forearm apart, about a hand's thickness.
2. **Clapping and disapproving shape the hand** (adds to point 4 of ADR 0250, which has pointing and the fist): flat hands, both of
   them, for clapping; the right index finger out for disapproving. The finger's arm stays as it was: with the index finger out it points up.
3. **The idle** lasts 8 s: two breaths (chest, shoulders, arms) to one sway of the spine, the head turning a little. The head moves by about 2 %
   of the height from side to side. The hips are held as on a seat, so legs and feet don't move at all. Its first frame is standing still.
   No shift of weight in the hips: that would need the legs to follow.
4. **Our Base layer stands still in a state of its own** that plays the idle. In the standing blend tree an 8 s clip would slow down
   the walk it blends with.
5. **A filled clip in FX moves no muscle.** The importer masks FX layers with muscles (ADR 0262), but the SDK's clips are empty when
   it looks, and filled only when the avatar is shown. So filling them gives an FX layer without a mask one that passes no body part.
   HAOLAN's FX plays `proxy_hands_idle` in two layers, each of which wrote the whole human pose over everything below it.

## Consequences

- Packages need not be built again, and the parity views, which show packages as built, are the same.
- The fit is for flat hands. Blackbird claps with its fingers down, as before.
- Every standing avatar moves now: what compares two pictures of one has to allow for it.
