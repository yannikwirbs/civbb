//! One running module: its scene, its frame's input, its log, and why it was stopped (ADR 0278).

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use wasmtime::{ResourceLimiter, Store, Trap, TypedFunc};

use crate::{Error, Host, Limits, Loaded, Scene, TICK};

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

/// What a frame gives the module.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// Seconds since the last frame.
    pub delta: f32,
    /// Seconds since the world was loaded.
    pub since_load: f32,
    /// The player's input.
    pub input: Input,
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
    pub random: u64,
    pub log: Log,
    pub log_lines: usize,
    pub string_units: usize,
    limiter: Limiter,
}

/// One instance of a module with its own scene.
pub struct Actor {
    store: Store<Ctx>,
    start: Option<TypedFunc<(), ()>>,
    update: Option<TypedFunc<(), ()>>,
    limits: Limits,
    started: bool,
    stopped: Option<Stop>,
}

/// Ticks of the epoch that last at least `time`: the current one may be nearly over.
fn ticks(time: Duration) -> u64 {
    time.as_micros().div_ceil(TICK.as_micros()) as u64 + 1
}

impl Actor {
    /// Instantiates the module (which runs its `(start)` section, under the limits of `start`) against `scene`.
    /// `seed` starts the random numbers.
    pub fn new(host: &Host, loaded: &Loaded, scene: Scene, seed: u64) -> Result<Self, Error> {
        let limits = host.limits;
        let ctx = Ctx {
            scene,
            frame: Frame::default(),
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
        Ok(Self {
            store,
            start,
            update,
            limits,
            started: false,
            stopped: None,
        })
    }

    /// Runs `start`, the first time only, with what instantiation left of the start's fuel.
    pub fn start(&mut self, frame: Frame) {
        if std::mem::replace(&mut self.started, true) || self.stopped.is_some() {
            return;
        }
        self.run(self.start.clone(), frame, self.limits.start_time);
    }

    /// Runs `update` for a frame. Does nothing once stopped.
    pub fn update(&mut self, frame: Frame) {
        if self.stopped.is_some() {
            return;
        }
        // An actor that was never started does not get to use the start's fuel here.
        self.started = true;
        if self.store.set_fuel(self.limits.update_fuel).is_ok() {
            self.run(self.update.clone(), frame, self.limits.update_time);
        }
    }

    fn run(&mut self, function: Option<TypedFunc<(), ()>>, frame: Frame, time: Duration) {
        self.store.data_mut().frame = frame;
        let Some(function) = function else { return };
        self.store.set_epoch_deadline(ticks(time));
        if let Err(e) = function.call(&mut self.store, ()) {
            self.stopped = Some(classify(&self.store.data().limiter, &e));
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
