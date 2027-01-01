//! `civbb-client`: the client binary: the client itself with its start screen (without a command), a headless benchmark of N avatar islands (`bench`), a desktop
//! viewer (`view`), both run on a package for its report (`measure`), and FLIP parity of two packages (`parity`).

use std::net::ToSocketAddrs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bevy_tasks::Task;
use civbb_audio::device::Output;
use civbb_audio::{RATE, mixer};
use civbb_client::bench::{self, Config};
use civbb_client::gamepad::{self, Turning};
use civbb_client::mirror::{Faced, test_mirror};
use civbb_client::net::{Connect, fetch, ticket};
use civbb_client::package::{self, Handle, Package, load_avatar, read as load_package};
use civbb_client::quests::Quests;
use civbb_client::recording::{Recorder, desk};
use civbb_client::settings::{Flags, Kept};
use civbb_client::start::screen::Screen;
use civbb_client::toys::Folder;
use civbb_client::tracking::Scripted;
use civbb_client::voice::Talk;
use civbb_client::vr::Steer;
use civbb_client::{data, parity, play, scripts, view};
use civbb_format::cost::{CpuTimes, GpuTimes, Measured};
use civbb_hub_client::{Hub, device_key};
use civbb_protocol::InstanceId;

/// The offscreen target `measure` draws to: the viewer window's default size.
const MEASURE_SIZE: (u32, u32) = (1280, 720);

const USAGE: &str = "usage:
  civbb-client [--xr] [--data <dir>]
  civbb-client play <scenario.toml> [--out <dir>] [--show]
  civbb-client play query <run folder> [filters]
  civbb-client bench [--avatars N] [--threads T[,T...]] [--frames F] [--warmup W]
                     [--avatar lean|bloated | --package <package.civpkg> --key <public-key-file>]
  civbb-client view [<package.civpkg>... --key <public-key-file> | --avatar lean|bloated] [--copies N] [--frames F]
                    [--warmup W] [--lod L] [--world [--mirror on|off|near] | --world-file <world.civpkg>]
                    [--trackers 3|6|10] [--walk R,F,S]
                    [--tone] [--avatar-sounds 0..1] [--show-keys]
                    [--turn smooth|snap]
                    [--msaa N] [--vignette 0..1] [--offscreen WxH] [--xr [--steer head|hand] [--seated] [--one-handed left|right]
                    [--quests <quests.toml>]] [--record <dir>]
                    [(--connect <host:port> --cert <node.der> [--instance <id>] | --ticket <file>)
                     [--cache <dir> [--hub <https://...> --account <key-file> [--cache-limit <GiB>]]] [--voice push|open]]
                    [--items <dir>] [--data <dir>]
  civbb-client measure <package.civpkg> --key <public-key-file> [--avatars N] [--frames F] [--warmup W]
  civbb-client parity <reference.civpkg | unity-dir> <test.civpkg> --key <public-key-file> [--images <dir>]
  civbb-client rig <package.civpkg> --key <public-key-file>

Without a command it opens the start screen: sign in at a hub, open an instance or follow an invite link to one, and leave it again
(Escape; ADR 0229). The key of this device, which is the account, is kept in --data (default: %LOCALAPPDATA%\\CIVBB\\client, on
other systems ~/.local/share/civbb/client), with the hub's address, settings and others' avatars. --xr shows it in the headset, where the
right trigger presses and fields are filled from the clipboard; in an instance the menu's Instance is the way back.

bench steps N avatars (default 100, bloated, or a verified runtime package) for W + F frames (default 60 + 300) at each worker count (default 1,
2, 4 ... up to the logical core count) and prints a JSON report to stdout. Build with --release for meaningful
numbers.

A public key file (`civbb keygen` and `civbb build` write it as <key-file>.pub) holds the keys trusted to sign
packages, one per line in hex.

view shows N copies (default 1) of each runtime package, signed by a trusted key (`civbb build`
makes one from glTF or VRM), or of a corpus avatar (default bloated), with animator and dynamics running. Packages
load in the background and appear as they are ready. Drag to
orbit, with the right button to move the view up and down, scroll to zoom; CPU and GPU frame times are in the title. With --frames it exits after W + F frames
(default W 60; the first creates the swapchain) and prints a summary of the last F. --lod draws every mesh at level L of its LOD chain (0 is full, default; past a mesh's last level, its
last). --offscreen draws the --frames to a target of that size, without a window and unpaced: 4128x2208 has the
pixels of both Quest 3 eyes. --world shows the generated test world (ground, stairs, ramps, a platform, a wall) and the player walks
through it (ADR 0110). --world-file shows the world of a package instead, signed by a key in --key (`civbb build
--world` makes one), and runs its scripts (ADR 0284). In the test world E presses the button
that stops its turntable (a hand's trigger in VR), sits on its bench and gets up again, = and - scale the avatar (ADR 0114). X cycles
floor poses (sitting, lying, none) on avatars without their own Action layer and F flies along the view, where the
world allows it (the test world does; ADR 0119). M, or Mirror on the menu's Locomotion page, switches a mirror 3 m in
front of the player's start on and off (ADR 0174). In an instance P, or Friends only on the menu's Safety page, shows
and lets hear the friends only (ADR 0246). The others' names stand over their heads; Names on the Safety page switches
them off (ADR 0247). --mirror is for measuring what it costs: on and off have the camera
look into it from behind the avatars, over their heads; near has it on, with the camera 1.5 m before it.
--trackers drives the player's avatar with scripted 3-, 6- or 10-point trackers, body trackers
calibrated on the first frame (ADRs 0113, 0144). --walk walks for S seconds, right by R and forward by F (-1 to 1, as
the keys do), then hands back to the keys. --tone plays a two-second test tone (ADR 0158).
--show-keys lists in the window's corner and on stderr which keys, mouse and pad buttons were pressed, when and for how long.
--avatar-sounds is the volume of the avatars' sounds (default 1, 0 turns them off; ADR 0169). A gamepad moves (left stick, click to run), turns and looks (right stick; --turn
smooth, the default, or snap in 30-degree steps), jumps (A), crouches (B), lies prone (Y), uses the bench (X),
cycles floor poses (D-pad down), flies (D-pad up) and
cycles the camera (View/Back) alongside keyboard and mouse (ADR 0115). Tab or the pad's Start opens and closes the
avatar's expression menu; the mouse picks, right click or Escape goes back (ADR 0117), the left and right arrow keys move it aside in the orbit view; on a pad the right stick
points, A picks and B goes back (#158). --msaa draws with N samples
per pixel (default 4, 1 is off; as far as the GPU supports them, ADR 0120). --xr shows the same in the headset of
the active OpenXR runtime, both eyes by multiview at the display rate, seen from the player's avatar, until the
runtime ends the session or --frames F are shown; it also prints the frames the runtime waited for, did not want
rendered and missed (ADRs 0122, 0123; the loader is CIVBB_OPENXR_LOADER's path, else openxr_loader beside the
executable). In the headset the avatar's head and hands follow yours from the start, scaled by its eye height over
yours, estimated from your head or set with the menu's My height; Bigger and Smaller scale the avatar (ADR 0144).
Body trackers are calibrated by standing in the avatar's rest pose and holding the left menu button (Y on Touch, B
on Index controllers; ADRs 0128, 0143). The left stick moves where you look
(--steer hand: where the left controller points; click it to run), the right stick turns (--turn), A jumps (the
right menu button on Vive wands); walking in the room moves the avatar, walls stop it, and crouching or lying down
is your head's height (ADR 0125). --vignette darkens the view's edges while the player moves or turns smoothly, at
that strength (default 1 in the headset, 0 on the desktop); --seated lifts you to your standing height; --one-handed
puts moving, turning (sideways), running (a full push) and the menu (the stick's click) on that hand's stick
(ADR 0131). The menu's Locomotion page sets all three. --record writes what the headset and controllers tell each frame into a
new file in that folder, about 0.5 MB a second, which a scenario's `headset` plays again; --quests hangs a list of things to do beside
the player, ticked off by doing them, by their time or by a click of the right stick (ADR 0319). Without --xr --record writes what
keyboard, mouse and window do, which a scenario's `desk` plays again: F9 marks a moment to look at later. It needs the window alone,
without a node, --items, --trackers and --walk, and takes no gamepad; nothing typed on the start screen, no voice and nothing that a
world's scripts decide is in it (ADR 0322). --connect joins instance --instance (default 1) of the node
at that address, trusting only the certificate `civbb-node serve --cert` wrote, and sends the player's pose at 30
Hz; the title shows the connection. A lost one is tried again until it is there or the node refuses, while the player
keeps running (ADRs 0140, 0190). --ticket joins an instance of a hub instead, with what the hub answers to
`POST /v1/instances/{id}/tokens`: address, certificate and a token, which counts once, for a minute (ADR 0204; crates/hub/README.md
shows how to get one). When such a connection is lost, start again with a new ticket.
Once joined, the player is moved to a free place on a ring around the origin, facing the middle (ADR 0167).
Other players appear with their avatars, moving as they do: avatars shown here are found by their content id,
others in --cache, a directory of packages of any name, signed by a key in --key; the viewer copies its
own packages there, as <content id in hex>.civpkg, unless they are there already (ADR 0181). Textures that had to be transcoded are
kept unpacked in the folder unpacked in it, so that an avatar seen before shows sooner, up to 10 GiB (ADR 0252). With --hub, what the cache lacks
comes from that hub, for the account whose key --account holds, and packages signed by the hub count too (ADR 0210). They are kept
in the folder from-hub in it, up to --cache-limit GiB (default 10, 0 keeps none), those seen last the longest; the unpacked textures
take as much again at most, and --cache-limit 0 keeps none of them either. Nothing else in --cache is ever deleted, and the viewer copies nothing there, since others get its avatars from the hub too (ADR 0221). Players whose avatar is not
found show the lean corpus avatar (ADR 0141). The nearest
others are heard on the default output. --voice opens the microphone: push sends it while T is held, open
always, and T mutes and unmutes it; without --voice it is as the menu left it, closed at first (ADRs 0161, 0230). In the headset X on Touch, either
trackpad's press on Index and the upper part of the right trackpad's click on Vive controllers do as T does. An icon low
on the left is green while the microphone is on and struck through while not (ADR 0170). The menu's Voice page mutes,
sets volumes, each player's too, and picks microphone, speakers and talk mode; whoever talks has a mark above the head
(ADR 0172). --items is a directory of packages of things to hold, of any name, signed by a key in --key. A node that has
some lets everybody make, take and hand over things; those that are not in --items are shown as plain boxes. Without a node
the player can use its own. The menu's Items page puts one in front of the player, puts away what it holds and, on the
node's PC, clears all. A white ring is around the thing that would be taken: with Q into the left hand and R into the right, on a pad with the
shoulder buttons, in the headset by closing the hand at the thing or pointing at it. The same key, or opening the hand,
puts it down, or gives it to who waits. A hand that takes no thing grabs hair, a tail or a skirt the same way, at a
desktop the bone looked at; hold Shift while letting go, in the headset pull the trigger, to leave it so (ADR 0266).
Taking what somebody else holds is waiting for it: an orange ring is around it for both, with a hand over it for the
holder (ADR 0222).
What the menu sets and the avatars' saved parameters are kept for the next start, in settings.json in --data, by default
%LOCALAPPDATA%\\CIVBB\\client or ~/.local/share/civbb/client. A flag wins over what is kept and is not kept itself. With --frames,
so that such a run is the same on every PC, nothing is read or kept unless --data says where (ADR 0230).

measure runs a package's avatar through bench on one worker (N avatars, default 100, W + F frames, default 60 +
300) and through the viewer's frames on an offscreen 1280x720 target (N copies, same frames) and prints the times
as JSON for `civbb build --measure` (ADR 0032). The bench worker is pinned to a performance core where the OS
allows it (ADR 0080; cpu.pinned says which). GPU times are null without a Vulkan device. Release builds only.

parity renders both packages' avatars with the reference's camera rig in every state (rest, then each parameter
set in turn), compares each view with NVIDIA FLIP and prints the scores and traffic lights as JSON (ADR 0033).
--images writes reference, test and error map side by side for the rest state and every state that is not green.
Prints null without a Vulkan device. A directory as the reference holds Unity's renders, <state>-<view>.png, and
the rig.json they were rendered from (ADR 0048).

rig prints the hand-off for Unity reference renders of a package's avatar as JSON: camera rig, light, frame step,
parameters and states (ADR 0048).";

fn main() -> ExitCode {
    // With the `profile` feature: Tracy zones from here on (#136).
    civbb_core::profile::start();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => return run_start(&args),
        Some(flag) if flag.starts_with("--") => return run_start(&args),
        Some("view") => return run_view(&args[1..]),
        Some("measure") => return run_measure(&args[1..]),
        Some("parity") => return run_parity(&args[1..]),
        Some("rig") => return run_rig(&args[1..]),
        Some("play") => return play::command(&args[1..]),
        _ => {}
    }
    let Some((mut cfg, package)) = parse(&args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let avatar = match package {
        Some((package, key)) => match load_package(Path::new(&package), Path::new(&key)) {
            Ok((avatar, _)) => avatar,
            Err(e) => {
                eprintln!("civbb-client: {e}");
                return ExitCode::FAILURE;
            }
        },
        None => match bench::avatar(&cfg.avatar) {
            Some(avatar) => avatar,
            None => {
                eprintln!("civbb-client: unknown avatar {:?}", cfg.avatar);
                return ExitCode::FAILURE;
            }
        },
    };
    cfg.avatar = avatar.name.clone();
    let Some(report) = bench::run(&cfg, &avatar) else {
        eprintln!("civbb-client: worker pool failed");
        return ExitCode::FAILURE;
    };
    for r in &report.runs {
        eprintln!(
            "{:>3} threads: {:8.3} ms/frame (p99 {:8.3}), {:.4} ms/avatar, speedup {:.2}",
            r.threads, r.ms_per_frame, r.ms_per_frame_p99, r.ms_per_avatar, r.speedup
        );
    }
    match serde_json::to_string_pretty(&report) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("civbb-client: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The benchmark's configuration and, if given, the package and key file to run instead of a corpus avatar.
fn parse(args: &[String]) -> Option<(Config, Option<(String, String)>)> {
    let (cmd, rest) = args.split_first()?;
    if cmd != "bench" {
        return None;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut cfg = Config {
        avatar: "bloated".into(),
        avatars: 100,
        threads: bench::doubling(cores),
        frames: 300,
        warmup: 60,
        pin: false,
    };
    let (mut package, mut key) = (None, None);
    let mut it = rest.iter();
    while let Some(flag) = it.next() {
        let value = it.next()?;
        match flag.as_str() {
            "--package" => package = Some(value.clone()),
            "--key" => key = Some(value.clone()),
            "--avatars" => cfg.avatars = value.parse().ok()?,
            "--threads" => {
                cfg.threads = value.split(',').map(|t| t.parse().ok()).collect::<Option<_>>()?;
                if cfg.threads.contains(&0) {
                    return None;
                }
            }
            "--frames" => cfg.frames = value.parse().ok()?,
            "--warmup" => cfg.warmup = value.parse().ok()?,
            "--avatar" => cfg.avatar = value.clone(),
            _ => return None,
        }
    }
    match (package, key) {
        (Some(p), Some(k)) => Some((cfg, Some((p, k)))),
        (None, None) => Some((cfg, None)),
        _ => None,
    }
}

/// The client with its start screen.
fn run_start(args: &[String]) -> ExitCode {
    let (mut xr, mut data) = (false, data::folder());
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let parsed = match arg.as_str() {
            "--xr" => {
                xr = true;
                Some(())
            }
            "--data" => it.next().map(|v| data = Some(PathBuf::from(v))),
            _ => None,
        };
        if parsed.is_none() {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    }
    let Some(data) = data else {
        eprintln!("civbb-client: this system names no folder for the user's data: use --data <dir>");
        return ExitCode::FAILURE;
    };
    let scripts = data.join("scripts");
    let place = move |kept: Option<&mut Kept>| {
        let set = Flags::default().over(kept, xr);
        view::Config {
            packages: vec![generated(civbb_corpus::lean())],
            copies: 1,
            frames: None,
            warmup: 0,
            world: Some(scripts::test_world(Some(scripts.clone()))),
            mirror: Some(test_mirror(None)),
            trackers: None,
            walk: None,
            turning: set.turning.unwrap_or_default(),
            steer: set.steer.unwrap_or_default(),
            vignette: set.vignette.unwrap_or(if xr { 1.0 } else { 0.0 }),
            seated: set.seated.unwrap_or(false),
            one_handed: set.one_handed.flatten(),
            msaa: view::MSAA,
            keys: false,
            connect: None,
            // Unless the player set it otherwise, the microphone is sent while T is held.
            talk: set.talk.unwrap_or(Talk::Push),
            sounds: Some(set.sounds.unwrap_or(1.0)),
            find: None,
            people: None,
            items: None,
            kept: None,
        }
    };
    let ran = Screen::new(&data, place).map_err(|e| e.to_string());
    let ran = ran.and_then(|screen| match xr {
        true => view::start::run_xr(screen).map(|_| ()),
        false => view::start::run(screen).map(|_| ()),
    });
    match ran {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("civbb-client: {e}");
            ExitCode::FAILURE
        }
    }
}

/// A corpus avatar, made on the I/O pool.
fn generated(avatar: civbb_corpus::Spec) -> Task<Result<Handle, String>> {
    package::spawn(move || {
        let avatar = civbb_corpus::generate(&avatar);
        let id = package::generated_id(&avatar);
        let package = Package::named(avatar, Vec::new(), Some(id));
        package.model.leans();
        Ok(package)
    })
}

fn run_view(args: &[String]) -> ExitCode {
    let (mut packages, mut key, mut corpus, mut copies, mut frames, mut lod) = (Vec::new(), None, None, 1, None, 0);
    let mut warmup = 60;
    let (mut world, mut mirror, mut world_file) = (false, None, None);
    let (mut trackers, mut walk) = (None, None);
    let mut flags = Flags::default();
    let mut msaa = view::MSAA;
    let (mut xr, mut tone, mut keys) = (false, false, false);
    let mut offscreen = None;
    let (mut record, mut quests) = (None, None);
    let (mut connect, mut instance, mut cert, mut cache) = (None, 1, None, None);
    let (mut hub, mut server, mut account, mut limit) = (None, None, None, None);
    let (mut items, mut data) = (None, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let parsed = match arg.as_str() {
            "--key" => it.next().map(|v| key = Some(v.clone())),
            "--avatar" => it.next().map(|v| corpus = Some(v.clone())),
            "--copies" => it.next().and_then(|v| v.parse().ok()).map(|n| copies = n),
            "--frames" => it.next().and_then(|v| v.parse().ok()).map(|n| frames = Some(n)),
            "--lod" => it.next().and_then(|v| v.parse().ok()).map(|n| lod = n),
            "--warmup" => it.next().and_then(|v| v.parse().ok()).map(|n| warmup = n),
            "--world" => {
                world = true;
                Some(())
            }
            "--world-file" => it.next().map(|v| world_file = Some(PathBuf::from(v))),
            "--mirror" => (match it.next().map(String::as_str) {
                Some("on") => Some((true, Faced::Over)),
                Some("off") => Some((false, Faced::Over)),
                Some("near") => Some((true, Faced::Near)),
                _ => None,
            })
            .map(|m| mirror = Some(m)),
            "--trackers" => (it.next().and_then(|v| v.parse().ok()))
                .and_then(Scripted::new)
                .map(|s| trackers = Some(s)),
            "--walk" => (it.next())
                .and_then(|v| v.split(',').map(|n| n.parse::<f32>().ok()).collect::<Option<Vec<_>>>())
                .and_then(|v| <[f32; 3]>::try_from(v).ok())
                .filter(|[r, f, s]| r.abs() <= 1.0 && f.abs() <= 1.0 && *s >= 0.0)
                .map(|[r, f, s]| walk = Some(([r, f], s))),
            "--turn" => (match it.next().map(String::as_str) {
                Some("smooth") => Some(Turning::Smooth(gamepad::SMOOTH)),
                Some("snap") => Some(Turning::Snap(gamepad::SNAP)),
                _ => None,
            })
            .map(|t| flags.turning = Some(t)),
            "--steer" => (match it.next().map(String::as_str) {
                Some("head") => Some(Steer::Head),
                Some("hand") => Some(Steer::Hand),
                _ => None,
            })
            .map(|s| flags.steer = Some(s)),
            "--vignette" => (it.next().and_then(|v| v.parse::<f32>().ok()))
                .filter(|v| (0.0..=1.0).contains(v))
                .map(|v| flags.vignette = Some(v)),
            "--seated" => {
                flags.seated = Some(true);
                Some(())
            }
            "--one-handed" => (match it.next().map(String::as_str) {
                Some("left") => Some(0),
                Some("right") => Some(1),
                _ => None,
            })
            .map(|h| flags.one_handed = Some(Some(h))),
            "--msaa" => it.next().and_then(|v| v.parse().ok()).map(|n| msaa = n),
            "--xr" => {
                xr = true;
                Some(())
            }
            "--record" => it.next().map(|v| record = Some(PathBuf::from(v))),
            "--quests" => it.next().map(|v| quests = Some(PathBuf::from(v))),
            "--tone" => {
                tone = true;
                Some(())
            }
            "--show-keys" => {
                keys = true;
                Some(())
            }
            "--offscreen" => (it.next().and_then(|v| v.split_once('x')))
                .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                .filter(|&(w, h): &(u32, u32)| w > 0 && h > 0)
                .map(|size| offscreen = Some(size)),
            "--connect" => (it.next().and_then(|v| v.to_socket_addrs().ok()))
                // IPv4 first: a node listens on 0.0.0.0 by default, and `localhost` resolves to ::1 first.
                .and_then(|addrs| addrs.min_by_key(|a| a.is_ipv6()))
                .map(|a| connect = Some(a)),
            "--instance" => it.next().and_then(|v| v.parse().ok()).map(|n| instance = n),
            "--cert" => it.next().map(|v| cert = Some(v.clone())),
            "--ticket" => it.next().map(|v| hub = Some(v.clone())),
            "--hub" => it.next().map(|v| server = Some(v.clone())),
            "--account" => it.next().map(|v| account = Some(PathBuf::from(v))),
            "--cache" => it.next().map(|v| cache = Some(PathBuf::from(v))),
            "--items" => it.next().map(|v| items = Some(PathBuf::from(v))),
            "--data" => it.next().map(|v| data = Some(PathBuf::from(v))),
            "--cache-limit" => (it.next().and_then(|v| v.parse::<f64>().ok()))
                .filter(|gib| (0.0..=1e6).contains(gib))
                .map(|gib| limit = Some((gib * f64::from(1 << 30)) as u64)),
            "--voice" => (match it.next().map(String::as_str) {
                Some("push") => Some(Talk::Push),
                Some("open") => Some(Talk::Open),
                _ => None,
            })
            .map(|t| flags.talk = Some(t)),
            "--avatar-sounds" => (it.next().and_then(|v| v.parse::<f32>().ok()))
                .filter(|v| (0.0..=1.0).contains(v))
                .map(|v| flags.sounds = Some(v)),
            s if !s.starts_with('-') => {
                packages.push(s.to_owned());
                Some(())
            }
            _ => None,
        };
        if parsed.is_none() || copies == 0 {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    }
    if offscreen.is_some() && (xr || frames.is_none()) {
        eprintln!("civbb-client: --offscreen needs --frames and no --xr\n{USAGE}");
        return ExitCode::from(2);
    }
    if mirror.is_some() && !world {
        eprintln!("civbb-client: --mirror needs --world\n{USAGE}");
        return ExitCode::from(2);
    }
    if world && world_file.is_some() {
        eprintln!("civbb-client: --world is the test world, --world-file another one\n{USAGE}");
        return ExitCode::from(2);
    }
    if hub.is_some() && (connect.is_some() || cert.is_some()) {
        eprintln!("civbb-client: --ticket says where to connect, without --connect and --cert\n{USAGE}");
        return ExitCode::from(2);
    }
    if flags.talk.is_some() && connect.is_none() && hub.is_none() {
        eprintln!("civbb-client: --voice needs --connect or --ticket\n{USAGE}");
        return ExitCode::from(2);
    }
    if limit.is_some() && server.is_none() {
        eprintln!("civbb-client: --cache-limit is for what comes from a --hub\n{USAGE}");
        return ExitCode::from(2);
    }
    let items = match (items, &key) {
        (Some(dir), Some(key)) => Some(Folder { dir, keys: key.into() }),
        (Some(_), None) => {
            eprintln!("civbb-client: --items needs the --key they are signed with\n{USAGE}");
            return ExitCode::from(2);
        }
        (None, _) => None,
    };
    // Others get this player's avatars from the hub, if there is one, else from a folder that they share.
    let shared = cache.clone().filter(|_| server.is_none());
    // Each package loads on the I/O pool while the window opens and frames run (ADR 0104).
    let find = match (server, account, cache) {
        (None, None, cache) => (cache.zip(key.clone())).map(|(dir, key)| package::finder(dir, key.into())),
        (Some(server), Some(account), Some(cache)) => {
            let hub = device_key(&account).and_then(|device| Hub::new(&server, device));
            let keys = key
                .as_ref()
                .map_or(Ok(Vec::new()), |k| package::trusted_keys(Path::new(k)));
            match hub.and_then(|hub| Ok((hub, keys?))) {
                Ok((hub, keys)) => Some(fetch::loader(cache, limit.unwrap_or(fetch::LIMIT), keys, hub.into())),
                Err(e) => {
                    eprintln!("civbb-client: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        _ => {
            eprintln!("civbb-client: --hub needs --account and --cache\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if quests.is_some() && !xr {
        eprintln!("civbb-client: --quests needs --xr\n{USAGE}");
        return ExitCode::from(2);
    }
    let scripted = trackers.is_some() || walk.is_some() || offscreen.is_some();
    if record.is_some() && !xr && (scripted || items.is_some() || connect.is_some() || hub.is_some()) {
        eprintln!(
            "civbb-client: --record at the desk can't be played again with a node, --items, --trackers, --walk or --offscreen\n{USAGE}"
        );
        return ExitCode::from(2);
    }
    let at_desk = record.take_if(|_| !xr);
    let quests = quests.map(|path| {
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string());
        (text.and_then(|t| Quests::read(&t))).map_err(|e| format!("{}: {e}", path.display()))
    });
    let (recorder, quests) = match (record.as_deref().map(Recorder::new).transpose(), quests.transpose()) {
        (Ok(recorder), Ok(quests)) => (recorder, quests),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("civbb-client: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(recorder) = &recorder {
        println!("recording to {}", recorder.path().display());
    }
    // Runs of so many frames are for measuring and looking (all --offscreen ones are): the same on every PC.
    let data = data.or_else(|| frames.is_none().then(data::folder).flatten());
    let scripts = data.as_ref().map(|d| d.join("scripts"));
    // Before the window opens: without its world there is nothing to show.
    let shown_world = match (&world_file, &key) {
        (Some(file), Some(key)) => match package::load_world(file, Path::new(key), scripts) {
            Ok(world) => Some(world),
            Err(e) => {
                eprintln!("civbb-client: {e}");
                return ExitCode::FAILURE;
            }
        },
        (Some(_), None) => {
            eprintln!("civbb-client: --world-file needs the --key it is signed with\n{USAGE}");
            return ExitCode::from(2);
        }
        (None, _) => world.then(|| scripts::test_world(scripts)),
    };
    let named = match packages.is_empty() {
        true => vec![corpus.clone().unwrap_or_else(|| "bloated".into())],
        false => packages.clone(),
    };
    let signed = key.clone().map(PathBuf::from);
    let loads = match (packages.is_empty(), key, corpus) {
        (false, Some(key), None) => (packages.into_iter())
            .map(|p| {
                let (key, shared) = (key.clone(), shared.clone());
                package::spawn(move || load_avatar(Path::new(&p), Path::new(&key), lod, shared.as_deref()))
            })
            .collect(),
        // A key without packages verifies cached avatars of other players (--cache).
        (true, _, corpus) => {
            let avatar = match corpus.as_deref().unwrap_or("bloated") {
                "lean" => civbb_corpus::lean(),
                "bloated" => civbb_corpus::bloated(),
                other => {
                    eprintln!("civbb-client: unknown avatar {other:?}");
                    return ExitCode::FAILURE;
                }
            };
            vec![generated(avatar)]
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let connect = match (connect, cert) {
        (None, _) => match hub.as_deref().map(|t| ticket::read(Path::new(t))).transpose() {
            Ok(connect) => connect,
            Err(e) => {
                eprintln!("civbb-client: {e}");
                return ExitCode::FAILURE;
            }
        },
        (Some(addr), Some(cert)) => match std::fs::read(&cert) {
            Ok(certificate) => Some(Connect {
                addr,
                certificate,
                place: InstanceId(instance).into(),
            }),
            Err(e) => {
                eprintln!("civbb-client: {cert}: {e}");
                return ExitCode::FAILURE;
            }
        },
        (Some(_), None) => {
            eprintln!("civbb-client: --connect needs the node's --cert\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let mut kept = data.map(Kept::open);
    let set = flags.over(kept.as_mut(), xr);
    let at_desk = at_desk.map(|folder| {
        let shown = match &world_file {
            Some(file) => Some(desk::Pinned::file(&file.to_string_lossy())?),
            None => world.then(|| desk::Pinned::generated("test")),
        };
        let start = desk::Start {
            avatars: desk::avatars(&named)?,
            key: signed,
            copies,
            lod,
            world: shown,
            mirror,
            turning: set.turning.unwrap_or_default().into(),
            vignette: set.vignette.unwrap_or(0.0),
            settings: kept.as_ref().map(|k| k.settings().clone()),
        };
        desk::Recorder::new(&folder, start)
    });
    let at_desk = match at_desk.transpose() {
        Ok(recorder) => recorder,
        Err(e) => {
            eprintln!("civbb-client: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(recorder) = &at_desk {
        println!("recording to {}, F9 sets a mark", recorder.path().display());
    }
    let cfg = view::Config {
        packages: loads,
        copies,
        frames,
        warmup,
        world: shown_world,
        mirror: world.then(|| test_mirror(mirror)),
        trackers,
        walk,
        turning: set.turning.unwrap_or_default(),
        steer: set.steer.unwrap_or_default(),
        vignette: set.vignette.unwrap_or(if xr { 1.0 } else { 0.0 }),
        seated: set.seated.unwrap_or(false),
        one_handed: set.one_handed.flatten(),
        msaa,
        keys: keys && !xr,
        connect,
        talk: set.talk.unwrap_or_default(),
        // Offscreen frames are not paced, and nobody listens.
        sounds: offscreen.is_none().then_some(set.sounds.unwrap_or(1.0)),
        find,
        people: None,
        items,
        kept,
    };
    let _playing = tone.then(test_tone);
    let ran = match offscreen {
        _ if xr => civbb_client::xr::run(cfg, recorder, quests).map(|(s, pacing)| (s, Some(pacing))),
        Some((w, h)) => view::run_headless(cfg, w, h).map_or_else(|e| Err(e.to_string()), |(s, _)| Ok((s, None))),
        None => view::run(cfg, at_desk).map(|s| (s, None)),
    };
    match ran {
        Ok((s, pacing)) => {
            if frames.is_some() {
                let gpu = s.gpu_ms.map_or("n/a".into(), |g| format!("{g:.3} ms"));
                println!(
                    "{} frames: CPU {:.3} ms/frame (simulation {:.3} ms, schedule {:.3} ms, render thread {:.3} ms), GPU {gpu}, {} draws, {} skinned meshes, {} validation errors",
                    s.frames, s.cpu_ms, s.main_ms, s.systems_ms, s.render_ms, s.draws, s.skinned, s.validation_errors
                );
            }
            if let Some(p) = pacing {
                println!(
                    "XR: {} frames waited for, {} not to be rendered, {} display periods missed, period {:.3} ms",
                    p.frames, p.unrendered, p.missed, p.period_ms
                );
            }
            if let Some((sampled, located)) = s.latency_ms {
                println!(
                    "XR latency to submit: {sampled:.3} ms from the head sampled for the simulation, {located:.3} ms from the eyes located for drawing"
                );
            }
            if s.validation_errors > 0 {
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("civbb-client: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Two seconds of 440 Hz at -20 dBFS on the default output (ADR 0158); plays until dropped.
fn test_tone() -> Option<Output> {
    let (mut control, mixer) = mixer::mixer();
    let spec = mixer::Spec {
        stereo: false,
        normalise: false,
        spatial: 0.0,
        capacity: RATE as usize * 2,
    };
    let tone = (0..RATE * 2).map(|i| 0.1 * (std::f32::consts::TAU * 440.0 * i as f32 / RATE as f32).sin());
    control.add(spec, 1.0)?.push(&tone.collect::<Vec<_>>());
    Output::start(mixer, |line| eprintln!("civbb-client: audio: {line}"))
        .inspect_err(|e| eprintln!("civbb-client: audio thread not started: {e}"))
        .ok()
}

fn run_measure(args: &[String]) -> ExitCode {
    let (mut package, mut key, mut avatars, mut frames, mut warmup) = (None, None, 100, 300, 60);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let parsed = match arg.as_str() {
            "--key" => it.next().map(|v| key = Some(v.clone())),
            "--avatars" => it.next().and_then(|v| v.parse().ok()).map(|n| avatars = n),
            "--frames" => it.next().and_then(|v| v.parse().ok()).map(|n| frames = n),
            "--warmup" => it.next().and_then(|v| v.parse().ok()).map(|n| warmup = n),
            s if !s.starts_with('-') && package.is_none() => {
                package = Some(s.to_owned());
                Some(())
            }
            _ => None,
        };
        if parsed.is_none() || avatars == 0 || frames == 0 {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    }
    let (Some(package), Some(key)) = (package, key) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if cfg!(debug_assertions) {
        eprintln!("civbb-client: measure needs a release build (debug CPU times are ~30x off)");
        return ExitCode::FAILURE;
    }
    match measure(Path::new(&package), Path::new(&key), avatars, frames, warmup) {
        Ok(m) => match serde_json::to_string_pretty(&m) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("civbb-client: {e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("civbb-client: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run_rig(args: &[String]) -> ExitCode {
    let [package, flag, key] = args else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if flag != "--key" {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let json = load_package(Path::new(package), Path::new(key))
        .and_then(|(avatar, _)| serde_json::to_string_pretty(&parity::handoff(&avatar)).map_err(|e| e.to_string()));
    match json {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("civbb-client: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run_parity(args: &[String]) -> ExitCode {
    let (mut packages, mut key, mut images) = (Vec::new(), None, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let parsed = match arg.as_str() {
            "--key" => it.next().map(|v| key = Some(v.clone())),
            "--images" => it.next().map(|v| images = Some(v.clone())),
            s if !s.starts_with('-') && packages.len() < 2 => {
                packages.push(s.to_owned());
                Some(())
            }
            _ => None,
        };
        if parsed.is_none() {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    }
    let (Some(key), [reference, test]) = (key, packages.as_slice()) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let dir = Path::new(reference);
    // A directory holds Unity's renders and the hand-off they used (ADR 0048).
    let unity = dir.is_dir();
    let loaded = (|| {
        let handoff = if unity {
            let path = dir.join("rig.json");
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            Some(serde_json::from_str::<parity::Handoff>(&text).map_err(|e| format!("{}: {e}", path.display()))?)
        } else {
            None
        };
        let source = if unity {
            None
        } else {
            Some(load_package(dir, Path::new(&key))?)
        };
        Ok::<_, String>((handoff, source, load_package(Path::new(test), Path::new(&key))?))
    })();
    let (handoff, source, (ta, tt)) = match loaded {
        Ok(l) => l,
        Err(e) => {
            eprintln!("civbb-client: {e}");
            return ExitCode::FAILURE;
        }
    };
    let reference = match (&handoff, &source) {
        (Some(handoff), _) => parity::Reference::Unity { handoff, dir },
        (_, Some((ra, rt))) => parity::Reference::Package(parity::Side {
            avatar: ra,
            textures: rt,
        }),
        _ => unreachable!("one of them is loaded"),
    };
    let test = parity::Side {
        avatar: &ta,
        textures: &tt,
    };
    let result = match parity::run(reference, test, images.as_deref().map(Path::new)) {
        Ok(p) => Some(p),
        Err(e @ parity::Error::Render(civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => {
            eprintln!("civbb-client: parity not rendered: {e}");
            None
        }
        Err(e) => {
            eprintln!("civbb-client: {e}");
            return ExitCode::FAILURE;
        }
    };
    match serde_json::to_string_pretty(&result) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("civbb-client: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `bench` on one worker, then the viewer offscreen, on the package's avatar (ADR 0032).
fn measure(package: &Path, key: &Path, avatars: u32, frames: u32, warmup: u32) -> Result<Measured, String> {
    let (avatar, textures) = load_package(package, key)?;
    let cfg = Config {
        avatar: avatar.name.clone(),
        avatars,
        threads: vec![1],
        frames,
        warmup,
        pin: true,
    };
    let report = bench::run(&cfg, &avatar).ok_or("worker pool failed")?;
    let run = &report.runs[0];
    let cpu = CpuTimes {
        avatars,
        frames,
        warmup,
        threads: run.threads,
        logical_cores: report.logical_cores,
        ms_per_frame: run.ms_per_frame,
        ms_per_frame_p99: run.ms_per_frame_p99,
        ms_per_avatar: run.ms_per_avatar,
        systems_ms_per_avatar: run.cpu_ms_per_avatar.iter().map(|(&k, &v)| (k.to_owned(), v)).collect(),
        pinned: run.pinned.clone(),
    };
    let (width, height) = MEASURE_SIZE;
    let handle = Package::new(avatar, textures);
    let view = view::Config {
        packages: vec![package::spawn(move || Ok(handle))],
        copies: avatars,
        frames: Some(frames),
        warmup,
        world: None,
        mirror: None,
        trackers: None,
        walk: None,
        turning: Turning::default(),
        steer: Steer::Head,
        vignette: 0.0,
        seated: false,
        one_handed: None,
        msaa: view::MSAA,
        keys: false,
        connect: None,
        talk: Talk::Off,
        sounds: None,
        find: None,
        people: None,
        items: None,
        kept: None,
    };
    let gpu = match view::run_headless(view, width, height) {
        Ok((s, device)) => match s.gpu_ms {
            Some(gpu_ms) => Some(GpuTimes {
                device,
                copies: avatars,
                frames: s.frames,
                width,
                height,
                gpu_ms_per_frame: f64::from(gpu_ms),
                gpu_ms_per_avatar: f64::from(gpu_ms) / f64::from(avatars),
                cpu_ms_per_frame: f64::from(s.cpu_ms),
                systems_ms_per_frame: f64::from(s.systems_ms),
                draws: s.draws,
                skinned_meshes: s.skinned,
            }),
            None => {
                eprintln!("civbb-client: GPU not measured: {device} has no timestamps");
                None
            }
        },
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => {
            eprintln!("civbb-client: GPU not measured: {e}");
            None
        }
        Err(e) => return Err(e.to_string()),
    };
    Ok(Measured {
        profile: report.profile.into(),
        cpu,
        gpu,
    })
}
