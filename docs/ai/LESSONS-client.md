# Lessons: the client: input, menu, VR session and headset checks

Read before working in `civbb-client` or `civbb-xr`.

- OpenXR on this PC: SteamVR is the active runtime, no headset. With `CIVBB_OPENXR_LOADER` set to SteamVR's
  `bin/win64/openxr_loader.dll`, instance creation starts SteamVR and then either reports no headset after ~10 s or
  blocks ~65 s and fails with ERROR_RUNTIME_FAILURE: give such runs a timeout over 90 s. Without the variable the
  loader is not found and nothing starts (the gate's case).
- `openxr`'s `locate_views` (and space locations) fill an invalid orientation with the all-zero quaternion and an
  invalid position with zeros: check the state flags before using a pose (`Frames::views` returns `None` without
  ORIENTATION_VALID); a zero quaternion handed to `xrEndFrame` is XR_ERROR_POSE_INVALID.
- A bevy system with more than 7 parameters fails clippy's `too_many_arguments` under `-D warnings`: group related
  ones into a tuple parameter (`(world, rules): (Res<WorldMesh>, Res<WorldRules>)`) instead of an `allow`. A tuple of four `Option<Res..>`s trips `type_complexity`: spread them over the tuples, three at most.
- Tracking-space devices from the headset have the half turn of ADR 0124 in their rotation: a device rotation of
  identity is an OpenXR head facing +Z, backwards. Build test head poses in the play space (orientation identity =
  looking ahead, -Z), not from rest bone rotations, or heading-based logic (the VR body follow) turns the body.
- `Input::forward`/`right` are rewritten by the viewer each frame and sources (`Pad::apply`, `vr_system`) add onto
  them, clamped: a runtime test that steps many frames without resetting them accumulates the stick to full
  deflection on both axes.
- `vr_system` runs before `trackers_system` in `PosesIn`: values it derives from the calibration (`Player::vr`,
  `Input::height`, the stage ratio's use in room scale) see a calibration made this frame only on the next frame.
  Assert them after a second step.
- `render_thread::Message::Frame` carries a `Box<Snapshot>`: clippy's `large_enum_variant` (over 200 bytes) fires as
  soon as `Snapshot` grows by a few fields. Snapshots are boxed once and recycled (`Viewer::free`, `Handed`), so
  boxing costs no allocation per frame; keep new snapshot fields inside them, not in the message.
- Headset checks: on a Quest through SteamVR (ALVR or Link) the left Touch menu button opens SteamVR's dashboard and
  never reaches the app; the right one is the Quest's system button. Never bind an app action to either (ADR 0143).
  The `lean` avatar has capsule hands without fingers: use a built Unity export (e.g. Taro) to see hands and finger
  tracking. A running `civbb-client.exe` locks `target/release/civbb-client.exe`: a release rebuild then ends in
  "Access is denied (os error 5)" while `tail` still exits 0; close the viewer first.
- A menu list that changes while it is open shifts the controls under the pointer: fix it when it opens, and put controls that
  come and go last (#225).
- `menu_system` already has `ResMut<Input>` through `voice::Controls` (`controls.input`): a second one compiles, but bevy panics at
  the first frame (B0002). A node forwards voices only to clients that have sent a pose: a test listener sends one first.
- Freeing 100 MB takes tens of milliseconds on Windows: drop packages off the frame thread (`package::free`, #249).
- To look at a scene without a window: a temporary test in `gpu.rs` with `Renderer::headless`, `draw` and `read_last`. A new `Gpu` per
  `Runtime` (entity keys repeat between worlds and `draw.rs` panics), and set `Camera::fov_y`, or the image is black (#298).
- Tests with several clients: wait for a state in every client before the next key press; one may still have the old state and ignore
  the key (#298).
- `Island::place` panics before the island's first step, `Island::part` doesn't (#299).
- A new entry in the menu's root or on its Items page shifts the sector numbers that tests press (#299).
- A new setting: see "Kept settings" in STATE.md. A test that builds a `view::Config` sets `kept: None` or uses a folder of its own, never
  `data::folder()` (#306).
- Keys of avatars start again in a new world: whatever is held by key across worlds (`Gpu::sync`) has to compare the package too (#307).
- A test of the start screen that answers `Ready` has to press `Act::Open` (or join) first: without `going` the answer counts for nothing, and
  pictures silently show the page before (#308).
- A player who stands on the floor never has exactly the same position twice (y changes by about 1e-8): compare with a tolerance (#308).
- The menu's voice page is called "Voice (reconnecting)" or "(disconnected)" where a test's link goes nowhere: look for it by the start of its name (#322).
- Tests with a real hub have one address for all their players, of which the hub takes 100 requests at once and 10 a second after that. A deed on
  the moderators' pages costs five: "Too often: wait a little." in a long test means a pause, not a bug (#318).
- A root entry of the menu that needs a network shifts the sectors of tests with a network only (toys, voice_controls) (#327). One on the Safety page also shifts `tests/nameplates.rs` (#329): `grep "root - 1"`.
- A speaker keeps the last gain it was given: to silence somebody, pass gain 0 to `Voice::place`, don't leave them out (#327).
- `Runtime::step` runs `remote::sync` after the schedule: what a system decides about islands holds from the same frame's end (#327).
- A block in an instance that the blocker opened puts the other one out of it: a test of two who both stay joined needs a third account as
  the owner (#326).
- Tests that fill in remote players by hand over a link that goes nowhere: step until the link has given up (that clears `net.players`) before
  inserting them, and push poses at `Network::server_time()`, or they are extrapolated far away (#328).
- Start screen tests: `Player::wait_inside` returns only while the start page is closed (`start.open(false)`), and all players share one address at the hub: one
  more request per page can make a long test fail with "too often" (`breathe()` in `tests/start/rule.rs`) (#330).
- `type_complexity` also trips on a tuple of three `Option<Res..>` when one of them is `ResMut<Overlay>`: two per tuple there (#300).
- One more parameter on a Bevy system can trip clippy's `too_many_arguments`, which `cargo check` does not show: put it into a tuple with another or into the
  system's `Local` struct (#94).
- A client test that reaches for something needs `Player.view = View::First` (the default is `Orbit`) and an avatar with a `viewpoint`: `Document::default()` has 0,
  so its size is 0 and its hands reach nothing (#261).
- `Island::matrix` panics before the island's first step, its world placements are empty: step once before asking where a node is (#341). Also in the first call of a driven run, at frame 0 (#381).
- The test world's role names nodes (its station's): a test that cuts its hierarchy short has to reset the role, or `Station::all` panics (#342).
- Q, R and the grip are shared by toys, pickups and hair, one system after the other: each has to ask whether the hand is full with any of the others' before it takes, and
  the press that lets go of one must not take another. A test per pair, or a hand ends up holding two things (#349).
- At a desk one button stands for both hands: say which hand it means, and test with both hands full (#349).
- Scripts answer a frame or more late. Where the client overrides what they wrote (a held object's place), say for each answer whether it was written before or after the
  client's change: `Drop()` followed by setting the position in one method has to end at that position (#349).
- What must sit on something that scripts move is placed in `Step::CommandApply` (after `Scripts`, before `Avatars`) from `Island::put`; `Island::world` and `matrix` are the last frame's until the
  island's step. Whoever moves the player there also sets island, camera and play space again (`player::place`, `vr::set_stage`) (#337).
- Two features that each move the player or a node can feed each other: a chair in the own hand carries the sitter, who carries the hand, and both fly off. For everything that carries, ask what happens
  if it carries itself (#337, #349).
- `remote::online` in the client's tests wants a package with a content id: `remote::lean()`, not one made with `Package::new` (#337).
- A DualSense never reaches gilrs on the owner's PC: Windows.Gaming.Input lists no controller, by cable or Bluetooth, though Windows' own test page shows it by cable. Its raw HID reports are there: `0x01` over USB,
  `0x31` over Bluetooth, which that page doesn't read either (#195).
- To see a viewer window without the owner: `PrintWindow` with flag 2 from a PowerShell script takes the Vulkan picture of that window only, also when others cover it. Look at a new overlay that way before handing it over.
- A pose judged from frames half a second apart hides what lies between: a stand-up of 0.25 s showed only at 10 frames a second (#374).
- winit's `KeyEvent` can't be built outside winit: whatever takes input takes `view::Happened`, and a new key goes into `Viewer::key`, or driven runs don't have it (#381).
- Whoever adds a thread whose answer matters, a clock or randomness to the client asks for `frame::Fixed`, or two driven runs differ (#381).
- `IslandSnapshot` entries go by position and are reused: next frame one may show another island, even of the same package. Whatever an entry keeps from the last frame (`painted`) is thrown away when key or package differ; a count alone is not enough (#351).
- Play's log: a key that stops applying is written as null, not left at its last value: whoever reads the log takes the last line as still true (#381).
- `watching` in `tests/pickups.rs` reads properties 23 and 24 of every object it hears of: an event on a node that is no pickup stops the whole module, and the test only sees an event that was never logged. Use a module that logs the event's number alone there, and look at `Scripts::trouble()` when an event is missing (#349).
- Tests name the test world's nodes by their fixed numbers (turntable 3, button 4, cap 5, remote 6, stand 7), never by `nodes.len() - n`: new nodes go at the end, and a branch beside it breaks without a merge conflict (#349, #381).
- A tool that clears its output folder deletes only names it writes itself, never by `*.png`: `--out` may point at somebody's pictures (#381).
- So `play` deletes `diffs.jsonl`, the log, and the plain file names that `client` events of that log have as `file`. An event says `file` only once the file is written (else another key, here `unwritten`), and a run fails where a film's file is still there: `ffmpeg -y` and `File::create` write over the user's (#381). So do pictures; check before `clear`, not after (#401).
- An island that `sync` spawns gets its flags in the next frame: a test that waits for it steps once more before it looks (#352).
- The settings' writer takes null as "no change": a setting that can be taken back needs a written value for none (`eye_height: 0`, #380).
- Platform parameters are in play's log by their document names (`param platform/gesture_left`, not `GestureLeft`): take `Platform::name()` in tests, the full key in scenarios (#381).
- Built-in idle, walk, crouch and prone come from `defaults::apply`, which only runs when a package is loaded, and only for a humanoid with muscle frames. An avatar made with `Package::new` or `named` changes `posture` but no pixel: derive the frames and apply the defaults first (#381; scenarios do that themselves).
- A menu button pressed for one frame is too short: an emote layer that first goes to a "Prepare" state finds the parameter back at 0 and waits there (Cokoro's seated emotes need about 0.6 s, #387). The scenario step `menu` holds a button 0.5 s; with raw `mouse` steps use `hold`, a `wait`, `release`.
- ALVR tells hand joints with controllers in the hands too, and a right controller at rest (all zero) with tracked hands: neither joints nor `fingers` alone says what the player holds (#174). `hands::Felt` decides (ADR 0323): a silent controller beside joints seen open is none; read triggers through `hands::Headset`, not `HeadsetPoses`.
- OpenXR on the owner's PC needs `openxr_loader.dll` beside the client; `target/release` has a copy from the zip, which a clean takes away (#174).
- A driven run whose menu has to be the one of a window needs `Config::sounds`: without it there is no Voice page and the sectors shift (#390).
- To try the real window without the owner's keyboard: `PostMessageW` with `WM_KEYDOWN`, `WM_KEYUP` (scan code in bits 16 to 23) and `WM_CLOSE` to the viewer's own window reaches winit without the focus; raw mouse
  movement does not work that way. `subprocess.Popen` needs the exe's absolute path (#390).
- Copy a resource into the snapshot by taking it apart with a full pattern without `..`: two fields of `Overlay` (the note, a moderator's mute) were lost without a word in a copy field by field (#389).
- A test that reads `Overlay` doesn't show that something is drawn: read `Snapshot.overlay` (after `extract_to_snapshot()`) or compare pictures (#389).
- VR tests that put things at world positions: the body stands the viewpoint's z behind the headset, so put the head that far forward (`lean`: 8.3 cm in user metres). Moving the play space's origin
  also invalidates saved tracker offsets (#174).
- ALVR's switch from controllers to bare hands is about 0.1 s of nothing, then curled joints: a flag like "seen open" must not survive a gap (#174).
- A run played again and compared with the first needs the first one's length given to it: whatever keeps a run going (late pictures, diffs) may be dropped in the second (#381).
- `Viewer::frame` makes a new `Camera` each frame, a test's `Runtime` keeps its own: what reads `Camera::stage` before `stage_system` worked in every test and never in the headset. Test what a headset's hand
  points at in the viewer too (`tests/recording.rs`) (#174).
- After a change to seats, turning or walking a headset recording goes elsewhere from that point on: judge what comes later with the change switched off (#174).
- A write that used to overwrite and can now refuse: check every caller that ignores the failure; `play`'s second run turned a refusal into "went differently" (#401).
- File names compared as strings but opened on Windows differ in case: test one such name for each rule that deletes or refuses (#401).
- The point of a box nearest to a ray can lie inside the wall the thing is mounted in: a sight check must ignore hits inside the thing's own box (#402).
- Quest's tracking through ALVR snaps the thumb's base joint by about 30 degrees between two directions in one frame (99 times in 100 s): the jump is in the data, not in our muscles (#174). `hands::steady` limits its speed (ADR 0332); a one euro filter lets such a jump through, because it is fast.
