//! Modules that call random imports with random arguments, made from bytes. The test `random` and the fuzz target
//! `script_module` (which includes this file) share it.

use std::fmt::Write as _;
use std::time::Duration;

use civbb_format::math::Transform;
use civbb_script_host::{
    Actor, AssetKind, Event, Frame, Host, Input, Kind, Limits, MODULE, Object, Player, Scene, Stop, interface,
};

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

/// A few objects with parents, one of them of scale 0; two with every component, and one asset of each type.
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
    let all = (Kind::Pickup.bit() << 1) - 1;
    let assets = [
        AssetKind::Material,
        AssetKind::Mesh,
        AssetKind::Texture,
        AssetKind::Clip,
    ];
    Scene::new(vec![
        object(None, 2.0),
        object(Some(0), 1.0),
        object(Some(1), 0.0),
        object(Some(2), 1.0),
    ])
    .and_then(|scene| scene.with_components(vec![all, all, 0, 0], assets.into()))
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
/// the name "Jump" at 0. `start` gives that name and "Ju" their numbers first.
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
        let string = matches!(*name, "button" | "axis" | "log" | "name_id");
        // Calls whose first number is a script's.
        let of_script = matches!(*name, "send" | "request_state");
        let material = name.contains("material");
        // The numbers of the properties of the type the call is for.
        let properties: Option<&[u8]> = match *name {
            "get_number" | "set_number" => Some(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 19, 20]),
            "get_vector" | "set_vector" => Some(&[11, 12, 13, 14]),
            "get_asset" | "set_asset" => Some(&[15, 16, 17]),
            "text_length" | "get_text" | "set_text" => Some(&[18, 21, 22]),
            _ => None,
        };
        // Calls that only the objects with components take.
        let needs_component = properties.is_some()
            || matches!(
                *name,
                "play" | "stop" | "play_one_shot" | "render_probe" | "drop" | "blend_shape" | "set_blend_shape"
            );
        let mut property = 0;
        // Calls whose first number is a player's.
        let of_player = name.starts_with("player_") && !matches!(*name, "player_at" | "player_count")
            || *name == "set_player_number";
        for (i, &param) in params.iter().enumerate() {
            let value = match param {
                // One of the two players the frames have.
                "i32" if (of_player && i == 0) || (*name, i) == ("set_owner", 1) => {
                    bytes.pick(|b| (b % 2 + 1).to_string(), &["0", "3", "-1"])
                }
                "i32" if (*name, i) == ("player_name", 1) => {
                    bytes.pick(|b| (b % 32 * 2).to_string(), &["1", "65534", "65536", "-2"])
                }
                "i32" if of_script && i == 0 => bytes.pick(|b| (b % 2).to_string(), &["2", "3", "-1"]),
                "i32" if (*name, i) == ("send", 1) => bytes.pick(|b| (b % 4).to_string(), &["4", "-1"]),
                "i32" if (*name, i) == ("send", 2) || matches!((*name, i), ("state", 0) | ("read_state", 0)) => {
                    bytes.pick(|b| (b % 32 * 2).to_string(), &["1", "65534", "65536", "-2"])
                }
                "i32" if (*name, i) == ("send", 3) || (*name, i) == ("state", 1) => {
                    bytes.pick(|b| (b % 5).to_string(), &["256", "257", "8192", "8193", "-1"])
                }
                // A value's number.
                "i32" if of_player && name.ends_with("number") && i == 1 => {
                    bytes.pick(|b| (b % 9).to_string(), &["9", "-1"])
                }
                "i32" if *name == "asset_kind" => bytes.pick(
                    |b| (1073741825 + u32::from(b % 4)).to_string(),
                    &["0", "1", "-1", "1073741824", "1073741829"],
                ),
                "i32" if needs_component && i == 0 => {
                    bytes.pick(|b| (b % 2 + 1).to_string(), &["0", "3", "-1", "1073741825"])
                }
                "i32" if properties.is_some() && i == 1 => {
                    let numbers = properties.unwrap_or_default();
                    property = numbers[usize::from(bytes.next()) % numbers.len()];
                    bytes.pick(|_| property.to_string(), &["0", "11", "15", "18", "23", "25", "-1"])
                }
                "i32" if (*name, i) == ("set_text", 2) || (*name, i) == ("get_text", 2) => {
                    bytes.pick(|b| (b % 32 * 2).to_string(), &["1", "65534", "65536", "-2"])
                }
                "i32" if (*name, i) == ("set_text", 3) => bytes.pick(
                    |b| (b % 5).to_string(),
                    &["16384", "16385", "40000", "-1", "2147483647"],
                ),
                // The asset of the property's type: a material, a mesh or a clip.
                "i32" if (*name, i) == ("set_asset", 2) => {
                    let asset = [1073741825u32, 1073741826, 1073741828][usize::from(property.saturating_sub(15) % 3)];
                    bytes.pick(|_| asset.to_string(), &["0", "1", "-1", "1073741829"])
                }
                "i32" if (material && i == 0) || matches!((*name, i), ("play_at", 0) | ("play_one_shot", 1)) => {
                    let asset = if material { "1073741825" } else { "1073741828" };
                    bytes.pick(|_| asset.into(), &["0", "1", "-1", "1073741826", "1073741829"])
                }
                "i32" if (*name, i) == ("set_material_asset", 2) => {
                    bytes.pick(|_| "1073741827".into(), &["0", "1", "-1", "1073741825", "1073741829"])
                }
                // One of the two names `start` gives first.
                "i32" if material && i == 1 => bytes.pick(|b| (b % 2 + 1).to_string(), &["0", "3", "-1"]),
                "i32" if (*name, i) == ("set_material_matrix", 2) => bytes.pick(|b| (b % 4).to_string(), &["4", "-1"]),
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
    // Where alone `state` and `read_state` do not stop the module.
    let (state, length, read) = (bytes.next() % 32, bytes.next() % 40, bytes.next() % 32 * 2);
    format!(
        r#"(module {imports} (memory (export "memory") 1 64) (data (i32.const 0) "J\00u\00m\00p\00")
           (func (export "start") i32.const 0 i32.const 4 call $name_id drop i32.const 0 i32.const 2 call $name_id drop
             {start}) (func (export "update") {update})
           (func (export "event") (param i32 i32) {start}) (func (export "player_event") (param i32 i32) {start})
           (func (export "scripts") (result i32) i32.const 2)
           (func (export "object_of") (param i32) (result i32) local.get 0 i32.const 1 i32.add)
           (func (export "sync") (param i32) (result i32) local.get 0 i32.const 1 i32.add)
           (func (export "save") (param i32) i32.const {state} i32.const {length} call $state {update})
           (func (export "load") (param i32 i32) i32.const {read} call $read_state {start})
           (func (export "receive") (param i32 i32) i32.const {read} call $read_state {update})
           (func (export "owned") (param i32 i32) {start}))"#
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
        players: [(1, "Ann"), (2, "Bob")]
            .map(|(number, name)| Player {
                number,
                name: name.into(),
                local: number == 1,
                master: number == 1,
                vr: false,
                places: vec![(0, [1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0])],
            })
            .into(),
        owners: vec![(1, 2)],
        states: vec![(0, vec![1, 2, 3])],
        received: vec![(1, "Go".into())],
        // A good one, one that is no number and one past the objects.
        moved: vec![
            (3, Transform::IDENTITY),
            (
                1,
                Transform {
                    translation: [f32::NAN; 3],
                    ..Transform::IDENTITY
                },
            ),
            (9, Transform::IDENTITY),
        ],
        // A good one, a player who is not there and an object without a pickup.
        held: vec![(0, 1, 1), (1, 3, 2), (2, 1, 1)],
    };
    let _ = actor.scripts();
    actor.start(frame.clone());
    actor.update(frame.clone());
    let _ = (actor.save(0), actor.take_requests(), actor.take_sends());
    // Other owners, so that there is news.
    actor.update(Frame {
        owners: vec![(0, 2), (1, 1)],
        ..frame
    });
    let _ = actor.save(1);
    let _ = (actor.wants(0), actor.scene_mut().take_changed(), actor.take_log());
    let _ = (actor.take_owners(), actor.take_speeds());
    let components = actor.scene_mut().components_mut();
    let _ = (components.take_changes(), components.take_deeds());
    actor
        .stopped()
        .map_or(Outcome::Finished, |stop| Outcome::Stopped(stop.clone()))
}
