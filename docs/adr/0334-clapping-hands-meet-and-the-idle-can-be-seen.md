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
3. **The idle** lasts 8 s where it plays alone: two breaths (chest, shoulders, arms) to one sway of the spine, the head turning a little. The head moves by about 2 %
   of the height from side to side. The hips are held as on a seat, so legs and feet don't move at all. Its first frame is standing still.
   No shift of weight in the hips: that would need the legs to follow. An avatar's own Base layer often has `proxy_stand_still` in the
   blend tree it walks on (HAOLAN, Inuinu). Clips in a tree share their cycle, and 8 s there slowed a walk at 0.3 m/s from 19 to 9
   steps in 32 s. So a clip that any blend tree plays lasts 4 s, as before: one breath to one sway.
4. **Our Base layer stands still in a state of its own** that plays the idle, and not in the standing blend tree, for the same reason. It
   is entered below 0.2 m/s and left above 0.4. A headset's head is never still: with 0.05 and 0.1 a standing player would have changed
   the state 24 and 53 times a minute in two recordings, each time with the idle from its start; now it is 5 and 8 times.
5. **A filled clip in FX moves no muscle.** The importer masks FX layers with muscles (ADR 0262), but the SDK's clips are empty when
   it looks, and filled only when the avatar is shown. So an FX layer that plays a filled clip passes no body part, whatever its own mask says,
   unless the first FX layer has one of the author's, as VRChat has it. One that passes nothing at all counts as the importer's.
   HAOLAN's FX plays `proxy_hands_idle` in two layers, each of which wrote the whole human pose over everything below it.

## Consequences

- Packages need not be built again, and the parity views, which show packages as built, are the same.
- The fit is for flat hands. Blackbird claps with its fingers down, as before.
- From standing, our Base layer doesn't step below 0.4 m/s (slowing down, it steps until 0.2): a slow stick or a small step in the room slides the feet a little.
- Every standing avatar moves now: what compares two pictures of one has to allow for it.
