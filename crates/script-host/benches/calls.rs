//! What the script host's calls cost (ADR 0278): `cargo bench -p civbb-script-host --bench calls`.

use std::time::{Duration, Instant};

use civbb_format::math::Transform;
use civbb_script_host::{Actor, Frame, Host, Limits, MODULE, Object, Scene};

const TURNS: u32 = 1_000_000;

/// A module whose `update` makes `turns` of `body`.
fn looping(turns: u32, body: &str) -> Vec<u8> {
    let import = |name: &str, params: &str, results: &str| {
        format!(r#"(import "{MODULE}" "{name}" (func ${name} {params} {results}))"#)
    };
    let imports = [
        import("time_delta", "", "(result f32)"),
        import("local_position", "(param i32)", "(result f32 f32 f32)"),
        import("set_local_position", "(param i32 f32 f32 f32)", ""),
        import("position", "(param i32)", "(result f32 f32 f32)"),
    ]
    .concat();
    let text = format!(
        r#"(module {imports} (memory (export "memory") 1)
             (func (export "update") (local i32)
               (loop $l {body} local.get 0 i32.const 1 i32.add local.tee 0 i32.const {turns} i32.lt_u br_if $l)))"#
    );
    wat::parse_str(text).expect("a module")
}

/// Three objects in a chain.
fn scene() -> Scene {
    let local = Transform {
        translation: [1.0, 2.0, 3.0],
        ..Transform::IDENTITY
    };
    let object = |parent| Object {
        parent,
        local,
        active: true,
    };
    Scene::new(vec![object(None), object(Some(0)), object(Some(1))]).expect("a scene")
}

/// Time of one update, averaged over `runs`.
fn update(host: &Host, wasm: &[u8], runs: u32) -> Duration {
    let loaded = host.load(wasm, None).expect("loads");
    let mut actor = Actor::new(host, &loaded, scene(), 1).expect("an actor");
    let since = Instant::now();
    for _ in 0..runs {
        actor.update(Frame::default());
    }
    let time = since.elapsed() / runs;
    assert_eq!(actor.stopped(), None);
    time
}

fn main() {
    let host = Host::new(Limits {
        update_fuel: u64::MAX / 2,
        update_time: Duration::from_secs(60),
        ..Limits::default()
    })
    .expect("a host");
    let per_turn = |body: &str| update(&host, &looping(TURNS, body), 10).as_secs_f64() * 1e9 / f64::from(TURNS);
    let empty = per_turn("");
    println!("empty loop turn           {empty:8.2} ns");
    println!(
        "time_delta                {:8.2} ns",
        per_turn("call $time_delta drop") - empty
    );
    println!(
        "local_position, depth 3   {:8.2} ns",
        per_turn("i32.const 3 call $local_position drop drop drop") - empty
    );
    println!(
        "set_local_position + position, depth 3 {:8.2} ns",
        per_turn(
            "i32.const 3 f32.const 1 f32.const 2 f32.const 3 call $set_local_position i32.const 3 call $position drop drop drop"
        ) - empty
    );
    let thousand = looping(1000, "i32.const 3 call $local_position drop drop drop");
    println!(
        "update with 1,000 calls   {:8.2} us",
        update(&host, &thousand, 1000).as_secs_f64() * 1e6
    );

    let small = looping(1, "");
    let since = Instant::now();
    for _ in 0..50 {
        host.load(&small, None).expect("loads");
    }
    println!(
        "compile a small module    {:8.2} us",
        since.elapsed().as_secs_f64() * 1e6 / 50.0
    );
    let loaded = host.load(&small, None).expect("loads");
    let since = Instant::now();
    for _ in 0..1000 {
        Actor::new(&host, &loaded, scene(), 1).expect("an actor");
    }
    println!(
        "instantiate (with a scene){:8.2} us",
        since.elapsed().as_secs_f64() * 1e6 / 1000.0
    );
}
