# 0302. String functions compare by code unit

Status: accepted
Date: 2026-12-28

## Context
Unity's `IndexOf(string)`, `LastIndexOf(string)`, `StartsWith(string)` and `EndsWith(string)` compare by culture. A module has no culture tables.

## Decision
- All string functions compare UTF-16 code units (ordinal). We differ from Unity in those four where a text has combining marks, zero-width characters or other things culture treats as equal or absent; Udon worlds search for plain text.
- `ToLower`/`ToUpper` stay refused: they need Unicode's tables.
- Otherwise .NET 6 is the reference (`LastIndexOf("")` is the length, `Remove(Length)` gives the string; Unity's Mono may differ). Where .NET throws, the module ends.

## Consequences
Overloads with `StringComparison.Ordinal` can be let in later.
