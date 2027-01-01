# Things to check by hand

For the owner. Tick what works. For what doesn't, write a rough note under it: what you did, what you saw, what the terminal said. Then give the
file or the notes to a session, which turns them into issues.

The parts are in order of use: stop wherever time runs out. Part 4, the first meeting, matters most. All commands run in the repository's folder.

## 0. Prepare

- [ ] Build the programs: `cargo build --release -p civbb-client -p civbb-node -p civbb-hub -p civbb-pipeline`
- [ ] Build the zip for friends: `cargo xtask pack` (it lands in `target/pack/`)
- [ ] Headphones on, your microphone is Windows' default input, Windows' spatial sound is off.

Seven avatars and the settings of a hub and a node are in `out/checks/` since 2026-12-28. If a package is refused as too old, build it again, here Cokoro:
`target/release/civbb build corpus/local/unity-glb/Cokoro.glb --key corpus/local/unity-ref/key -o out/checks/Cokoro.civpkg`

**Setup A, a node alone** (each line in a terminal of its own):

```sh
target/release/civbb-node serve --listen 127.0.0.1:7777 --flight --cert out/checks/direct.der
target/release/civbb-client view out/checks/Cokoro.civpkg --key corpus/local/unity-ref/key.pub --world --connect localhost:7777 --cert out/checks/direct.der --voice push
target/release/civbb-client view out/checks/KohzieBoi.civpkg --key corpus/local/unity-ref/key.pub --world --connect localhost:7777 --cert out/checks/direct.der --voice push
```

**Setup B, a hub with accounts** (close setup A first, both use the same port):

```sh
target/release/civbb-node serve --config out/checks/node.toml
target/release/civbb-hub serve --config out/checks/hub.toml
target/release/civbb-hub invite --config out/checks/hub.toml
target/release/civbb-client
target/release/civbb-client --data out/ben
target/release/civbb-client --data out/cleo
```

`invite` prints a code for one new account; run it once per account. The hub's address in the client is `http://127.0.0.1:7780`.

Orbit view: drag turns, drag with the right button moves the view up and down, the wheel zooms, the left and right arrow keys move the menu aside.
Keys: Tab menu, V view, M mirror, X floor poses, E sit, F fly, `=` and `-` size, Q and R take, T talk, P friends only, O stop effects, Escape start screen.

## 1. Alone at the desk

Wait with this part: #381 lets a session check most of it by itself.

**Record instead of filming (#390):** `target/release/civbb-client view out/checks/Cokoro.civpkg --key corpus/local/unity-ref/key.pub --world --record scratch/desk`
writes what you press and do with the mouse; a session plays it again and looks at it from any side. When something looks wrong press **F9**: "mark-1" shows at the top for two
seconds. Afterwards write which mark was what, for example "mark-2: the feet sink in". Close the window to end. Not in it: gamepad, voice, other players, things to hold; for those
film with `--show-keys` as before (videos go into `scratch/videos/`).

- [ ] **The first recording (#390):** a few minutes with the command above, and F9 at something that looks wrong. Tell a session the marks.

- [ ] **PS5 pad (#195):** switch the pad on, click into the window, press every button, move both sticks. Copy what the terminal says about "gamepad"; nothing at all is an answer too.
  - 2026-12-30: nothing reacts, by cable or over Bluetooth; cause and what to do are in #195. Try again once that is built.
- [ ] With a pad that works: menu, Locomotion, "Snap turning", restart: still on (#155).
- [ ] **Emotes (#151),** with Cokoro: clap: do the hands meet, neither inside each other nor apart (#369)? (Standing: the other seven play and the next one can start 0.6 s after the last, 2026-12-31, from a scenario's log and pictures.)
- [ ] **Idle (#377):** Inuinu and Cokoro standing, third person, about 3 m away: does it look alive and calm, and do the feet stay?
- [ ] **Floor poses,** once #370 is fixed, with Blackbird: X, sitting and lying touch the floor, neither above it nor sunk in. (The keys and the menu's buttons work, 2026-12-30.)
- [ ] **Mirror (#206):** V, then M: the reflection is about as sharp as an avatar at that distance. (It appears, with the head, and one walks through it, 2026-12-30.)
- [ ] **Crouching,** once #378 is fixed, with Blackbird: C while standing still, the feet stay on the floor. (Walking, running, jumping and the wings are fine, 2026-12-30.)
- [ ] **Small and big avatars (#379),** Cokoro: `-` ten times, then `=` until she is big, each time close by: the outline is as thin or thick in proportion to the body as at normal size.
- [ ] **Long menu names (#376),** Cokoro: the pages "monitor" and "expression": every name stays in its own part of the ring and can be read.
- [ ] **Microphone (#224),** on speakers: `cargo test --release -p civbb-audio --test all by_hand -- --ignored --nocapture` records 25 s. Speak and type, be quiet from 10 to 18 s while a
  voice plays, speak again. Compare `scratch/microphone-before.wav` with `scratch/microphone-after.wav`.

- [ ] **Looking round (#371, #373):** on the bench and with X on the floor, first and third person: the mouse turns the view,
  the legs stay. C and Z: does the view go down smoothly, without making you queasy?

## 2. Two or three windows on one PC

**Setup A:**

- [ ] **Joining (#218):** everyone stands on a ring facing the middle, nobody slides in. (Four viewers joined and saw each other, 2026-12-31; ring and sliding were not judged.)
- [ ] **Voice page and mouths (#225):** talk: in the other window the mouth moves, in time, and a green disc with bars stands above the head. Menu, Voice, Players, the player: Mute, Volume. Earmuffs:
  the voice is gone at 4 m. Switch devices, unplug the chosen one and plug it in again. The icon low on the left always fits.
- [ ] **Minimise while connected (#247):** hold T and minimise: the other stops hearing you. (Minimised for 20 s one stays joined, and the picture is back at once, 2026-12-31.)
- [ ] **Seats (#156):** nobody can sit down on the other.
- [ ] **Doppler (#237),** with an avatar that has looping music: another one runs past closely, the pitch glides without steps. Your own music stays steady while you walk, run and teleport.

**Setup B:**

- [ ] **Start screen (#307):** make an account with a code, open an instance, Escape, copy the link, follow it with the second window, leave. Are the words clear?
- [ ] The first page names the folder with the licences (#234).
- [ ] **Uploading (#338):** drop a `.civpkg` from `out/checks/` onto the window, on the start page and again inside an instance; or paste its path under Avatars. Choose it, choose another, "Remove one". Does the
  rest go on during a long upload?
- [ ] **Choosing the avatar (#308, #275):** the other window sees the change by itself; after a restart it is still worn. How long does the first load take?
- [ ] **Friends (#308):** ask, accept, "Go there", hide.
- [ ] **Names (#322, #328):** the other's name stands over the head and in menu, Voice, Players. Readable close by and at 10 m, gone from 20 m. Menu, Safety, "Names" off, restart: still off.
- [ ] **Moderators (#318):** Escape, "People here": make a friend a moderator. The friend mutes, kicks, bans, lets back in, locks.
- [ ] **Safety (#327),** a friend and a stranger in an instance: P: the stranger vanishes and goes silent, P again: back. Menu, Voice, Players, a player, "Hide avatar": a stand-in that still moves. Menu, Safety,
  "Who touches me", restart: kept.
- [ ] **Blocking (#326),** two accounts in the third one's instance: menu, Voice, Players, a name, "Block", "Yes, block": each loses the other. Start screen, Friends, "Blocked", the name, "Lift the block": both are
  back.
- [ ] **Blocked owner (#330):** a visitor blocks the instance's owner. The owner's "People here" shows them as "here a moment ago", and "Kick" puts them out.
- [ ] **Personal space (#329):** menu, Safety, "Personal space", about 1 m, and walk up to each other: the other one dissolves between 1 m and 0.7 m. Does the pattern look acceptable? Restart: kept.
- [ ] **Cache limit (#289),** optional: with `--cache-limit 0.05` (steps in `crates/hub/README.md`) the folder `from-hub` stays at about 50 MB.

**From the zip** (unpack it, then `host.cmd`, and `join.cmd` for the second window):

- [ ] **Toy box (#298):** Tab, Items, the hammer: it lies in front of you with a white ring. R takes it: head up, orange side forward. R again: it sinks to the ground. Q does the same on the left.
- [ ] The duck sits on the open palm and looks forward, also in first person, orbit view and the mirror. After `=` or `-` it is at the palm again within a second.
- [ ] Handing over: the second one takes what you hold, both see an orange ring; let go, and they have it. Who joins later sees it in their hand.
- [ ] "Put away what I hold", and "Clear all", which only the host has.
- [ ] **Wearing (#299, #317):** Items, Party hat, take it, Items, Wear, "Put on what I hold". It is on the head in the mirror and doesn't cover your view. Turn the dials, "Take off". Restart, put it on: as before.
  It fits an avatar of another size.
- [ ] **Dressing others (#316):** hold a hat, Items, Wear, Others, the other player: ask, let them allow it, put it on, withdraw. Do the labels read well on the ring?
- [ ] **Dream glasses (#300):** put them on: the view waves and turns its colours gently, for you alone. O ends it. Try "Strength" at both ends. Put on you by somebody else they do nothing until you take them into your hand.
- [ ] **Star wand (#300):** a ring of coloured dots in the middle of the view, half transparent, slowly turning. O ends it.
- [ ] An item of your own, by "THINGS TO HOLD" in the zip's `README.txt`.

## 3. In the headset

Start your headset's software and SteamVR first. Easiest: `scratch\174\quests.cmd`, which hangs the list below on a board to your left and records the session (ADR 0319). By hand: `target/release/civbb-client view out/checks/Taro.civpkg --key corpus/local/unity-ref/key.pub --xr --world` (Taro has fingers).

- [ ] **Hands without calibration (#197):** right after the start, standing, they sit on the controllers. If not: how far off, and in which direction?
- [ ] Put the controllers down: with hand tracking the hands stay about where they were.
- [ ] **Thumbs (#403):** controllers down, move only your thumb in and out: the hand stays still and the thumb glides instead of jumping. Close a fist quickly: it is as quick as before.
- [ ] Crouch and stand up: the posture follows. Start seated and then stand: the view grows to full height in a few seconds.
- [ ] Menu, Locomotion, Bigger, Smaller, My height.
- [ ] **Pointing ray (#196):** open the menu (left Y): the ray starts at the right controller and the dot sits on what lights up. Close one eye, then the other: both have the panel's depth. Move quickly: does the ray lag? Point away: a ray of
  1 m without a dot. Switch the right controller off: the left one takes over.
- [ ] **Flying (#199):** menu, Locomotion, Fly; look up and push the stick: you rise. Look down: you sink.
- [ ] **Mirror (#206):** menu, Locomotion, Mirror: right depth, single and steady? Your head is there, but hidden when you look down? Face sharp from 1 to 2 m?
- [ ] Lying on your back and bending far down in front of the mirror, the avatar doesn't spin (#247). Hands close to the face stay visible (#248). Seated, then My height keeps the view.
- [ ] **Bench (#156):** in a headset, is the view at the right height when seated?
- [ ] **A button in the world (#349):** in the test world point a hand at the red post under the yellow bar, ahead to the right, and pull the trigger: a short pulse and the bar stops;
  holding the trigger does nothing more. (At the desk it works, 2026-12-30.)
- [ ] **Holding (#349):** in the test world, at the desk and in the headset: the remote on the thin stand left of the red post gets a
  ring; R or Q (the grip) takes it, the left mouse button (the trigger) stops the bar, R or Q again (opening the hand) leaves it
  hanging there. Does it sit well in the hand? It never pushes you. With two viewers: when one takes it from the other, the
  other's hand is empty.
- [ ] **Pointing (#402):** in the headset, with controllers and with bare hands: pinch at the red post and close a hand towards the remote without aiming
  carefully. Does it take and press what has the ring, and nothing when you point well past it?
- [ ] **Start screen (#307):** `target/release/civbb-client --xr` with setup B: the panel, the trigger, "Paste", and the pages for friends, avatars and moderators. Do "Yes, block NAME" and the rows of buttons fit?

With a second player (setup A or the zip, `--xr` for you):

- [ ] **Talk button (#230):** hold left X: the icon low on the left turns green. With `--voice open` X mutes. Is the icon single, sharp and out of the way?
- [ ] Voice page readable, disc above the talker a good size (#225)? Names single and steady (#328)? Safety page quick enough to reach (#327)?
- [ ] With the headset off for a minute while someone joins, voices go on (#248).
- [ ] **Things (#298):** pick one with the ray, point at it and close the hand, open to put it down. Is it in the palm? Take the hat off your head by hand (#299).
- [ ] **Dream glasses and star wand (#300):** bearable? The wand's image single, its size and opacity comfortable? A click of the right stick ends both.
- [ ] **Grabbing (#261),** with an avatar exported for part 5: close a hand at hair, a tail or a skirt, pull, open. Open with the trigger pulled: it stays so until it is grabbed again. Do both see the same? Is 8 cm around the palm enough?
- [ ] Personal space in the headset (#329).

Only with the hardware: body trackers keep their calibration over a restart (#317); an eye-tracking headset moves the eyes of an avatar without face parameters (#235).

## 4. The first meeting: a friend on another network (#202)

You need a time with them, the new zip for both, and UDP port 7777 forwarded to your PC.

**On your server instead of a PC (#194),** if you like; the guide is `docs/host-a-server.md`:

- [ ] In Pelican import `tools/docker/egg-civbb-node.json`, create a server with a port, start it: the console says `civbb-node: listening on`. Open that port for UDP in the firewalls.
- [ ] Put its `node.der` into the zip's `shared` folder and join with `join.cmd` from another network.
- [ ] Stop ends at once, not after 10 s. After a start `node.der` is the same and whoever was inside returns by themselves.

**The meeting:**

- [ ] Follow HOSTING in the zip's `README.txt`; your friend follows JOINING. Does the firewall ask? Is the guide enough? Where did either of you get stuck?
- [ ] Answer `y` to "In the headset?" once: SteamVR starts.
- [ ] **Voice (#222, #223):** turn while the other talks; walk from 1 m to past 25 m: it fades without a cut. Is it loud enough at 10 m? Switch Windows' default device while someone talks.
- [ ] **Echo (#224):** Voice, Microphone, Always on for both, one on speakers: does the other hear themselves? Are words swallowed when both talk? On headphones: is the start of a sentence cut?
- [ ] **Whistle (#231):** whistle up and down for 10 s, then talk normally and loudly. Walk into range of someone who is already whistling. No blast, no missing first words?
- [ ] **Short drop (#236, #240):** Wi-Fi off for 2 to 4 s while someone talks: heard again at once.
- [ ] **Long drop (#203, #267):** Wi-Fi off for a minute: after about 10 s the title says "reconnecting", a little later the others vanish. Back on: within 15 s you are in the same spot, seen and heard, and still muted if they had muted you.
- [ ] Stop the node for half a minute and start it again: everyone returns by themselves. Let a PC or headset sleep while inside.
- [ ] Things: hand something over, wear a hat, put one on each other.
- [ ] Safety: hide the other's avatar, "Who touches me", personal space.
- [ ] What was missing, dull or annoying? Two or three sentences are worth more than all the boxes.

## 5. With Unity: avatars exported again

Older exports lack what these need. The guide is `tools/unity-exporter/README.md`.

- [ ] **The export window (#260):** select a bone of the avatar, *Tools > CIVBB > Export avatar*: is the avatar filled in? Check, Export with `target/release/civbb.exe`, load the `.civpkg`. Look at layout and progress, and close it while it compiles.
- [ ] **Hands on hair and skirts (#92),** two windows: stroke the other's hair, then your own. The export's notes count "hand colliders". "Who touches me", Nobody: the other's hands no longer move yours.
- [ ] **Grabbing at the desk (#261, #336):** look at hair from within 1.5 m, Q or R, again to let go, with Shift to leave it posed. An item lying near has no ring meanwhile. "Who touches me", Nobody: the other's hand comes off.
- [ ] **Sounds (#238):** a sound toggle, a fade and a volume dial are heard.
- [ ] **Nested menus and gestures (#278):** toggles and gestures from nested state machines work.
- [ ] **Resized avatar (#256):** scaled by its root, size, eye height and hands are right. An outfit switched by the Mesh Renderer's checkbox starts hidden and toggles.
- [ ] **Animated emission (#239)** is as bright as in Unity.
- [ ] **Colour toggles (#321)** of lilToon or Poiyomi change the shaded side with the lit one.
- [ ] **Mirrored parts (#253, #254),** scale X = -1 with a single-sided material: they look as in Unity and swing like their twins. A PhysBone part hidden by scale 0 comes back in its rest shape.
- [ ] **Who may grab (#335),** a PhysBone set to "Other": only the hand that is allowed gets hold of it.
- [ ] **Global colliders (#332):** one set to global pushes another avatar's hair, and the export's notes count it.
- [ ] **Without the VRChat SDK (#217):** export from a project without it, then crouch, lie down and walk.
- [ ] **A world out of Unity (#343, #348):** open a saved world scene, *Tools > CIVBB > Export world*, Export, then `target/release/civbb-client view out/checks/Cokoro.civpkg --key out/checks/both.pub --world-file <the .civpkg>`. `both.pub` holds both keys: `cat corpus/local/unity-ref/key.pub "$LOCALAPPDATA/CIVBB/signing.key.pub" > out/checks/both.pub`. You start at the scene's spawn, look its way and come back there after a jump off the edge; walls block, seats seat you. What the window lists as left out is what you miss.
- [ ] **Its scripts (#343):** once `dotnet publish tools/script-compiler -c Release -o target/release/script-compiler`. Then a scene with UdonSharp scripts: *Export world*, Check. Scripts that do not compile are listed under what is left out, with a link to each line in the console: does a click open the right place? The first world that compiles: Export, open it as above. Real projects mostly do not compile yet (synced fields and network events are missing).
- [ ] **What scripts change (#351):** a small scene of your own with an UdonSharp script whose `Interact` switches a Mesh Renderer or a Box Collider, gives an object another material or mesh, sets a shared material's colour (`sharedMaterial.SetColor`), and calls `PlayOneShot`. Export, open as above, press E: is each seen or heard as in Unity? What cannot be shown is said once in the terminal.
- [ ] **Riding a lift (#363):** a small scene with a floor plate and an UdonSharp script on it without synced fields: `Vector3 start; void Start() { start = transform.position; } void Update() { transform.position = start + Vector3.up * Mathf.PingPong(Time.time * 2f, 10f); }`. Export it, then setup A with the node **without** `--flight` and both viewers with `--world-file <the .civpkg> --key out/checks/both.pub` instead of `--world` and their `--key`. One rides, the other watches: the rider goes up and down smoothly and does not freeze. The plate itself may be at another height for each, as it is not synced.
- [ ] **Two on one bench (#337):** two viewers in the test world press E on the bench at the same moment: after two seconds at most, one sits and the other stands beside it.
- [ ] **The raised arm (#364):** at the desk hold something from the toy box, third person, walk and turn quickly: hand and thing stay with the body.

## 6. To do, not to check

- [ ] **Copy `corpus/local` to another drive.** It exists once, git ignores it, and it holds the signing key. If your hub is in use, copy its `package.key` too.
- [ ] **#97:** a new avatar project in the Creator Companion with Modular Avatar and VRCFury, and an avatar wearing an outfit that uses them. Tell a session its path.
- [ ] **#207:** one to three avatar projects as people really wear them, in `corpus/local/worn/`.
- [ ] Optional: Windows' power plan parks cores down to 4 %, so threads wake late (ADR 0105).

## Later

- Outdated packages (#291): after the next format version `civbb uploads` and the avatar page mark them, and a new upload fits.
- #126, the name for the glTF vendor prefix, and #211, the review before strangers can join: Phase 4.
- Not checkable with the hardware here: #168, #172, #175, #177.

## For sessions: where to turn what the owner reports

- Voice too quiet at 10 m: `Falloff::default()`, `near`. Mirror not sharp: `mirror::SCALE`. Hands off the controllers: `hands::WRIST_FROM_GRIP` and the hand axes.
- Effects too strong: the caps in `client/src/toys/effects.rs`; the wand's image: `client/src/toys/image.rs`.
- The ray lags: ADR 0145's consequence is to locate the aim again with the eyes. Things not in the palm: the 6 cm and 2 cm of ADR 0144.
- The owner's rig: Quest over ALVR into SteamVR, Touch controllers, hand tracking, 120 Hz.
