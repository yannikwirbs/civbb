# 0273: Uploading from the start screen

Status: accepted
Date: 2026-12-28

## Context

Avatars got to the hub only with `civbb upload` (ADR 0240 shows and chooses them). An upload may take minutes, and the start
screen asks the hub one thing after the other.

## Decision

- A `.civpkg` is dropped onto the window, or its path pasted on the page "Avatars". No file dialog: neither needs a dependency.
- An upload runs on a thread of its own, beside the hub's queue, one at a time; nothing waits for it, going into an instance too.
- Before it is sent, only its size and format version are checked, for a sentence without the minutes of sending. The rest is the hub's.
- The new avatar is not worn by itself.
- An avatar can be removed there, after a second press; the chosen one cannot.

## Consequences

- No progress is shown, and an upload ends with the program.
- The drop is a desktop thing; in the headset only the field is there.
