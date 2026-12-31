//! One running module: its scene, its frame's input, its log, and why it was stopped (ADR 0278).

use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, Instant};

use civbb_format::math::Transform;
use wasmtime::{ResourceLimiter, Store, Trap, TypedFunc, WasmParams, WasmResults};

use crate::players::Players;
use crate::sync::{Exports, Syncing};
use crate::{Error, Host, Limits, Loaded, Player, Scene, TICK};

/// Held, went down this frame and went up this frame are bits 1, 2 and 4 of a key's or button's value.
const STATE_BITS: u8 = 7;

/// What the player presses in one frame.
#[derive(Clone, Debug, Default)]
pub struct Input {
    /// Keys by Unity's `KeyCode` number; bits as `key` returns them (1 held, 2 down, 4 up).
    pub keys: BTreeMap<i32, u8>,
    /// Buttons by Unity's input name, same bits.
    pub buttons: BTreeMap<String, u8>,
    /// Axes by Unity's input name.
    pub axes: BTreeMap<String, f32>,
}

impl Input {
    pub(crate) fn state(bits: Option<&u8>) -> i32 {
        i32::from(bits.copied().unwrap_or(0) & STATE_BITS)
    }
}

/// What a player did to an object. The numbers are part of the interface: the compiler's `Body.Events` has the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Event {
    /// Pressed it.
    Interact = 0,
    /// Took it into a hand.
    Pickup = 1,
    /// Let go of it.
    Drop = 2,
    /// Pressed the trigger while holding it.
    PickupUseDown = 3,
    /// Released the trigger while holding it.
    PickupUseUp = 4,
}

/// What a frame gives the module.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// Seconds since the last frame.
    pub delta: f32,
    /// Seconds since the world was loaded.
    pub since_load: f32,
    /// The player's input.
    pub input: Input,
    /// What happened to which object (by index), in order. Scripts get it before their update, within its limits.
    pub events: Vec<(Event, u32)>,
    /// Everybody who is there, all of them in every frame: an empty list means nobody is.
    pub players: Vec<Player>,
    /// Owners the host changed since the last frame: object index and player's number; 0 makes the object the
    /// master's again.
    pub owners: Vec<(u32, u32)>,
    /// Synced fields that arrived: script number and the bytes its `save` gave elsewhere. Longer than 8,192 bytes
    /// are left out.
    pub states: Vec<(u32, Vec<u8>)>,
    /// Network events that arrived: script number and method name. Names over 256 UTF-16 units are left out.
    pub received: Vec<(u32, String)>,
    /// Objects the host moved, as hands do: object index and local transform, in the scene's axes as
    /// [`Object::local`](crate::Object::local). Set before anything runs; not a change of the scripts'.
    pub moved: Vec<(u32, Transform)>,
    /// Every object that is held: object index, holder's number and hand, 1 left or 2 right; all of them in every
    /// frame: what is not in the list is held by nobody. Entries with another hand or a player who is not there are
    /// left out; of two for one object the last counts.
    pub held: Vec<(u32, u32, u32)>,
}

/// What the module logged since the last [`Actor::take_log`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Log {
    /// The first lines.
    pub lines: Vec<String>,
    /// How many more there were.
    pub dropped: u64,
}

/// Why a module was stopped for good.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    /// It used up its fuel.
    Fuel,
    /// It ran longer than its time.
    Time,
    /// It asked for more memory or a larger table than allowed.
    Memory,
    /// Its calls went too deep.
    Stack,
    /// It trapped.
    Trap(String),
    /// It called the host with a handle or a string that is none.
    Call(String),
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fuel => f.write_str("out of fuel"),
            Self::Time => f.write_str("out of time"),
            Self::Memory => f.write_str("over its memory or table limit"),
            Self::Stack => f.write_str("call stack exhausted"),
            Self::Trap(text) => write!(f, "trap: {text}"),
            Self::Call(text) => write!(f, "bad call: {text}"),
        }
    }
}

/// The error a host function ends a module with.
#[derive(Debug)]
pub(crate) struct Fault(pub String);

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Fault {}

pub(crate) struct Limiter {
    memory_bytes: usize,
    table_elements: usize,
    exceeded: bool,
}

impl Limiter {
    /// Growth past the module's own maximum fails as Wasm says (-1); past ours it stops the module.
    fn growing(&mut self, desired: usize, maximum: Option<usize>, limit: usize) -> wasmtime::Result<bool> {
        if desired <= limit {
            Ok(true)
        } else if maximum.is_some_and(|m| desired > m) {
            Ok(false)
        } else {
            self.exceeded = true;
            Err(wasmtime::Error::new(Fault("over the limit".into())))
        }
    }
}

impl ResourceLimiter for Limiter {
    fn memory_growing(&mut self, _: usize, desired: usize, maximum: Option<usize>) -> wasmtime::Result<bool> {
        self.growing(desired, maximum, self.memory_bytes)
    }

    fn table_growing(&mut self, _: usize, desired: usize, maximum: Option<usize>) -> wasmtime::Result<bool> {
        self.growing(desired, maximum, self.table_elements)
    }

    fn instances(&self) -> usize {
        1
    }

    fn tables(&self) -> usize {
        1
    }

    fn memories(&self) -> usize {
        1
    }
}

/// What the host functions see.
pub(crate) struct Ctx {
    pub scene: Scene,
    pub frame: Frame,
    pub players: Players,
    pub sync: Syncing,
    /// The objects the last frame said are held.
    held: Vec<u32>,
    pub random: u64,
    pub log: Log,
    pub log_lines: usize,
    pub string_units: usize,
    limiter: Limiter,
}

/// One instance of a module with its own scene.
pub struct Actor {
    pub(crate) store: Store<Ctx>,
    pub(crate) exports: Exports,
    start: Option<TypedFunc<(), ()>>,
    update: Option<TypedFunc<(), ()>>,
    event: Option<TypedFunc<(i32, i32), ()>>,
    player_event: Option<TypedFunc<(i32, i32), ()>>,
    wants: Option<TypedFunc<i32, i32>>,
    limits: Limits,
    /// How much of the limits' slack is used up.
    late: Duration,
    started: bool,
    pub(crate) stopped: Option<Stop>,
}

/// Ticks of the epoch that last at least `time`: the current one may be nearly over.
fn ticks(time: Duration) -> u64 {
    time.as_micros().div_ceil(TICK.as_micros()) as u64 + 1
}

/// How late the calls are altogether after one that took `took`: at most the slack, though `Instant` counts a PC's
/// sleep, which epoch ticks don't.
fn late(before: Duration, took: Duration, limits: &Limits) -> Duration {
    (before + took).saturating_sub(limits.update_time).min(limits.slack)
}

impl Actor {
    /// Instantiates the module (which runs its `(start)` section, under the limits of `start`) against `scene`.
    /// `seed` starts the random numbers.
    pub fn new(host: &Host, loaded: &Loaded, scene: Scene, seed: u64) -> Result<Self, Error> {
        let limits = host.limits;
        let ctx = Ctx {
            scene,
            frame: Frame::default(),
            players: Players::default(),
            sync: Syncing::default(),
            held: Vec::new(),
            random: seed,
            log: Log::default(),
            log_lines: limits.log_lines,
            string_units: limits.string_units,
            limiter: Limiter {
                memory_bytes: limits.memory_bytes,
                table_elements: limits.table_elements,
                exceeded: false,
            },
        };
        let mut store = Store::new(&host.engine, ctx);
        store.limiter(|ctx| &mut ctx.limiter);
        let failed = |e: wasmtime::Error| Error(format!("{e:#}"));
        store.set_fuel(limits.start_fuel).map_err(failed)?;
        store.set_epoch_deadline(ticks(limits.start_time));
        let instance = host.linker.instantiate(&mut store, &loaded.module).map_err(|e| {
            Error(format!(
                "instantiation stopped: {}",
                classify(&store.data().limiter, &e)
            ))
        })?;
        let mut export = |name| {
            instance
                .get_func(&mut store, name)
                .map(|f| f.typed::<(), ()>(&store))
                .transpose()
                .map_err(failed)
        };
        let (start, update) = (export("start")?, export("update")?);
        let mut two = |name| {
            instance
                .get_func(&mut store, name)
                .map(|f| f.typed::<(i32, i32), ()>(&store))
                .transpose()
                .map_err(failed)
        };
        let (event, player_event) = (two("event")?, two("player_event")?);
        let wants = instance
            .get_func(&mut store, "wants")
            .map(|f| f.typed::<i32, i32>(&store))
            .transpose()
            .map_err(failed)?;
        let exports = Exports::of(&instance, &mut store)?;
        Ok(Self {
            store,
            exports,
            start,
            update,
            event,
            player_event,
            wants,
            limits,
            late: Duration::ZERO,
            started: false,
            stopped: None,
        })
    }

    /// Runs `start`, the first time only, with what instantiation left of the start's fuel.
    pub fn start(&mut self, frame: Frame) {
        if std::mem::replace(&mut self.started, true) || !self.list() {
            return;
        }
        self.take_in(frame);
        // The first owners are no news.
        let ctx = self.store.data_mut();
        ctx.sync.new_owners(&ctx.players);
        self.store.set_epoch_deadline(ticks(self.limits.start_time));
        self.run(self.start.clone(), ());
    }

    /// Runs `player_event` for who joined and left, `owned` for new owners, `load` for the frame's states, `receive`
    /// for network events, `event` for each of the frame's events, then `update`. Does nothing once stopped.
    pub fn update(&mut self, mut frame: Frame) {
        if !self.list() {
            return;
        }
        // An actor that was never started does not get to use the start's fuel here.
        self.started = true;
        if self.store.set_fuel(self.limits.update_fuel).is_err() {
            return;
        }
        let events = std::mem::take(&mut frame.events);
        let states = std::mem::take(&mut frame.states);
        let received = std::mem::take(&mut frame.received);
        let back = self.store.data_mut().sync.new_frame();
        self.take_in(frame);
        let news = self.store.data_mut().players.news();
        self.timed(|actor| {
            for (event, player) in news {
                if actor.stopped.is_none() {
                    actor.run(actor.player_event.clone(), (event, player as i32));
                }
            }
            actor.store.data_mut().players.forget_gone();
            actor.tell_owners();
            actor.load_states(states);
            actor.receive(back.into_iter().chain(received));
            for (event, object) in events {
                if actor.stopped.is_none() && (object as usize) < actor.scene().len() {
                    actor.run(actor.event.clone(), (event as i32, object as i32 + 1));
                }
            }
            if actor.stopped.is_none() {
                actor.run(actor.update.clone(), ());
            }
        });
    }

    /// Runs `call` with the time of an update and what is left of the slack, and counts how late it was.
    fn timed<T>(&mut self, call: impl FnOnce(&mut Self) -> T) -> T {
        let left = self.limits.slack.saturating_sub(self.late);
        self.store.set_epoch_deadline(ticks(self.limits.update_time + left));
        let since = Instant::now();
        let result = call(self);
        self.late = late(self.late, since.elapsed(), &self.limits);
        result
    }

    /// Keeps the frame for the imports; its players, owners and what hands did go to what lives across frames.
    fn take_in(&mut self, mut frame: Frame) {
        let ctx = self.store.data_mut();
        let players = std::mem::take(&mut frame.players);
        let owners = std::mem::take(&mut frame.owners);
        ctx.players.take_in(players, owners, ctx.scene.len());
        for (object, local) in std::mem::take(&mut frame.moved) {
            ctx.scene.set_local(object, local);
        }
        for object in std::mem::take(&mut ctx.held) {
            ctx.scene.components_mut().hold(object, 0, 0);
        }
        for (object, player, hand) in std::mem::take(&mut frame.held) {
            if matches!(hand, 1 | 2) && ctx.players.get(player).is_some() {
                ctx.scene.components_mut().hold(object, player, hand);
                ctx.held.push(object);
            }
        }
        ctx.frame = frame;
    }

    /// Which events a script on this object has a method for, a bit for each [`Event`] by its number. 0 without the
    /// module's `wants`, for an object that does not exist and once stopped. Runs within the limits of an update.
    pub fn wants(&mut self, object: u32) -> u32 {
        if self.stopped.is_some() || object as usize >= self.scene().len() {
            return 0;
        }
        let bits = self.aside(|actor| actor.run(actor.wants.clone(), object as i32 + 1));
        bits.flatten().map_or(0, |bits| bits as u32)
    }

    /// Runs `call` between frames: within the limits of an update, and the fuel there was is put back, so that what
    /// is asked before `start` leaves the start's as it was. A late one uses up slack, a quick one gives none back:
    /// many of them in a row would refill it, and a module late in every update would never be stopped.
    pub(crate) fn aside<T>(&mut self, call: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let left = self.store.get_fuel().ok()?;
        self.store.set_fuel(self.limits.update_fuel).ok()?;
        let before = self.late;
        let result = self.timed(call);
        self.late = self.late.max(before);
        // Cannot fail: the fuel could be set above.
        let _ = self.store.set_fuel(left);
        Some(result)
    }

    pub(crate) fn run<P: WasmParams, R: WasmResults>(
        &mut self,
        function: Option<TypedFunc<P, R>>,
        params: P,
    ) -> Option<R> {
        match function?.call(&mut self.store, params) {
            Ok(result) => Some(result),
            Err(e) => {
                self.stopped = Some(classify(&self.store.data().limiter, &e));
                None
            }
        }
    }

    /// The scene.
    pub fn scene(&self) -> &Scene {
        &self.store.data().scene
    }

    /// The scene, to change between calls.
    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.store.data_mut().scene
    }

    /// Why the module was stopped, if it was. What it changed before stays.
    pub fn stopped(&self) -> Option<&Stop> {
        self.stopped.as_ref()
    }

    /// The number of the object's owner: who took it, else the master; 0 for nobody.
    pub fn owner(&self, object: u32) -> u32 {
        self.store.data().players.owner(object)
    }

    /// The owners the scripts changed since the last call, each object once: object index and player's number.
    pub fn take_owners(&mut self) -> Vec<(u32, u32)> {
        self.store.data_mut().players.take_owners()
    }

    /// The local player's values the scripts set since the last call, by their numbers, 4 to 8 (ADR 0295).
    pub fn take_speeds(&mut self) -> Vec<(u32, f32)> {
        self.store.data_mut().players.take_speeds()
    }

    /// The log so far; call once a frame.
    pub fn take_log(&mut self) -> Log {
        std::mem::take(&mut self.store.data_mut().log)
    }
}

fn classify(limiter: &Limiter, error: &wasmtime::Error) -> Stop {
    if limiter.exceeded {
        return Stop::Memory;
    }
    match error.downcast_ref::<Trap>() {
        Some(Trap::OutOfFuel) => Stop::Fuel,
        Some(Trap::Interrupt) => Stop::Time,
        Some(Trap::StackOverflow) => Stop::Stack,
        Some(trap) => Stop::Trap(trap.to_string()),
        None => match error.downcast_ref::<Fault>() {
            Some(fault) => Stop::Call(fault.0.clone()),
            None => Stop::Trap(format!("{error:#}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slack_is_used_by_late_calls_and_given_back_by_quick_ones() {
        let ms = Duration::from_millis;
        let limits = Limits {
            update_time: ms(20),
            slack: ms(1000),
            ..Limits::default()
        };
        let mut behind = late(Duration::ZERO, ms(520), &limits);
        assert_eq!(behind, ms(500));
        for _ in 0..25 {
            behind = late(behind, Duration::ZERO, &limits);
        }
        assert_eq!(behind, Duration::ZERO);
        assert_eq!(late(behind, Duration::ZERO, &limits), Duration::ZERO);
        assert_eq!(late(ms(900), ms(5000), &limits), ms(1000));
    }
}
