# 0287: Static fields and values of type object in world scripts

Status: accepted
Date: 2026-12-28

## Context

UdonSharp worlds keep shared state in static fields and static classes, and pass mixed values as `object` / `object[]`
(#340). The compiler had neither. The collector (ADR 0279) knows only roots and type entries, and an engine object is a
bare number, not an address.

## Decision

- All static fields of the script layer (also the backing fields of static auto-properties) lie in one heap object,
  one more root behind the instances'. The collector stays as it is.
- Their initialisers run in `start` before any instance's, type by type in the order of declaration, textual within a
  type. C# runs a class's when it is first used. An initialiser that names a static field of a later type is refused;
  one that reaches it through a method is not checked and reads 0 or null.
- `object` is one address. Strings, arrays and scripts are what they are; a value type is boxed (`[entry][value]`); an
  engine object is boxed as its number under its static type, and null stays null.
- Every type entry of a kind of object has a class number: scripts from 1, a string -1, each array and boxed type the
  next free negative one. So `is`, `as` and casts are one range test, the one scripts already use.
- Types are exact. What .NET allows beyond that traps as `invalid cast` (an enum's box unboxed to its number, a box of
  a `Transform` cast to `Component`, a `string[]` cast to `object[]`). Unboxing null is `invalid cast` too.
- Refused, because the answer would differ without a word: an array of another element type as `object[]` (engine
  objects in it would be bare numbers), `is`/`as` from `object` to an engine type or to an array of a reference type
  other than `string[]` and `object[]`, `==` of an `object` with an engine object, boxing a `[Flags]` enum, constant and
  relational patterns on an `object` (but `null`), compound assignment to an `object`, a script's own `ToString()`.
- The text of an object is one generated function that chooses by class number. Null gives "", what has no text of its
  own (arrays, engine objects, structs without `ToString`, scripts) the type's name as .NET's `Type.ToString()` writes
  it. `Debug.Log(object)` writes "Null" for null.
- Not built: `Equals`, `GetHashCode`, `GetType`, `typeof`, `object` fields in the inspector (Unity does not serialize
  them).

## Consequences

Still different from .NET without an error: `o is object[]` is false for a `string[]` or an array of arrays or scripts;
two boxes of one engine object are not `==` as `object`s; `Debug.Log` of a script or engine object writes the type's
name, where Unity writes the object's name before it. A script that needs one of these gets it then.
