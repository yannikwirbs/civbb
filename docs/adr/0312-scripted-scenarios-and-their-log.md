# 0312: Scripted scenarios: a fixed clock, and the formats of scenario and log

Status: accepted
Date: 2026-12-31

## Context

Sessions can't check by themselves what `docs/owner-checks.md` asks (#381). Input sent to a window needs the focus and has a clock of its own. `view::run_watched` runs the assembled viewer without a window,
but on the wall clock. #381 is built in four parts, which should not change each other's formats.

## Decision

**`civbb-client play <scenario.toml>`** plays a scenario through the assembled viewer: offscreen, or with `--show` in a window at normal speed that ignores mouse and keyboard.

**Clock.** `frame::Fixed { step, seed }` is a resource of the run. With it every frame lasts `step`, no gamepad is opened, packages are waited for and shown in the order asked, and each frame waits for the
scripts' answer to the last one. The seed goes to the world's scripts; eyes and animators have fixed seeds already. Time 0 is when everything is loaded; after frame n it is n / rate. The same
scenario gives the same log byte for byte on one PC. Pictures are not promised to. Without a node only: network, voice and hub stay on the wall clock.

**Scenario:** TOML, unknown keys are errors.

    avatars = ["eyes"]        # generated: lean, bloated, eyes; or paths of .civpkg files, which need `key`
    copies = 4
    world = "test"            # or a path; without it a flat ground
    size = [640, 360]
    rate = 60                 # frames a second
    seed = 1
    limit = 60                # simulated seconds
    pictures = [14.0]         # at these times
    steps = [
        { wait = 14 },
        { walk = { before = 2, away = 1.5 } },
        { turn = { towards = 2 } },
        { picture = "near" },
        "jump",
    ]

A step is a word or a table with one key, its name. They run one after the other; one that can't be done (a walk that is blocked) fails the run. Paths are relative to the current folder. Avatars are
numbered from 1 in the grid's order; 1 is the player's. Later parts add keys and steps, never change one: part 2 `expect`; part 3 `cameras`, `diffs`, `video`; part 4 the steps `menu`, `dial`, `resize`,
`minimise`, `restore`, `restart` and the settings.

**Run folder:** `target/play/<scenario's name>`, or `--out`: `log.jsonl` and pictures `<frame>-<name>.png`.

**Log:** JSON lines. The first says what was played: `{"format":1,"scenario":"eyes","rate":60,"seed":1,"avatars":["eyes", ...]}`. Every other one has frame `f`, seconds `t` and `who` (`player`, `avatar 2`,
`step 3`, `input`, `scripts`, `menu`, `client`), and is one of two:

- a value, when it changes: `{"f":846,"t":14.1,"who":"avatar 2","key":"lids","value":0.4}`. Numbers have a tolerance per key: one is written when it is further than that from the one written last,
  rounded to the tolerance's digits. Between two lines a value is within its tolerance of the first. `value` is a number, a word, a list of numbers or null.
- an event, always: `{"f":846,"t":14.1,"who":"avatar 2","event":"blink"}`, with further fields of its own.

New knowledge is a new key or event, not a new format. What costs much per frame (the lowest skinned point) will be written only for scenarios that ask. No line has wall times, paths or addresses.

**Reading:** `play query <run folder>` prints a summary, with filters (`avatar=2 blink`, `changed 1.0..1.2`) the lines asked for.

**Expectations (part 2) are checked after the run, on the log and the pictures**, not in the frame loop: a failed one can be looked at by playing again with pictures around its time, since a run repeats.

## Consequences

- Sessions see what moved and why without the owner's PC or focus. The log says what the client's state is, pictures what is drawn: a check of drawing needs both.
- Whoever adds a clock, a thread whose answer matters or randomness to the client has to ask for `Fixed`; the test that plays twice finds most of it.
- winit's key events can't be made outside winit: keys and mouse have a type of our own behind the window's handler. Typing on the start screen is not in it.
- Scenarios with a node need a clock for the network first; not planned.
