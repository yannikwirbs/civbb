//! Runs the Wasm module made from a world's scripts, untrusted, within limits (ADR 0278): the host and its limits.
//!
//! A [`Host`] loads a module ([`Host::load`]); an [`Actor`] runs it against a [`Scene`] of its own, calling its `start` once
//! and `update` once a frame. A module that traps or passes a limit is stopped for good ([`Stop`]).

mod actor;
mod api;
mod cache;
mod components;
mod players;
mod scene;
mod sync;

use std::fmt;
use std::path::Path;
use std::thread;
use std::time::Duration;

use wasmtime::{Config, Engine, ExternType, FuncType, Linker, Module, OptLevel};

pub use actor::{Actor, Event, Frame, Input, Log, Stop};
pub use api::{MODULE, interface};
pub use components::{AssetKind, Components, Deed, Deeds, Kind, Property, Target, Value};
pub use players::Player;
pub use scene::{MAX_DEPTH, MAX_OBJECTS, Object, Scene};
pub use sync::{Mode, Recipient, Send, Sends, Synced};

/// How often the epoch advances; the time limits are counted in these.
const TICK: Duration = Duration::from_millis(5);
/// A Wasm memory page.
const PAGE: u64 = 65536;

/// What a module may use.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Size of the Wasm file.
    pub module_bytes: usize,
    /// Size of its one memory.
    pub memory_bytes: usize,
    /// Elements of its one table.
    pub table_elements: usize,
    /// Fuel (about one per instruction) for one `update`.
    pub update_fuel: u64,
    /// Fuel for instantiation and `start` together.
    pub start_fuel: u64,
    /// Wall time for one `update`, on average (see `slack`); the backstop for what costs hardly any fuel (bulk
    /// instructions, host calls).
    pub update_time: Duration,
    /// What updates, and what is asked between frames, may be late altogether, as on a loaded PC: a call that takes
    /// longer than `update_time` uses it up by the difference, a quicker update gives back what it left (ADR 0327).
    pub slack: Duration,
    /// Wall time for instantiation, and again for `start`.
    pub start_time: Duration,
    /// Wasm stack.
    pub stack_bytes: usize,
    /// Log lines kept until they are taken (once a frame); more are only counted.
    pub log_lines: usize,
    /// UTF-16 units of a log line that are kept, and the longest name a script may pass.
    pub string_units: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            module_bytes: 4 << 20,
            memory_bytes: 16 << 20,
            table_elements: 10_000,
            update_fuel: 4_000_000,
            start_fuel: 200_000_000,
            update_time: Duration::from_millis(20),
            slack: Duration::from_secs(1),
            start_time: Duration::from_secs(1),
            stack_bytes: 256 << 10,
            log_lines: 64,
            string_units: 256,
        }
    }
}

/// Why a module was not loaded or an actor not made, as readable text.
#[derive(Clone, Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// A module that passed the checks, ready to make actors of.
#[derive(Clone, Debug)]
pub struct Loaded {
    module: Module,
    /// Whether it came compiled from the cache.
    pub from_cache: bool,
}

/// The Wasm engine, the imports a module may use and the limits.
pub struct Host {
    engine: Engine,
    linker: Linker<actor::Ctx>,
    limits: Limits,
}

impl Host {
    /// A host with these limits. Starts the thread that advances the epoch; it ends when the host and everything made
    /// from it are dropped.
    pub fn new(limits: Limits) -> Result<Self, Error> {
        let failed = |e: wasmtime::Error| Error(format!("no Wasm engine: {e:#}"));
        let engine = Engine::new(&config(&limits)).map_err(failed)?;
        let mut linker = Linker::new(&engine);
        api::link(&mut linker).map_err(failed)?;
        let weak = engine.weak();
        thread::Builder::new()
            .name("script-epoch".into())
            .spawn(move || {
                loop {
                    thread::sleep(TICK);
                    match weak.upgrade() {
                        Some(engine) => engine.increment_epoch(),
                        None => break,
                    }
                }
            })
            .map_err(|e| Error(format!("no epoch thread: {e}")))?;
        Ok(Self { engine, linker, limits })
    }

    /// Loads an untrusted module and checks its imports, exports and declared sizes.
    ///
    /// With `cache`, a directory, the compiled module is kept there and taken from there the next time. **The cache holds
    /// machine code this program runs: it must be the user's own data folder and nothing from the network may ever be
    /// written into it.** A cache that cannot be read or written is no error.
    ///
    /// Compiling is bounded only by the module's size: call this off the frame's thread.
    pub fn load(&self, wasm: &[u8], cache: Option<&Path>) -> Result<Loaded, Error> {
        if wasm.len() > self.limits.module_bytes {
            return Err(Error(format!(
                "module of {} bytes, more than {}",
                wasm.len(),
                self.limits.module_bytes
            )));
        }
        let key = blake3::hash(wasm);
        let cached = cache.and_then(|dir| cache::read(&self.engine, dir, &key));
        let from_cache = cached.is_some();
        let module = match cached {
            Some(module) => module,
            None => Module::from_binary(&self.engine, wasm).map_err(|e| Error(format!("not a valid module: {e:#}")))?,
        };
        self.check(&module)?;
        if let Some(dir) = cache.filter(|_| !from_cache) {
            cache::write(dir, &key, &module);
        }
        Ok(Loaded { module, from_cache })
    }

    fn check(&self, module: &Module) -> Result<(), Error> {
        for import in module.imports() {
            let (from, name) = (import.module(), import.name());
            let want = (from == MODULE).then(|| api::signature(name)).flatten();
            let Some(want) = want else {
                return Err(Error(format!("unknown import `{from}.{name}`")));
            };
            let ExternType::Func(ty) = import.ty() else {
                return Err(Error(format!(
                    "import `{from}.{name}` is a function, not something else"
                )));
            };
            let got = signature_of(&ty);
            if got != want {
                return Err(Error(format!("import `{from}.{name}` has type {got}, not {want}")));
            }
        }
        if !matches!(module.get_export("memory"), Some(ExternType::Memory(_))) {
            return Err(Error("no memory exported as `memory`".into()));
        }
        for (name, want) in [
            ("start", "() -> ()"),
            ("update", "() -> ()"),
            ("event", "(i32, i32) -> ()"),
            ("player_event", "(i32, i32) -> ()"),
            ("wants", "(i32) -> (i32)"),
            ("scripts", "() -> (i32)"),
            ("object_of", "(i32) -> (i32)"),
            ("sync", "(i32) -> (i32)"),
            ("save", "(i32) -> ()"),
            ("load", "(i32, i32) -> ()"),
            ("receive", "(i32, i32) -> ()"),
            ("owned", "(i32, i32) -> ()"),
        ] {
            match module.get_export(name) {
                None => {}
                Some(ExternType::Func(ty)) if signature_of(&ty) == want => {}
                Some(_) => return Err(Error(format!("export `{name}` is not a function {want}"))),
            }
        }
        let needs = module.resources_required();
        let memory = needs.max_initial_memory_size.unwrap_or(0).saturating_mul(PAGE);
        if memory > self.limits.memory_bytes as u64 {
            return Err(Error(format!(
                "declares {memory} bytes of memory, more than {}",
                self.limits.memory_bytes
            )));
        }
        let table = needs.max_initial_table_size.unwrap_or(0);
        if needs.num_tables > 1 || table > self.limits.table_elements as u64 {
            return Err(Error(format!(
                "declares {} tables of up to {table} elements; one of {} is allowed",
                needs.num_tables, self.limits.table_elements
            )));
        }
        Ok(())
    }
}

/// `(i32, f32) -> (f32)`, as `api.txt` writes it.
fn signature_of(ty: &FuncType) -> String {
    let list = |types: Vec<String>| types.join(", ");
    format!(
        "({}) -> ({})",
        list(ty.params().map(|t| t.to_string()).collect()),
        list(ty.results().map(|t| t.to_string()).collect())
    )
}

/// The one place with the engine's and the compiler's settings.
fn config(limits: &Limits) -> Config {
    let mut config = Config::new();
    config
        .consume_fuel(true)
        .epoch_interruption(true)
        .max_wasm_stack(limits.stack_bytes)
        .cranelift_opt_level(OptLevel::Speed)
        // Threads, GC, exceptions and the component model are not even compiled in.
        .wasm_memory64(false)
        .wasm_multi_memory(false)
        .wasm_relaxed_simd(false)
        .wasm_tail_call(false)
        .wasm_multi_value(true)
        .wasm_bulk_memory(true)
        .wasm_simd(true);
    config
}
