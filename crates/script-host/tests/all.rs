//! The script host's tests (ADR 0208), with the helpers they share: modules written as WAT text.

mod cache;
mod compiled;
mod components;
mod events;
mod generate;
mod imports;
mod limits;
mod pickups;
mod players;
mod random;
mod scene;
mod sync;

use std::time::Duration;

use civbb_format::math::Transform;
use civbb_script_host::{Actor, Host, Limits, MODULE, Object, Scene, interface};

/// Limits with time to spare, so that a busy machine does not stop an honest module.
pub fn patient() -> Limits {
    Limits {
        update_time: Duration::from_secs(10),
        start_time: Duration::from_secs(10),
        ..Limits::default()
    }
}

/// The import of one host function, typed as `api.txt` has it, under `$name`.
pub fn import(name: &str) -> String {
    let api = interface();
    let line = api
        .lines()
        .find(|l| l.split('(').next() == Some(name))
        .unwrap_or_else(|| panic!("no import {name}"));
    let (params, results) = line[name.len()..].split_once(" -> ").expect("a signature");
    let types = |list: &str| list.trim_matches(['(', ')']).replace(',', "");
    format!(
        r#"(import "{MODULE}" "{name}" (func ${name} (param {}) (result {})))"#,
        types(params),
        types(results)
    )
}

/// A module with these imports, one page of memory and `body`.
pub fn module(imports: &[&str], body: &str) -> Vec<u8> {
    let imports: String = imports.iter().map(|n| import(n)).collect();
    wasm(&format!(r#"(module {imports} (memory (export "memory") 1) {body})"#))
}

/// The binary of a module in WAT text.
pub fn wasm(text: &str) -> Vec<u8> {
    wat::parse_str(text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// An object at `translation` under `parent`.
pub fn at(parent: Option<u32>, translation: [f32; 3]) -> Object {
    Object {
        parent,
        local: Transform {
            translation,
            ..Transform::IDENTITY
        },
        active: true,
    }
}

/// An actor of this module over these objects.
pub fn actor(host: &Host, wasm: &[u8], objects: Vec<Object>) -> Actor {
    let loaded = host.load(wasm, None).expect("loads");
    Actor::new(host, &loaded, Scene::new(objects).expect("a scene"), 1).expect("an actor")
}
