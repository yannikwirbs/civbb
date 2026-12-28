# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.6 Voice (https://github.com/yannikwirbs/civbb/milestones); M1.4 is open for the owner's headset
recheck (#174) only.

## Next

The full review of 2026-12-23 is checked and filed: `docs/ai/reviews/2026-12-full-review.md` has the table. All its high findings
about hostile clients and avatars are fixed. The proving tests of the open ones are patches in `scratch/review/`.

**For the owner: #202**, the first meeting over the internet, now with the toy box: people make, take, hand over and wear things (#298, #299), and some of them change what one sees or lay an image over it (#300), and hands grab hair, tails and skirts (#261).
`cargo xtask pack` after a push writes the zip, its `README.txt` is the guide (ADR 0181). Wire 9 and format 41 are new: everybody needs the
same new zip, and packages built before have to be built again. Nothing else should be built on voice, eyes or the mirror before somebody has heard and seen them.

**Then #109** (pose states), for a session of its own, not for workers: rendering each state from rest comes first (its last comment); Yumeka is red from
`VelocityX=1` on because the states stack. #110 is closed (ADR 0274: glass writes depth).
**Phase 2 may start: #339** (script host), then #340 (compiler). The spike #213 is closed: read ADR 0276 first. Its code is in `scratch/213/` of the main checkout (`part2b.md`, `emit/`, `run-wasm/`;
run them with .NET's `TieredCompilation` off, else timings are wrong), the sources in `corpus/local/udonsharp/`. #339 needs its ADR on the interface (WIT or flat imports) before a worker gets it. Nothing else is prepared; #127 (events) needs the script host first, #228 (VRAM budget) needs a number that asks for it. #242 waits for an avatar that needs it. #270, #260 and #238
are closed (ADRs 0261 to 0263): FX has VRChat's default mask, Unity has a menu entry that exports and compiles, and curves drive audio sources. A project without the SDK, with
all packages imported, is `scratch/217/nosdk` in the worktree `slot-b`; `scratch/217/export.sh` and `diff.py` export and compare (absolute paths).
`pipeline/tests/unity_dialect.rs` is at 954 of 1,000 lines: split it before the next test.
#300 is closed with all three parts (ADRs 0253, 0255, 0257). The effects' pass is still to be measured at headset resolution (no flag of the viewer switches it on).
#205 (loading) is closed: 13 avatars show in 0.7 s from a warm cache (ADR 0252).
#204 (safety) is closed with all its parts. `client/src/view.rs` is at 992 of 1,000 lines, `node/src/things.rs`
at 974, `node/src/instance.rs` at 946: split them before adding there. #276 waits for somebody new to get from a link to a friend without a command line; uploading has its page now (#338, ADR 0273). Avatar fidelity: #270 (check first what runs without the SDK). #280 stays open for its median: gates on main with ADR 0238 so far 157, 69, 115,
98, 87, 126 (beside a parity run), 91, 95, 99, 59, 101, 148 (beside parity and two workers), 104, 130 and 96 s (these partly beside workers' builds) (before: 150 s); session 78: 67, 74 and 178 s (beside release builds); session 79: 158 s (beside a worker) and 176 s (beside parity); session 80: 200 s (beside a worker) and 58 s; session 81: 92 and 141 s (beside a worker, after a format change); session 84: 177, 222 and 159 s (beside workers, parity or release builds). #61 (pipeline cache) has no number that asks for it.

#97 waits for a project from the owner, from 2026-12-29 (see Blockers).

Sprints (ADRs 0160, 0164): build folders are on `G:/civbb-target`, linked as `target`; `tools/slot.sh <name>` prepares a worktree (a
cherry-pick with a code map conflict needs `--merged`). Warm: `slot-a`, `slot-b`, `slot-c`, `agent-ae9c33efb857f5762`, `agent-aaeebd69debd2ba2e`
(all their work is on `main` as of session 88, so `--merged` is safe; it goes before the name). Run the gate and `tools/parity.sh` side by side, then compare every view, not the
summary only (`python scratch/cmp_parity.py <old run> <new run>`). Scratch files go into `scratch/` of the repo, never under `target/` (each write there asks the owner).

Two viewers on one PC: `civbb-node serve --listen 127.0.0.1:7777 --flight --cert <dir>/node.der`, then `civbb-client view <pkg> --key
<key>.pub --world --connect localhost:7777 --cert <dir>/node.der --cache <dir>/cache` (and `--avatar lean` for the second;
`--trackers 10` gives scripted motion, `--walk R,F,S` walks). After a change to what the node relays, run the load test alone
(`docs/load-test.md`; `--speakers N` adds voice). A change of the wire needs a new `protocol::VERSION`; the gate says so.

No performance work in Phase 1 without a number from the gate scene that asks for it (ADR 0150): 39 real avatars take
0.56 ms of CPU and 0.98 ms of GPU at headset resolution (#209, `view ... --offscreen 4128x2208 --frames N`).

## Now

- The hub has instance types, kick, ban, lock (ADR 0226), friends' presence (ADR 0228) and removes accounts from nodes (ADR 0223). The client's
  start screen signs in, opens, enters and leaves instances (ADR 0229); friends have their pages there (ADR 0239), and so has the choice of
  the avatar (ADR 0240); owners and moderators have theirs (ADR 0243). Update nodes together with the hub.
- M1.1 to M1.3 code done (#195 open in M1.3). M1.4 code done, waiting for the owner. M1.5 done.
- The December review (`docs/ai/reviews/2026-12-review.md`) reordered Phase 1: ADRs 0149 to 0151, issues #201 to #212.
- Direction (ADRs 0152, 0153): creators compile, the hub checks and signs; spikes #213 (UdonSharp, done, ADR 0276) and #214 (Quest) come
  before Phases 2 and 3 are split; in M1.8, #217, #97 and #109 come first. No VRChat SDK on our side, no
  new recordings from it (ADR 0155).
- After any change to materials, dynamics or the renderer: `tools/parity.sh --against <last run> <out dir>` (~1 min with
  a warm texture cache). The ADR 0084 table must not regress; Yumeka's rest worst view is 0.1178, 0.0022 under red.
  Last full run: `corpus/local/unity-ref/scores/s87-110-depth`. Blackbird's wings (states 14 to 16) are scored against `unity-ref/before-mask`, where its PhysBones ran (#107).
- `X` cycles floor poses (ADR 0119) and the menu has a locomotion page (ADR 0121): tested, never looked at in a window.

## Blockers and needs-user

- **#202, the first meeting:** `cargo xtask pack`, then HOSTING in the zip's `README.txt` with a friend on another network. Does the
  firewall ask, is the guide enough? Answer `y` to "In the headset?" once, to check the loader with SteamVR.
- **#97, from 2026-12-29 (ask then, not before):** there is no project with Modular Avatar or VRCFury to develop it in. The owner looks at making
  one: a new avatar project in the Creator Companion with both tools and an avatar wearing an outfit that uses them. It would serve
  #207 too. Blocked until its path is known; ADR 0155 rules out our own SDK project.
- **A copy of `corpus/local`** (Unity references, avatars, the signing key) on another drive: it exists once, and git ignores it.
- **#207**: one to three avatar projects as people really wear them, in `corpus/local/worn/`.
- **By ear and eye** (after `cargo build --release -p civbb-client -p civbb-node`; a real microphone as Windows' default input,
  headphones, Windows' spatial sound off). Node: `target/release/civbb-node serve --listen 127.0.0.1:7777 --flight --cert
  target/node.der`. Two viewers: `target/release/civbb-client view <pkg> --key <key.pub> --world --connect localhost:7777 --cert
  target/node.der --voice push` (T talks).
  - Joining (#218): everyone stands on a ring facing the middle; nobody slides in.
  - Voice (#222, #223): turn while the other talks; walk from 1 m to past 25 m: it fades without a cut. Is 10 m loud enough
    (`Falloff::default()`, `near`)? Switch Windows' default devices while someone talks.
  - Microphone processing (#224), alone, on speakers: `cargo test --release -p civbb-audio --test all by_hand -- --ignored
    --nocapture` records 25 s: speak and type, be quiet from 10 to 18 s while a voice plays, speak again. Compare
    `scratch/microphone-before.wav` and `-after.wav`. With a second person and `--voice open`, one on speakers: does the other
    hear themselves, are words swallowed when both talk? On headphones: is the start of a sentence cut? Toggles: Voice, Microphone.
  - Reconnecting (#203): pull one side's Wi-Fi for a minute: after about 10 s the title says "reconnecting", 5 s later the others
    vanish; back on, within 15 s you are in the same spot, seen and heard. For the other side (#267) you stand still, then go on under the same
    number, still muted if they muted you; after about 30 s away you vanish and come back under a new number, still muted. Stop the node for half a minute and start it again:
    everyone returns by themselves. Let a PC or headset sleep while in an instance. Is the menu's "Voice (reconnecting)" enough in VR?
  - Materials and mirrored parts (#251, #253): AliciaSolid's face is lit, Seed-san's clothes show folds, VRM_COKORO's yellow glows
    less. An accessory mirrored by scale X = -1 with a single-sided material looks as in Unity, and its PhysBones hang and swing like
    its twin's (#254). A PhysBone part hidden by scale 0 comes back in its rest shape.
  - Avatar sounds (#226): `target/release/civbb-client view scratch/kohzie.civpkg --key corpus/local/unity-ref/key.pub`:
    one sound as it appears, `--copies 4` for several, `--avatar-sounds 0` for none. Loud enough beside a voice?
  - Doppler (#237), with an avatar that has looping music at Doppler Level 1 or more: another player runs or flies closely past: the pitch
    glides down without steps. Your own music stays steady while you walk, run and teleport; no chirp from swinging the camera.
  - Eyes (#178): `view <a package with eyes> --key <key.pub> --copies 4`: they blink at different times; from within 4 m in
    front of one its eyes follow you.
  - VR talk button (#230): add `--xr`; hold left X: the icon low on the left turns green. `--voice open`: X mutes. Is the icon
    single, sharp and out of the way?
  - Voice page, moving mouths, mark above talkers (#225): six steps in #202's last comment.
  - Whistle (#231): over a line with some loss whistle up and down for 10 s, then talk normally and loudly; also walk into range of
    someone already whistling. No blast, and first words not held back?
  - Mirror (#206): `view scratch/kohzie.civpkg --key corpus/local/unity-ref/key.pub --copies 4 --world`: V, then M: your
    avatar with its head, 3 m ahead; walk through it, M again. With `--xr`: menu, Locomotion, Mirror: right depth, single and
    steady? Head there, but still hidden when you look down? Face sharp from 1 to 2 m (else raise `mirror::SCALE`)?
  - Stalled line (#236, #240): while someone talks, switch the Wi-Fi of one side off for 2 to 4 s: heard again at once, no exit.
  - Minimise (#247): `civbb-client view --avatar lean --world`, minimise: the CPU load falls to a fraction of a core, and restoring
    shows the picture at once. While connected hold T and minimise: the others stop hearing you, and you don't freeze or
    leave for them. Resize quickly and minimise in the middle of it: the client stays open.
  - World's edge and seats (#248): run off the edge: after 2 s you stand near the middle, and others see you appear there. X, then E
    at the bench: a normal seat. Fly (F), sit down, get up: you stand.
  - In the headset (#247, #248): lying on your back and bending far down before the mirror the avatar doesn't spin; Seated, then My
    height keeps the view; hands close to the face stay visible with a small and a large avatar; with the headset off for a
    minute while someone joins, voices go on.
  - Toy box (#298, #299), with the new zip: eight steps in #298's last comment, then wearing in #299's: Items, Party hat, take it (Q or R),
    Items, Wear, "Put on what I hold"; look in the mirror, turn the dials, let somebody with an avatar of another size look.
  - Start screen (#307): `civbb-client` without arguments, and a second one with `--data out/ben`; the steps are in `crates/hub/README.md`. Make an account with
    an invite code, open an instance, Escape, copy the link, follow it with the other, leave. Are the words clear? With `--xr`: the panel, the trigger, "Paste".
    Not tried yet in a window, in a headset or from the packed zip.
  - Friends (#308): the paragraph "Friends" in `crates/hub/README.md` with two clients: ask, accept, go there, hide. With `--xr` the same pages on the panel.
  - Choosing the avatar (#308): `civbb upload` two avatars, then the paragraph "Avatars" in `crates/hub/README.md`: choose one, go in, change it inside while
    a second client watches, restart: still worn. How long does the first load take? With `--xr` on the panel.
  - Names (#322): update the hub too. Two accounts in one instance; menu, Voice, Players: the other's name in place of "Player N".
  - Moderators (#318), two or three accounts in an instance: Escape, "People here": make a friend a moderator; the friend opens the page and mutes, kicks, bans,
    lets back in, locks. With `--xr`: do the rows of buttons fit on the panel?
  - Dressing others (#316, new zip, node too): hold a hat, menu, Items, Wear, Others, the other player: ask, let the other allow it, put it on, withdraw.
    Do the labels read well on the ring, is a page of eight still easy to hit?
  - Safety (#327; two accounts, a friend and a stranger in an instance): P: the stranger vanishes and goes silent, P again: back. Menu, Voice, Players, a
    player, "Hide avatar": a stand-in that still moves. Menu, Safety, "Who touches me", restart: kept. With `--xr`: is Safety quick enough to reach?
  - Blocking (#326; three accounts, two of them in the third one's instance): menu, Voice, Players, a name, "Block", "Yes, block": each loses the other.
    Start screen, Friends, "Blocked", the name, "Lift the block": both are back. With `--xr`: do the button "Yes, block NAME" and its text fit on the panel?
  - Personal space (#329): menu, Safety, "Personal space", Distance about 1 m, and walk up to each other: the other one and what it holds or wears dissolve
    between 1 m and 0.7 m, in the headset too. Does the pattern of pixels look acceptable close by? "Friends too" needs a friend there. Restart: kept.
  - Who has blocked the owner (#330, ADR 0249; hub and client new together): a visitor blocks the instance's owner; the owner's "People here" shows them as "here a
    moment ago", and "Kick" puts them out.
  - Emotes (#151, ADR 0250), any avatar with an emote menu (Cokoro, Inuinu, KohzieBoi, Tessakuchan), standing and seated: wave, clap, point, cheer, dance, sad kick, backflip,
    die and getting up; seated also drum, laugh, disbelief, disapprove, shake fist. Nobody has seen them yet. Should "disapprove" stretch out the index finger?
  - Names over heads (#328): readable close by, at 10 m and in the headset, single and steady there? They fade out from 15 to 20 m. Menu, Safety, "Names" off, restart: still off.
  - Colour toggles (#321): export a lilToon or Poiyomi avatar with a colour toggle or dial again: the shaded side changes with the lit one. No avatar in
    `corpus/local` shows it, so only tests have seen it.
  - Kept things (#317, #155, #319): wear a hat, turn its dials, take it off, restart, put it on: as before. With a gamepad: menu, Locomotion, "Snap
    turning", restart. "Reset avatar" there undoes toggles. In the headset with body trackers: calibrate, restart, the body fits without calibrating.
  - Hub (#274): two accounts meet by an invite link; the steps are in `crates/hub/README.md` and `examples/visit.rs`. Then (#275) `civbb upload`
    with one account, and join with two viewers, the second with `--cache <dir> --hub <url> --account <key file>`: it shows the first one's avatar by
    itself. The second keeps it in `<dir>/from-hub`; with `--cache-limit 0.05` and several avatars that folder stays at about 50 MB and
    other files in `<dir>` stay (#289). Keep a copy of the hub's `package.key`: without it every package has to be uploaded again.
  - Sub-state machines (#278): export an avatar with toggles or gestures built from nested machines again and go through its menu. On any
    avatar change gestures quickly and watch the hands: a gesture within the 0.1 s fade of the last one now waits for its end.
  - An avatar resized by its root, and one with an outfit switched by the Mesh Renderer's checkbox (#256): export both again; size, eye
    height and hands are right, the outfit starts hidden and toggles. An animated Poiyomi or lilToon emission is as bright as in Unity (#239).
    Toggles that fade show both parts during the fade (#272).
  - Only with an eye-tracking headset (#235): an avatar without face parameters follows your eyes in the mirror and for others.
  - Things that change the view (#300, ADR 0255; new zip, everybody needs it): Items, "Dream glasses", take them, put them on: the view waves and turns its colours
    gently, for you alone. End it with O, in VR with a click of the right stick, or Items, Effects, "Stop effects"; try "Strength" at both ends. Is it bearable in
    the headset (else lower the caps in `client/src/toys/effects.rs`)? A friend who puts them on you must change nothing until you take them into your hand.
  - An item's own image (#300, ADR 0257; new zip): Items, "Star wand", take it: a ring of coloured dots in the middle of the view, half transparent, slowly turning, pulsing and
    zooming. In the headset: is it single, are size and opacity comfortable, or is an image fixed to the head unpleasant? O or a click of the right stick ends it.
    The caps are in `client/src/toys/image.rs`.
  - Hands on hair and skirts (#92, ADR 0256): export an avatar with hair, a tail or a skirt **again** (older packages don't react), two clients: stroke the other's hair,
    then your own. "Who touches me", Nobody: the others' hands no longer move yours. The first new export also tries the exporter's new code: do its notes count "hand colliders"?
  - Materials that move (#94, ADR 0260; new zip): an avatar with a lilToon emission gradient or blink, or a scrolling texture (Ostgaroa has a gradient): build it again and
    compare direction and speed with Unity in play mode.
  - Without the SDK (#217, ADR 0259): export an avatar from a project without the VRChat SDK (`tools/unity-exporter/README.md`), then crouch, lie down and walk with it.
  - The export window (#260, ADR 0261): in an avatar project with the exporter select a bone of the avatar, *Tools > CIVBB > Export avatar*: is the avatar filled in? Check, then
    Export with `civbb.exe`, then load the `.civpkg`. Nobody has seen the window yet: layout, progress, closing it while it compiles.
  - Global colliders (#332, ADR 0264), only with an avatar that has a PhysBone collider set to global: export it again; its export note counts "global colliders", and it
    pushes another avatar's hair or tail.
  - Animated sounds (#238, ADR 0263): export an avatar with a sound toggle or a volume dial again; the toggle, fade and dial are heard in the viewer.
  - Inuinu and Blackbird (#270, ADR 0262), built again: they stand and walk with their locomotion, no longer with FX's pose.
  - Loading (#205): start the viewer twice with several real avatars and `--cache <dir>`, a few seconds the first time: the second start shows them at once, and
    `<dir>/unpacked` holds files. Joining from another PC also tries the node's new address check (#262).
  - Grabbing (#261, ADR 0266; new zip, node too): in the headset close a hand at your own or a friend's hair, tail or skirt, pull, open; open with the trigger pulled: it stays so
    until grabbed again. At a desktop in first or third person look at it from within 1.5 m, Q or R, again to let go, with Shift to leave it; also with an item lying near, which has no ring while you look at somebody's hair (#336).
    Do both see the same? "Who touches me", Nobody: the other's hand comes off. Is 8 cm around the palm enough to catch a strand?
  - Who may grab (#335): an avatar with a PhysBone whose grabbing or posing is "Other" (self only or others only), exported again: the other's hand doesn't get hold of it, the own one does.
  - Outdated packages (#291, ADR 0269; hub new), after the next format version: `civbb uploads` and the start screen's avatar page mark them, and a new upload fits.
  - Flying in the test world (#161): `civbb-client view --world`, F.
  - Seats and sizes (#156, ADR 0271): `civbb-client view --world`, turn to the bench, E, then `=` and `-` while seated: the hips stay on it, small or large. With a second
    client: nobody can sit down on the other. With `--xr` too: is the view at the right height when seated?
  - Dark avatars and emission toggles (#110, ADR 0272): build a lilToon avatar again that has a brightness dial or an emission toggle: turned down, visor, rim and outline get
    dark too, and the emission goes off and on.
  - Glass (#110, ADR 0274): build an avatar with a visor or glasses in lilToon or Poiyomi again: one layer of glass, as in Unity, and nothing behind it missing.
  - Uploading (#338, ADR 0273): sign in, drop a `.civpkg` onto the window on the start page, and again in an instance with the page closed; or paste its path
    (Explorer's "Copy as path") under Avatars. Choose it, choose another, "Remove one". Does everything else go on during a long upload?
  - Blackbird (#107): no new build needed; with its wings open the feathers sag and the forearms stay up.
- **#174**: headset recheck of #196, #197 and #199 (steps in each issue's last comment); ask when the owner is around.
  Rig: Quest over ALVR into SteamVR, Touch, hand tracking, 120 Hz. #197's guesses to tune: `hands::WRIST_FROM_GRIP` and
  the hand axes. `taro.civpkg` from `corpus/local/unity-glb/Taro.glb` has fingers, `lean` has none. Not checkable on
  this hardware: #168, #172, #175, #177.
- **#195, five minutes with the PS5 pad:** switch it on, `target/release/civbb-client view --world` (built new), click into the window, press every button; post what the terminal says
  about "gamepad" (nothing at all is an answer too). On paper gilrs knows this pad.
- #126 (Phase 4, not blocking): register a glTF vendor prefix. #211: the gate before any stranger can join.
- Optional: the power plan parks cores down to 4 % (`CPMINCORES`), so threads on idle cores wake late (ADR 0105).

## Last sessions

The newest three; `SESSIONS.md` has them all.

- 2026-12-28 (86): twenty-eighth sprint: #156 closed (worlds carry stations and eye-height limits, seats fit the avatar, ADR 0271) by a worker; #110 by the coordinator, open for two states at 0.123 (the clamped light colours lilToon's rim, matcap and outline, clips switch emissions, the second matcap, ADR 0272: Cokoro's emission toggle from 0.271 to 0.035). Parity over all 13: no view worse. No failed try. #337 filed. Next: #202 by the owner, #109.
- 2026-12-28 (87): twenty-ninth sprint: a test that missed a short state on a slow runner had CI red (fixed, reproduced first); #110 closed by the coordinator (blended materials write depth where their source says so, ADR 0274: Cokoro's last two toggles from 0.123 to 0.113, no view of 13 avatars noticeably worse); #338 filed and closed by a worker (upload and remove avatars on the start screen, ADR 0273); #213 part 1 by a worker (796 externs counted over ten projects). No failed try. Next: #202 by the owner, #213 part 2, #109.
- 2026-12-28 (88): thirtieth sprint, three issues closed: #213 (UdonSharp spike: a billiards world's scripts run as Wasm, bit-equal to .NET, from an emitter of our own, ADR 0276) by three workers, #290 (on Linux the hub's upload checker keeps only the system calls it needs, tried in WSL; systemd unit, ADR 0275) and #234 (the first page names the licences' folder) by the coordinator. #195: the client says which gamepads it sees, the owner's pad has to be tried. #339 and #340 filed, the start of Phase 2. One handoff for context, no failed try there. No parity run: nothing drawn changed. Next: #202 by the owner, #109, #339.
