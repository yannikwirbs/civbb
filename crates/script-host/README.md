# civbb-script-host

Runs the Wasm module made from a world's scripts (ADR 0278, ADR 0276). The module is untrusted: it gets the imports of
`civbb:world@0` (listed in `api.txt`), a scene of objects with local transforms, one memory, and fuel and time for
every call. One that traps or passes a limit is stopped for good. Engine crate: depends only on `civbb-format` and
`civbb-core` (whose `math` it uses), and on wasmtime.

- `lib`: `Host` (engine settings, `Limits`, loading and checking a module).
- `actor`: one running module: `start`, `update`, the frame's input, the log, `Stop`.
- `api`: the imports, one table. After a change rewrite `api.txt` with `CIVBB_BLESS=1`.
- `scene`: the objects and their world values, computed as Unity does.
- `components`: what components, assets and sounds scripts read and change (ADR 0291).
- `cache`: compiled modules kept in a folder of the user's.

`cargo bench -p civbb-script-host --bench calls` prints what the calls cost; the fuzz target is `script_module`.
