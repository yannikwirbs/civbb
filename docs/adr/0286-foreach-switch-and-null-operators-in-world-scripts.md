# 0286. foreach, switch and the null operators in world scripts

- Status: accepted
- Date: 2026-12-28

## Context

World scripts (ADRs 0279, 0280) lacked `foreach`, `switch`, patterns, `?.`, `??` and `??=`.

## Decision

- **foreach** over arrays and strings only, by index over the object that was there at the start; the element is converted
  to the variable's type, downwards checked as a cast. Over a `Transform` it is refused: it needs host calls.
- **switch statements** are one block per section and a chain of comparisons in the order of the text, `default` last.
  `goto case` and `goto default` are refused: none of the ten studied projects uses them.
- **Patterns** (`switch` and `is`): constant, discard, declaration, `var`, type, relational, `and`/`or`/`not`. Property,
  positional and list patterns are refused. A `switch` expression without a matching arm traps `no arm matches`.
- **`?.`, `??`, `??=`** only on references: a value result would be a `Nullable`. `?.` as a statement may call a method
  that returns a value.

## Consequences

Statics and `object` stay refused. A script behind `??` or as a `foreach` variable of an engine type is refused, as
elsewhere: its address is not the engine's number.
