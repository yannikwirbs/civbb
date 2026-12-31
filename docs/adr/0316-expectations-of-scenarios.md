# 0316: What a scenario expects, bugs that are known, and `cargo xtask play`

Status: accepted
Date: 2026-12-31

## Context

ADR 0312 left `expect` to a later part and decided that it is checked after the run, on log and pictures. #381 wants the scenarios played by one command, some of them in the gate, and scenarios for
bugs that aren't fixed yet.

## Decision

**`expect`** is a list of tables in the scenario. Each says what is looked at, when, and what has to hold:

    { name = "everybody blinks", who = "avatars", event = "blink" },
    { who = "avatars", event = "blink", apart = 0.1 },
    { who = "avatar 2", key = "looks_at", at = "left", is = "avatar 1" },
    { who = "player", key = "at", part = 1, from = "seated", to = 20, least = 0.2, most = 0.5 },
    { who = "avatar 1", key = "lids", least = 0.9, holds = "once" },
    { pictures = ["standing", "crouched"], changes = 0.03, area = [100, 0, 200, 180] },
    { picture = "dark", most = 0.2, known = 110 },

- **What:** `who` (as in the log; `avatars` is each of them) with a `key` or an `event`; or `picture`, its mean brightness 0 to 1; or `pictures`, two of them: the share of pixels that differ. `part` is one
  number of a list, from 0. `area` is x, y, width, height in pixels. `name` is only for the message.
- **When:** `from` and `to`, or `at` for one moment: seconds, or the name of a mark. `{ mark = "left" }` is a step that takes no time and gives its moment a name, as nobody knows beforehand how long a walk takes.
  Without them: the whole run.
- **What has to hold,** of a key: `is` (with `within`), `least`, `most`: all the time, or with `holds` `"once"` or `"never"`. Or `changes = n`: at some time it is further than n from what it was at
  the start of the span, and `stays = n`: never. Words that differ are further apart than any number. Of an event: `is`, `least`, `most` of how often it came, at least once if none is given; `apart = s`: the
  first ones of all named lie at least s seconds apart from first to last.
- A key or picture that the run doesn't have is a failure of the expectation, not a value; so is a null, but for `never`. Names of events are checked when the scenario is read: else "never" would pass by a misspelling.

**A run that failed is not judged.** One that was judged and failed is played again with pictures around the times of what failed, into `around/` of the run folder.

**Known bugs:** `known = 367` on an expectation: it has to fail until that issue is fixed. While it does, the scenario passes and says so; once it holds, the scenario fails and asks for `known` to be taken
out. Only what was found counts: a missing key, or a step that can't be done, is a failure in any case.

**Exit codes** of `civbb-client play`: 0 passed, 1 failed, 2 not readable, 3 a file under `corpus/local/` or `out/` is missing. `cargo xtask play [names]` plays `crates/client/scenarios/*.toml`, several at
once, each in a process of its own, and counts 3 as skipped.

**The gate** plays those scenarios that have a test of their own in `crates/client/tests/scenarios.rs`: generated avatars only, at most 10 s each. The others are played by hand.

## Consequences

- The log has a tolerance per key: a bound closer than that to what is expected fails or passes by chance.
- Picture bounds are for this PC's renderer; they need room, as pictures aren't promised to be the same each time.
- Who fixes a bug learns from a red scenario that it can now be watched.
