# civbb-client

The client (design doc §5). Glue crate: wires `anim`, `dynamics`, `core` and `render` together; nothing depends on
it.

- `start` and `main.rs`: `civbb-client [--xr] [--data <dir>]` opens the start screen (ADR 0229): sign in at a hub, open an instance or enter
  an invite link, copy a link, leave. Escape or the menu's entry "Instance" shows the page in an instance. The account's key, `device.key`,
  is in the data folder (`%LOCALAPPDATA%\CIVBB\client`, elsewhere `~/.local/share/civbb/client`); whoever has it has the account.
  `crates/hub/README.md` says how to try it on one PC.
- `island`: `Model`, an avatar's systems compiled once and shared, and `Island`, one avatar's running state.
  `Island::step` runs design doc §5 step 5 in order: last frame's contact values into their animator parameters,
  the animator (pose written to node transforms and activity), constraints, full-body IK, bone dynamics, then world
  placements and activity, each timed into `civbb_core::Counters`.
- `frame`: `step` runs every island as its own rayon job, then the cross-avatar contact pass (step 6) once.
- `bench` and `main.rs`: `civbb-client bench [--avatars N] [--threads T,T..] [--frames F] [--warmup W]
  [--avatar lean|bloated | --package <package.civpkg> --key <public-key-file>]` steps N corpus avatars (or a verified
  runtime package's) at each worker count and prints JSON: wall ms per frame (mean,
  p50, p99), ms per avatar, speedup over the first run, and CPU ms per avatar by system. Avatars stand on a 1 m grid,
  sway so their chains move, and flip one parameter every 30 frames. Run it with
  `cargo run --release -p civbb-client -- bench`.
- `view` and `main.rs`: `civbb-client view [<package.civpkg> --key <public-key-file> | --avatar lean|bloated]
  [--copies N] [--frames F] [--warmup W]` opens a window with N copies of a verified runtime package (make one from glTF or VRM
  with `civbb build`) or a corpus avatar in a grid, animator and dynamics running, skinned and drawn by
  `civbb-render`. Drag to orbit, with the right button to move the view up and down, scroll to zoom. The title shows CPU time per frame (without waiting for vsync and
  the GPU), the avatar systems' share and GPU time; `--frames` exits after W + F frames (default W 60), prints
  those numbers for the last F and fails on validation errors. PNG and JPEG textures are decoded with `image`; KTX2 is checked, then transcoded to BC7 by the pure-Rust
  `basisu` crate, in `civbb-texture` (ADR 0029).
- `measure` and `main.rs`: `civbb-client measure <package.civpkg> --key <public-key-file> [--avatars N] [--frames F]
  [--warmup W]` runs `bench` on one worker and the viewer's frames offscreen (`view::run_headless`, no GPU numbers
  without a device) and prints `civbb_format::cost::Measured` as JSON for `civbb build --measure`. Release builds
  only.
- `net`: the network thread (`Link`, QUIC on its own Tokio runtime) and the `Network` resource, whose system sends
  the player's pose at 30 Hz and applies what arrived; `view --connect <host:port> --cert <node.der>` (or `--ticket <file>`, from a hub, ADR 0204) joins a node
  (ADR 0140). `net::fetch` gets others' avatars that `--cache` lacks from a hub (`--hub <https://...> --account <key-file>`, ADR 0210) and keeps them up to `--cache-limit` GiB (ADR 0221).
- `unpacked` (ADR 0252): a package's textures are unpacked on several threads; those transcoded from KTX2 are kept in
  `<cache>/unpacked`, as much again as the limit of the packages. `cache.rs` is the on-disk cache of both.
- `voice`: the voice thread (ADR 0161): microphone to node, others to the mixer. `view --connect ... --voice push|open` also
  opens the microphone; T talks, or mutes an open one, as a controller's talk button does. Others are always heard.
  What the microphone gives loses echo and noise first and is raised if quiet (ADR 0187); the menu switches each part.
- `microphone`: the icon that says whether the microphone is on (ADR 0170).
- `hearing`: what the player wants to hear (ADR 0172): the volume of everything and of each player, mute, earmuffs, and the
  output device. `menu/voice.rs` is the menu's page for that, `talking` the mark above whoever talks.
- `sounds`: the avatars' audio sources (ADR 0169): `sounds/sources.rs` tracks in each island step what plays, a system picks
  what is heard within the limits, a thread decodes it into the mixer. `view --avatar-sounds 0` turns them off.
- `settings`: what the player sets and the avatars' `saved` parameters, kept in `settings.json` in `data::folder()` or `--data <dir>`
  (ADR 0230).

Decisions are in ADRs 0020, 0024, 0032, 0140, 0161, 0169, 0170, 0172, 0210, 0229 and 0230.
