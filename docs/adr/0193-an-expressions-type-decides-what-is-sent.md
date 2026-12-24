# 0193: An expression parameter's type decides what is sent, also where the animator's is another

Status: accepted
Date: 2026-12-24

Changes ADR 0098: point 1 (which range fits which type) and point 4 (the range follows the entry's type).

## Context

VRChat allows an expression parameter and the animator parameter of its name to have different types, and converts: whole numbers
carry over to a float, a float is rounded to an int, a bool becomes 0 or 1. An entry has the animator's type (ADR 0088), and the
importer chose its range by that type too. An outfit number (Int) read by a Float parameter, as direct blend trees need it, was
sent as -1..1: the wearer saw outfit 3, everyone else outfit 1 (#255). No avatar of the corpus has such a parameter.

## Decision

1. A float entry may have `Range::Int`: it holds whole numbers. An int still takes no `Range::Float`, bools and triggers none.
2. The importer picks the range by the expression's type:

   | Expression | On a float | On an int | On a bool |
   | --- | --- | --- | --- |
   | Int | `Int 0..255`, 8 bits | `Int 0..255`, 8 bits | 1 bit |
   | Float | `Float -1..1`, 8 bits | `Int -1..1`, 2 bits | 1 bit |
   | Bool | `Int 0..1`, 1 bit | `Int 0..1`, 1 bit | 1 bit |

   A bool on a float cost 8 bits before, so an avatar within VRChat's 256 bits could exceed our 1,024.
3. A float with an int range steps on remote avatars, as ints do (ADR 0148): outfit 2 does not appear between 1 and 3.

Not taken: `Float 0..255` in 8 bits (its 254 steps miss most whole numbers), and in 9 or more bits (not exact either, and dearer).

`FORMAT_VERSION` and `protocol::VERSION` stay. The fields are the same and every document that was valid means what it meant; an
older client refuses a package with the new combination in validation.

## Consequences

- Packages of avatars with such parameters must be rebuilt to profit; all others are unchanged.
- Entries convert to their own type only. If a driver or a contact writes a fraction to a float with an int range, the wearer keeps
  the fraction and the others get the nearest whole number.
