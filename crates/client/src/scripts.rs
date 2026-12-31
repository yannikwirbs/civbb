//! A world's scripts, run on a thread of their own, and what they do to the world's island (ADR 0281).

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;
use civbb_core::schedule::Dt;
use civbb_format::Document;
use civbb_format::math::Transform;
use civbb_script_host::{
    Actor, Deed, Deeds, Event, Frame, Host, Limits, Log, Object, Scene, Stop, Synced, Target, Value,
};

use crate::controls::Controls;
use crate::extract::Camera;
use crate::frame::Fixed;
use crate::frame::Shows;
use crate::island::{Change, Island};
use crate::menu::ExpressionMenu;
use crate::net::Network;
use crate::net::names::Names;
use crate::net::remote::RemotePlayer;
use crate::package::{Handle, Module, Package};
use crate::player::{Input, Player, Speeds};
use crate::vr::{Haptics, HeadsetPoses};

mod holding;
mod outbox;
mod paint;
mod players;
mod scene;
mod send;
mod sound;
mod wire;

use holding::Holding;
use players::{Roster, Stance};
use scene::{Listed, OFF, Sorted, Start};
use send::{Outgoing, Sending, Turn};
use wire::Wire;

/// Log lines of one world that are printed.
const LOG_LINES: usize = 100;
/// How long the module has to say what of the world can be pressed.
const ASKING: Duration = Duration::from_secs(1);
/// How long a driven run waits for an answer at most; the first one includes compiling the module.
const ANSWER: Duration = Duration::from_secs(120);
/// The host's time limits on a driven run, out of reach: the wall clock would stop a script on a slow PC that
/// runs through on a quick one. Fuel bounds them, and the wait for their answer has the only clock.
const UNTIMED: Duration = Duration::from_secs(3600);
/// Events that wait for the next frame at most, but for those that end what one of them began.
const PRESSES: usize = 16;

/// What the thread says: first that it is ready or why not, then one answer per [`Frame`].
#[expect(
    clippy::large_enum_variant,
    reason = "nearly all are answers; a box would cost each frame an allocation"
)]
enum Message {
    /// The nodes that can be pressed, and the scripts there are.
    Ready {
        pressable: Vec<u32>,
        scripts: Vec<Synced>,
    },
    Failed(String),
    Answer {
        /// Changed nodes: index, local transform in Unity's axes, own active flag.
        changed: Vec<(u32, Transform, bool)>,
        /// Values the scripts wrote, each once.
        changes: Vec<(Target, Value)>,
        /// What they did that is no value.
        deeds: Deeds,
        /// The local player's values they set, by their numbers.
        speeds: Vec<(u32, f32)>,
        log: Log,
        stop: Option<Stop>,
        out: Outgoing,
    },
}

/// The test world with its turntable ([`civbb_corpus::scripted`]), its machine code kept in `cache`.
pub fn test_world(cache: Option<PathBuf>) -> Handle {
    let module = Module {
        bytes: civbb_corpus::TURNTABLE.to_vec(),
        cache,
        limits: Limits::default(),
    };
    Package::scripted(civbb_corpus::scripted(), Vec::new(), module)
}

/// Seconds after a take in which the node may still tell of the owner from before it.
const HEARD: f32 = 1.0;

/// The scripts of the world shown. Dropping it ends their thread, which nothing waits for.
#[derive(Resource)]
pub struct Scripts {
    /// The world's island.
    island: Entity,
    /// `None` once they are stopped.
    frames: Option<Sender<Turn>>,
    answers: Mutex<Receiver<Message>>,
    ready: bool,
    /// An answer is outstanding: of the loading, then of a frame.
    waiting: bool,
    /// On a driven run's clock: how long an outstanding answer is waited for. In ordinary play none is.
    wait: Option<Duration>,
    /// An answer did not come in that time.
    late: bool,
    /// Seconds not given to the scripts yet.
    pending: f32,
    since_load: f32,
    /// The local player's number in the last frame given.
    number: Option<u32>,
    /// The log lines printed, and whether more were left out.
    lines: Vec<String>,
    full: bool,
    wire: Wire,
    /// Why they do not run, and the short words for it.
    trouble: Option<(&'static str, String)>,
    /// Per node of the world whether the scripts have ever changed it.
    seen: Vec<bool>,
    /// Those changed for the first time, until [`Scripts::moved`] takes them.
    fresh: Vec<u32>,
    /// Per node of the world whether it can be pressed.
    pressable: Vec<bool>,
    /// What was pressed, taken, used and let go of since the last frame given, in order.
    events: Vec<(Event, u32)>,
    holding: Holding,
    listed: Listed,
    /// Who of the players they have been told of.
    roster: Roster,
    /// Per node of the world why its meshes don't block, as bits; 0 where they do.
    passable: Vec<u8>,
    /// What the scripts have changed that nothing shows, each said once.
    unshown: Vec<&'static str>,
}

/// Unity's left-handed axes from ours and back, as the exporter mirrors x: signs only, so values return bit for bit.
fn mirrored(t: Transform) -> Transform {
    let ([x, y, z], [i, j, k, w]) = (t.translation, t.rotation);
    Transform {
        translation: [-x, y, z],
        rotation: [i, -j, -k, w],
        scale: t.scale,
    }
}

/// `text` from a module for a terminal: without its control characters.
fn printable(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// The thread: loads, then one `update` for each turn until the other end is dropped.
fn run(
    wasm: Vec<u8>,
    cache: Option<PathBuf>,
    limits: Limits,
    objects: Vec<Object>,
    start: Option<Start>,
    fixed: Option<Fixed>,
    (turns, answers): (Receiver<Turn>, Sender<Message>),
) {
    let clock = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |t| t.as_nanos() as u64)
    };
    let seed = fixed.map_or_else(clock, |f| f.seed);
    // The host stays: its clock holds the module to its time.
    let loaded = Host::new(limits).and_then(|host| {
        let loaded = host.load(&wasm, cache.as_deref())?;
        let mut scene = Scene::new(objects)?;
        if let Some(start) = start {
            scene = start.fill(scene)?;
        }
        let actor = Actor::new(&host, &loaded, scene, seed)?;
        Ok((host, actor))
    });
    let (_host, mut actor) = match loaded {
        Ok(loaded) => loaded,
        Err(e) => {
            // Nobody is told once the world is gone.
            let _ = answers.send(Message::Failed(e.to_string()));
            return;
        }
    };
    let asked = Instant::now();
    let count = actor.scene().len() as u32;
    let pressable = (0..count)
        // A driven run asks them all: a slow PC would get other answers.
        .take_while(|_| fixed.is_some() || asked.elapsed() < ASKING)
        .filter(|&i| actor.wants(i) & (1 << Event::Interact as u32) != 0)
        .collect();
    if let Some(stop) = actor.stopped() {
        let _ = answers.send(Message::Failed(stop.to_string()));
        return;
    }
    let scripts = actor.scripts();
    let mut sending = Sending::new(&scripts);
    if answers.send(Message::Ready { pressable, scripts }).is_err() {
        return;
    }
    let mut started = false;
    for turn in turns {
        if !std::mem::replace(&mut started, true) {
            actor.start(turn.frame.clone());
        }
        let out = sending.run(&mut actor, turn);
        let changed = actor.scene_mut().take_changed();
        let changed = (changed.into_iter())
            .filter_map(|i| actor.scene().object(i).map(|o| (i, o.local, o.active)))
            .collect();
        let components = actor.scene_mut().components_mut();
        let (changes, deeds) = (components.take_changes(), components.take_deeds());
        let answer = Message::Answer {
            changed,
            changes,
            deeds,
            speeds: actor.take_speeds(),
            log: actor.take_log(),
            stop: actor.stopped().cloned(),
            out,
        };
        if answers.send(answer).is_err() {
            return;
        }
    }
}

impl Scripts {
    /// Starts to load `module` for `world`, whose island is `island`.
    pub(crate) fn new(island: Entity, world: &Document, module: &Module, fixed: Option<Fixed>) -> Self {
        let objects = (world.hierarchy.nodes.iter())
            .map(|n| Object {
                parent: n.parent,
                local: mirrored(n.rest),
                active: n.active,
            })
            .collect();
        let (listed, start) = Listed::of(world);
        let mut passable = vec![0; world.hierarchy.nodes.len()];
        let mut fresh = Vec::new();
        for (node, why) in start.iter().flat_map(|start| listed.passable(start)) {
            if let Some(p) = passable.get_mut(node as usize) {
                *p |= why;
                fresh.push(node);
            }
        }
        let kinds = start.as_ref().map_or(&[][..], |start| start.kinds());
        let mut holding = Holding::new(&world.hierarchy.nodes, kinds);
        for (node, on) in start.iter().flat_map(|start| listed.pickupable(start)) {
            holding.set_pickupable(node, on);
        }
        // What can be taken along follows its node from the start.
        fresh.extend(holding.loose());
        let (frames, taken) = channel();
        let (given, answers) = channel();
        let (wasm, cache, mut limits) = (module.bytes.clone(), module.cache.clone(), module.limits);
        if fixed.is_some() {
            (limits.update_time, limits.start_time) = (UNTIMED, UNTIMED);
        }
        let spawned = std::thread::Builder::new()
            .name("civbb scripts".into())
            .spawn(move || run(wasm, cache, limits, objects, start, fixed, (taken, given)));
        let mut scripts = Self {
            island,
            frames: Some(frames),
            answers: Mutex::new(answers),
            ready: false,
            waiting: true,
            wait: fixed.map(|_| ANSWER),
            late: false,
            pending: 0.0,
            number: None,
            since_load: 0.0,
            lines: Vec::new(),
            full: false,
            wire: Wire::new(blake3::hash(&module.bytes).into()),
            trouble: None,
            seen: vec![false; world.hierarchy.nodes.len()],
            fresh,
            pressable: vec![false; world.hierarchy.nodes.len()],
            events: Vec::new(),
            holding,
            listed,
            roster: Roster::default(),
            passable,
            unshown: Vec::new(),
        };
        if let Err(e) = spawned {
            scripts.fail("scripts not loaded", &e.to_string());
        }
        scripts
    }

    /// The module is loaded.
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Whether `node` of the world can be pressed: a script on it has an `Interact`.
    pub fn pressable(&self, node: u32) -> bool {
        self.pressable.get(node as usize).is_some_and(|&p| p)
    }

    /// What the scripts have logged, as far as it was printed.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// The player has pressed `node`; the scripts hear of it with their next frame.
    pub fn press(&mut self, node: u32) {
        if self.events.len() < PRESSES {
            self.events.push((Event::Interact, node));
        }
    }

    /// The world's island.
    pub(crate) fn island(&self) -> Entity {
        self.island
    }

    /// The nodes whose collision the scripts have changed since the last call: moved for the first time, or passable or
    /// not.
    pub(crate) fn moved(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.fresh)
    }

    /// Whether the meshes of `node` block: its collider is neither off nor a trigger.
    pub(crate) fn blocks(&self, node: u32) -> bool {
        self.passable.get(node as usize).is_none_or(|&p| p == 0)
    }

    /// Whether the meshes of `node` can be met by a ray at all: its collider is not off.
    pub(crate) fn solid(&self, node: u32) -> bool {
        self.passable.get(node as usize).is_none_or(|&p| p & OFF == 0)
    }

    /// What the scripts have changed that is not shown, by kind.
    pub fn unshown(&self) -> &[&'static str] {
        &self.unshown
    }

    fn say(&mut self, what: &'static str) {
        if !self.unshown.contains(&what) {
            eprintln!("civbb-client: the world's scripts change {what}, which is not shown");
            self.unshown.push(what);
        }
    }

    /// What the written values mean: kept here for collision, or returned for the island.
    fn sort(&mut self, changes: &[(Target, Value)]) -> Vec<Change> {
        let mut shown = Vec::new();
        for (target, value) in changes {
            if let Target::Material(asset, name) = target {
                if !self.listed.paint.set(&self.listed.assets, *asset, name, value) {
                    self.say("material values");
                }
                continue;
            }
            match self.listed.sort(target, value) {
                Some(Sorted::Island(change)) => shown.push(change),
                Some(Sorted::Passable(node, why, on)) => {
                    if let Some(p) = self.passable.get_mut(node as usize) {
                        let now = if on { *p | why } else { *p & !why };
                        if std::mem::replace(p, now) != now {
                            self.fresh.push(node);
                        }
                    }
                }
                Some(Sorted::Pickupable(node, on)) => self.holding.set_pickupable(node, on),
                Some(Sorted::NotShown(what)) => self.say(what),
                None => {}
            }
        }
        shown
    }

    /// Why the scripts do not run, once they do not.
    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_ref().map(|(_, why)| why.as_str())
    }

    /// Why they do not run, if an answer of theirs did not come in time: how far such a run gets depends on the PC.
    pub fn late(&self) -> Option<&str> {
        self.trouble().filter(|_| self.late)
    }

    /// How long a driven run waits for an answer from now on; nothing in ordinary play.
    pub fn wait_for(&mut self, most: Duration) {
        if let Some(wait) = &mut self.wait {
            *wait = most;
        }
    }

    /// What the player is told of it, without words of the module's.
    pub fn note(&self) -> Option<&'static str> {
        self.trouble.as_ref().map(|&(note, _)| note)
    }

    /// Stops them for good and says so, once.
    fn fail(&mut self, note: &'static str, why: &str) {
        if self.trouble.is_none() {
            let why = printable(why);
            eprintln!("civbb-client: the world's {note}: {why}");
            self.trouble = Some((note, why));
        }
        self.frames = None;
        self.wire.stop();
        self.pressable.fill(false);
        self.holding.empty();
    }

    fn print(&mut self, log: Log) {
        let more = log.lines.len() as u64 + log.dropped;
        if more == 0 || self.full {
            return;
        }
        let shown = log.lines.len().min(LOG_LINES - self.lines.len());
        for line in &log.lines[..shown] {
            let line = printable(line);
            eprintln!("world: {line}");
            self.lines.push(line);
        }
        if shown as u64 != more {
            eprintln!("world: more lines follow unseen");
            self.full = true;
        }
    }

    /// Takes the answer, if there is one, into `island`, the local `player`, their controllers and what waits for
    /// `net`.
    fn take(
        &mut self,
        island: Option<Mut<'_, Island>>,
        player: Option<&mut Player>,
        haptics: Option<&mut Haptics>,
        net: Option<&mut Network>,
    ) {
        if self.late {
            return;
        }
        let wait = self.wait.filter(|_| self.waiting);
        let message = match self.answers.get_mut() {
            Ok(answers) => match wait {
                Some(most) => match answers.recv_timeout(most) {
                    Ok(message) => Ok(message),
                    Err(RecvTimeoutError::Disconnected) => Err(TryRecvError::Disconnected),
                    Err(RecvTimeoutError::Timeout) => {
                        self.late = true;
                        let why = format!("no answer within {} s", most.as_secs_f32());
                        return self.fail("scripts stopped", &why);
                    }
                },
                None => answers.try_recv(),
            },
            Err(_) => Err(TryRecvError::Disconnected),
        };
        match message {
            Ok(Message::Ready { pressable, scripts }) => {
                (self.ready, self.waiting) = (true, false);
                self.wire.ready(&scripts);
                for node in pressable {
                    if let Some(p) = self.pressable.get_mut(node as usize) {
                        *p = true;
                    }
                }
                if let Some(mut island) = island {
                    island.change(&self.listed.spare());
                }
            }
            Ok(Message::Failed(why)) => self.fail("scripts not loaded", &why),
            Ok(Message::Answer {
                changed,
                changes,
                deeds,
                speeds,
                log,
                stop,
                out,
            }) => {
                self.waiting = false;
                // Whether this answer puts `node` somewhere.
                let placed = |node: u32| changed.iter().any(|c| c.0 == node);
                // What the scripts have given away is dropped.
                for held in self.held().into_iter().flatten() {
                    let given = out.owners.iter().rfind(|owner| owner.0 == held.node);
                    if given.is_some_and(|owner| Some(owner.1) != self.number) {
                        self.drop_object(held.node, placed(held.node));
                    }
                }
                if let Some(net) = net {
                    self.wire.leave(out, net);
                }
                let shown = self.sort(&changes);
                if let Some(player) = player {
                    for (number, value) in speeds {
                        player.speeds.set(number, value);
                    }
                }
                let mut haptics = haptics;
                for deed in &deeds.list {
                    match *deed {
                        Deed::RenderProbe(_) => self.say("a reflection probe"),
                        Deed::Drop(object) => {
                            // Where the script puts what it drops counts, not where the hand had it.
                            self.drop_object(object, placed(object));
                        }
                        Deed::Pulse {
                            hand: hand @ (1 | 2),
                            seconds,
                            amplitude,
                            frequency,
                        } => {
                            if let Some(haptics) = haptics.as_deref_mut() {
                                let pulse = civbb_xr::Pulse {
                                    seconds: seconds.clamp(0.0, 1.0),
                                    frequency: frequency.clamp(0.0, 1000.0),
                                    amplitude: amplitude.clamp(0.0, 1.0),
                                };
                                haptics.pulse(hand as usize - 1, pulse);
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(mut island) = island {
                    for (node, local, active) in changed {
                        // What a hand has put somewhere the scripts have yet to hear of.
                        let local = self.holding.put(node).unwrap_or_else(|| mirrored(local));
                        island.set_node(node, local, active);
                        if let Some(seen) = self.seen.get_mut(node as usize)
                            && !std::mem::replace(seen, true)
                        {
                            self.fresh.push(node);
                        }
                    }
                    if island.change(&shown) {
                        self.say("a mesh two objects want");
                    }
                    self.listed.paint.hand(|index, material| island.paint(index, material));
                    let mut lacks = None;
                    sound::hear(&self.listed, &mut island, &changes, &deeds.list, |what| {
                        lacks = Some(what)
                    });
                    if let Some(what) = lacks {
                        self.say(what);
                    }
                }
                self.print(log);
                if let Some(stop) = stop {
                    self.fail("scripts stopped", &stop.to_string());
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.fail("scripts stopped", "their thread ended"),
        }
    }

    /// Gives the scripts the time since the last frame they got, unless they are still busy with that one, with
    /// `players` and what `net` brought; while nobody knows who is there, no frame and no time passes.
    fn give(
        &mut self,
        delta: f32,
        controls: Option<&mut Controls>,
        net: Option<&mut Network>,
        players: impl FnOnce(&mut Roster, Option<&Network>, bool) -> Option<Vec<civbb_script_host::Player>>,
    ) {
        if !self.ready {
            return;
        }
        self.pending += delta;
        self.holding.tick(delta);
        if self.waiting {
            return;
        }
        if self.frames.is_none() {
            return;
        }
        let delta = std::mem::take(&mut self.pending);
        let Some(players) = players(&mut self.roster, net.as_deref(), self.wire.shares()) else {
            return;
        };
        self.since_load += delta;
        let number = players.iter().find(|p| p.local).map(|p| p.number);
        self.number = number;
        // What is another's by the node's word is let go of; for a second that may be its word from before ours.
        if let Some(net) = net.as_deref() {
            let mut lost: Vec<u32> = self.held().into_iter().flatten().map(|held| held.node).collect();
            lost.retain(|&node| self.wire.another_has(node, net));
            self.let_go_of(|node, since| since >= HEARD && lost.contains(&node));
        }
        let mut frame = Frame {
            delta,
            since_load: self.since_load,
            input: controls.map(Controls::take).unwrap_or_default(),
            events: std::mem::take(&mut self.events),
            players,
            ..Frame::default()
        };
        self.holding.give(&mut frame, number);
        let taken = std::mem::take(&mut self.holding.taken);
        let took: Vec<(u32, u32)> = number.map_or_else(Vec::new, |n| taken.into_iter().map(|o| (o, n)).collect());
        let mut turn = match net {
            Some(net) => {
                let turn = self.wire.arrive(net, frame);
                for &(object, _) in &took {
                    self.wire.took(object, turn.shared, net);
                }
                turn
            }
            None => Turn::alone(frame),
        };
        // After the node's word: what a hand took now is newer.
        turn.frame.owners.extend(&took);
        turn.took = took;
        // A thread that is gone shows as a closed channel of answers.
        self.waiting = self.frames.as_ref().is_some_and(|frames| frames.send(turn).is_ok());
    }
}

/// The player, their controllers and the others, as far as there are any.
#[derive(SystemParam)]
pub(crate) struct Around<'w> {
    player: Option<ResMut<'w, Player>>,
    haptics: Option<ResMut<'w, Haptics>>,
    net: Option<ResMut<'w, Network>>,
    names: Option<Res<'w, Names>>,
    camera: Option<Res<'w, Camera>>,
    menu: Option<Res<'w, ExpressionMenu>>,
}

/// The system of [`civbb_core::schedule::Step::Scripts`]: what the scripts did with one frame shows in the next.
/// It also hands them the player's [`Controls`], unless the menu or the start screen has the input, or had it at the
/// last frame (`was`): the key that closes the menu is not the scripts' either.
pub(crate) fn scripts_system(
    mut scripts: ResMut<Scripts>,
    mut islands: Query<(Entity, &mut Island, Option<&Shows>, Option<&RemotePlayer>)>,
    dt: Res<Dt>,
    mut controls: Option<ResMut<Controls>>,
    (input, poses): (Option<Res<Input>>, Option<Res<HeadsetPoses>>),
    mut around: Around,
    mut was: Local<bool>,
) {
    if scripts.frames.is_none() {
        return;
    }
    let shut = around.menu.as_ref().is_some_and(|m| m.radial.is_open() || m.covered);
    let had = std::mem::replace(&mut *was, shut);
    if let Some(controls) = controls.as_deref_mut() {
        if let Some(poses) = &poses {
            controls.headset(&poses.0);
        } else if let Some(input) = input {
            controls.walk(input.right, input.forward);
        }
        if !scripts.ready {
            controls.clear();
        }
        if shut || had {
            controls.withhold();
        }
    }
    if let Some(net) = around.net.as_deref_mut() {
        scripts.wire.look(net);
    }
    let island = islands.get_mut(scripts.island).ok().map(|(_, island, ..)| island);
    scripts.take(
        island,
        around.player.as_deref_mut(),
        around.haptics.as_deref_mut(),
        around.net.as_deref_mut(),
    );
    // Scripts that are stopped hold the player to nothing.
    if scripts.frames.is_none()
        && let Some(player) = around.player.as_deref_mut()
    {
        player.speeds = Speeds::default();
    }
    let net = around.net.as_deref_mut();
    scripts.give(dt.0, controls.as_deref_mut(), net, |roster, net, shares| {
        let list = roster.list(net, around.names.as_deref(), shares, Instant::now())?;
        let local = around
            .player
            .as_deref()
            .zip(around.player.as_deref().and_then(|p| p.island));
        let seen = list.into_iter().map(|(who, mut seen)| {
            let places = match who {
                None => local.and_then(|(player, island)| {
                    let (_, island, shows, _) = islands.get(island).ok()?;
                    let stance = Stance::local(player, around.camera.as_deref(), poses.as_deref());
                    Some(stance.places(island, shows?))
                }),
                Some(who) => (islands.iter())
                    .find(|(.., remote)| remote.is_some_and(|r| r.player == who))
                    .and_then(|(_, island, shows, _)| Some(Stance::of(island).places(island, shows?))),
            };
            seen.places = places.unwrap_or_default();
            if who.is_none() {
                seen.vr = around.player.as_deref().is_some_and(|p| p.vr.is_some());
            }
            seen
        });
        Some(seen.collect())
    });
    if scripts.frames.is_some()
        && let Some(net) = around.net.as_deref()
    {
        scripts.wire.send(net);
    }
}
