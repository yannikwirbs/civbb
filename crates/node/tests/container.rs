//! The files the node's image is run with (ADR 0277) agree with the node: the wire version in their tags, the line that
//! says it is ready and the flags they start it with.

use civbb_protocol::VERSION;
use serde_json::Value;

const EGG: &str = include_str!("../../../tools/docker/egg-civbb-node.json");
const COMPOSE: &str = include_str!("../../../tools/docker/compose.yml");
const ENTRYPOINT: &str = include_str!("../../../tools/docker/entrypoint.sh");
const MAIN: &str = include_str!("../src/main.rs");
const SETTINGS: &str = include_str!("../src/settings.rs");
const DOCKERFILE: &str = include_str!("../../../tools/docker/Dockerfile");
const TOOLCHAIN: &str = include_str!("../../../rust-toolchain.toml");

fn egg() -> Value {
    serde_json::from_str(EGG).expect("the egg is JSON")
}

fn strings(map: &Value) -> Vec<&str> {
    let map = map.as_object().expect("an object");
    map.values().map(|v| v.as_str().expect("a string")).collect()
}

#[test]
fn the_egg_and_compose_name_the_image_of_this_wire_version() {
    let image = format!("ghcr.io/yannikwirbs/civbb-node:wire-{VERSION}");
    assert_eq!(strings(&egg()["docker_images"]), [image.as_str()]);
    assert!(
        COMPOSE.lines().any(|l| l.trim() == format!("image: {image}")),
        "compose.yml"
    );
}

#[test]
fn the_egg_waits_for_what_the_node_prints() {
    let egg = egg();
    let startup = egg["config"]["startup"].as_str().expect("a string of JSON");
    let startup: Value = serde_json::from_str(startup).expect("JSON");
    let done = startup["done"].as_str().expect("the line that says it is ready");
    assert!(MAIN.contains(done), "{done}");
}

#[test]
fn the_node_takes_the_flags_it_is_started_with() {
    let egg = egg();
    let mut commands = strings(&egg["startup_commands"]);
    let (_, default) = ENTRYPOINT.split_once("set -- civbb-node serve").expect("its command");
    commands.push(default.split_once("\n    fi").expect("its end").0);
    for command in commands {
        let flags: Vec<&str> = command.split_whitespace().filter(|w| w.starts_with("--")).collect();
        assert!(!flags.is_empty(), "{command}");
        for flag in flags {
            assert!(SETTINGS.contains(&format!("\"{flag}\" =>")), "{flag}");
        }
    }
    assert!(ENTRYPOINT.contains("--flight") && SETTINGS.contains("\"--flight\" =>"));
}

#[test]
fn the_image_is_built_by_the_pinned_rust() {
    let pinned = TOOLCHAIN.lines().find_map(|l| l.strip_prefix("channel = \""));
    let pinned = pinned.expect("a channel").trim_end_matches('"');
    assert!(DOCKERFILE.contains(&format!("FROM rust:{pinned}-")), "{pinned}");
    assert!(DOCKERFILE.contains(&format!("RUSTUP_TOOLCHAIN={pinned}\n")), "{pinned}");
}
