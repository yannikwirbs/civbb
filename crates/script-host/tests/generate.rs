//! Modules that call random imports with random arguments, made from bytes. The test `random` and the fuzz target
//! `script_module` (which includes this file) share it.

use std::fmt::Write as _;
use std::time::Duration;

use civbb_format::math::Transform;
use civbb_script_host::{Actor, Event, Frame, Host, Input, Limits, MODULE, Object, Scene, Stop, interface};

/// How a module ended.
#[derive(Debug)]
#[allow(dead_code)] // The test only counts; `Debug` shows why in a crash.
pub enum Outcome {
    /// `Host::load` or `Actor::new` refused it.
    Refused(String),
    /// Its calls all returned.
    Finished,
    /// It was stopped.
    Stopped(Stop),
}

/// A host with small limits.
pub fn host() -> Host {
    Host::new(Limits {
        module_bytes: 64 << 10,
        memory_bytes: 1 << 20,
        table_elements: 100,
        update_fuel: 100_000,
        start_fuel: 100_000,
        update_time: Duration::from_secs(1),
        start_time: Duration::from_secs(1),
        ..Limits::default()
    })
    .expect("a host")
}

/// A few objects with parents, one of them of scale 0.
fn scene() -> Scene {
    let object = |parent, scale| Object {
        parent,
        local: Transform {
            translation: [1.0, 2.0, 3.0],
            scale: [scale; 3],
            ..Transform::IDENTITY
        },
        active: true,
    };
    Scene::new(vec![
        object(None, 2.0),
        object(Some(0), 1.0),
        object(Some(1), 0.0),
        object(Some(2), 1.0),
    ])
    .expect("a scene")
}

/// The bytes left.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn next(&mut self) -> u8 {
        let Some((&first, rest)) = self.0.split_first() else {
            return 0;
        };
        self.0 = rest;
        first
    }

    /// Mostly `usual(byte)`, else one of `odd`.
    fn pick(&mut self, usual: impl Fn(u8) -> String, odd: &[&str]) -> String {
        match self.next() {
            b @ 0..240 => usual(b),
            b => odd[b as usize % odd.len()].into(),
        }
    }
}

/// The WAT text of a module whose `start` and `update` make the calls `data` describes, over a memory that holds
/// the name "Jump" at 0.
pub fn script(data: &[u8]) -> String {
    let api = interface();
    let mut imports = String::new();
    let functions: Vec<(&str, Vec<&str>, usize)> = api
        .lines()
        .map(|line| {
            let (name, rest) = line.split_once('(').expect("a signature");
            let (params, results) = rest.split_once(") -> (").expect("a signature");
            let params: Vec<&str> = params.split(", ").filter(|p| !p.is_empty()).collect();
            let results: Vec<&str> = results
                .trim_end_matches(')')
                .split(", ")
                .filter(|p| !p.is_empty())
                .collect();
            let _ = writeln!(
                imports,
                r#"(import "{MODULE}" "{name}" (func ${name} (param {}) (result {})))"#,
                params.join(" "),
                results.join(" ")
            );
            (name, params, results.len())
        })
        .collect();
    let mut bytes = Bytes(data);
    let mut bodies = [String::new(), String::new()];
    for n in 0..64 {
        if bytes.0.is_empty() {
            break;
        }
        let body = &mut bodies[n % 2];
        let which = bytes.next() as usize % (functions.len() + 1);
        let Some((name, params, results)) = functions.get(which) else {
            let _ = writeln!(body, "i32.const {} memory.grow drop", bytes.next() / 8);
            continue;
        };
        let string = matches!(*name, "button" | "axis" | "log");
        for (i, &param) in params.iter().enumerate() {
            let value = match param {
                "i32" if string && i == 0 => bytes.pick(|b| (b % 32 * 2).to_string(), &["1", "65534", "65536", "-2"]),
                "i32" if string => bytes.pick(|b| (b % 5).to_string(), &["256", "257", "40000", "-1", "2147483647"]),
                "i32" if *name == "key" || i > 0 => bytes.next().to_string(),
                "i32" => bytes.pick(|b| (b % 4 + 1).to_string(), &["0", "5", "-1", "1048576", "-2147483648"]),
                _ => bytes.pick(
                    |b| ((f32::from(b) - 80.0) / 8.0).to_string(),
                    &["nan", "inf", "-inf", "-0", "0x1.fffffep+127", "0x1p-149", "1e30"],
                ),
            };
            let _ = writeln!(body, "{param}.const {value}");
        }
        let _ = writeln!(body, "call ${name} {}", "drop ".repeat(*results));
    }
    let [start, update] = bodies;
    format!(
        r#"(module {imports} (memory (export "memory") 1 64) (data (i32.const 0) "J\00u\00m\00p\00")
           (func (export "start") {start}) (func (export "update") {update})
           (func (export "event") (param i32 i32) {start}))"#
    )
}

/// Loads a module and, if it loads, runs `start` and two updates.
pub fn run(host: &Host, wasm: &[u8]) -> Outcome {
    let made = host
        .load(wasm, None)
        .and_then(|loaded| Actor::new(host, &loaded, scene(), 7));
    let mut actor = match made {
        Ok(actor) => actor,
        Err(error) => return Outcome::Refused(error.to_string()),
    };
    let input = Input {
        keys: [(32, 1)].into(),
        buttons: [("Jump".into(), 2)].into(),
        axes: [("Jump".into(), 0.5)].into(),
    };
    let frame = Frame {
        delta: 0.02,
        since_load: 1.0,
        input,
        events: vec![(Event::Interact, 0)],
    };
    actor.start(frame.clone());
    actor.update(frame.clone());
    actor.update(frame);
    let _ = (actor.scene_mut().take_changed(), actor.take_log());
    actor
        .stopped()
        .map_or(Outcome::Finished, |stop| Outcome::Stopped(stop.clone()))
}
