# 0199: Entries with an int range hold whole numbers for the wearer too; halves round to even, driver copies round down

Status: accepted
Date: 2026-12-24

Changes ADR 0011 (conversion to an int) and the last consequence of ADR 0193.

## Context

A float entry may have an int range (ADR 0193), but only the sync encoding knew: after a driver or a contact wrote 2.5, the wearer
kept 2.5 and the others got 3. Ints rounded halves away from zero (#269).

VRChat's public documentation has two rules:

- *Animator Parameters*, mismatched types: a float becomes the closest int, "same as Mathf.Round" (0.5 becomes 0, 1.5 becomes 2);
  as a bool, everything but 0 is true.
- *State Behaviors*, the parameter driver's Copy: "When converting to an int, it will always round *down*".

It says nothing about a driver's Set or Add with a fraction on an int.

## Decision

1. `action::held` gives the type whose values an entry holds, and every write but a curve's converts to that:

   | Entry | Holds |
   | --- | --- |
   | Float or int with the range `Int 0..1` (what the importer makes of a Bool expression) | a bool: 1 when not 0 |
   | Float with another int range | an int |
   | Any other | its own type |

2. A number becomes an int by rounding to the nearest, halves to the even number. `Entry::encode` rounds the same way.
3. A driver's Copy to an entry that holds an int rounds down, after its remap. Set and Add round as in 2.
4. A driver's Random follows the held type too: whole numbers of `min..=max` with equal odds, or `chance` for a bool.

`FORMAT_VERSION` and `protocol::VERSION` stay: no field and no code's meaning changes.

## Consequences

- The wearer and the others see the same value of such an entry, whoever wrote it, as long as it is in the range: outside of it the
  wearer keeps the value and the others get the range's end, as before.
- An Int expression whose default is 0.5 starts at 0, not 1 (Cokoro's `07_monitor`). The Unity reference shows 1 only because our
  `rig` handed it over; parity now starts from the reference's values and logs where ours differ. VRChat's own start is unchecked.
- A native entry with `Int 0..1` is a bool too: Random reads its `chance`, not `min` and `max`.
- A clip that animates such an entry still writes fractions for the wearer (blend trees may need them); the others get the nearest.
- A remapped copy whose result should be whole can land just below it in floats and lose one. VRChat's own result there is unknown.
