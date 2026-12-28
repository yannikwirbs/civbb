//! What a module may import and must export, the strings it passes, and the list of imports written down.

use civbb_script_host::{Frame, Host, Input, Log, Stop, interface};

use crate::{actor, module, patient, wasm};

#[test]
fn only_the_listed_imports_exist() {
    let host = Host::new(patient()).unwrap();
    let refused = |import: &str| {
        let text = format!(r#"(module {import} (memory (export "memory") 1))"#);
        host.load(&wasm(&text), None).unwrap_err().to_string()
    };
    for (import, said) in [
        (
            r#"(import "civbb:world@0" "open" (func))"#,
            "unknown import `civbb:world@0.open`",
        ),
        (
            r#"(import "civbb:world@1" "time_delta" (func (result f32)))"#,
            "unknown import `civbb:world@1.time_delta`",
        ),
        (
            r#"(import "civbb:world@0" "time_delta" (func (result f64)))"#,
            "`civbb:world@0.time_delta` has type () -> (f64)",
        ),
        (r#"(import "civbb:world@0" "time_delta" (global i32))"#, "is a function"),
        (
            r#"(import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32)))"#,
            "fd_write",
        ),
    ] {
        let error = refused(import);
        assert!(error.contains(said), "{error} does not say {said}");
    }
    for (body, said) in [
        ("", "`memory`"),
        (
            r#"(import "env" "memory" (memory 1)) (export "memory" (memory 0))"#,
            "`env.memory`",
        ),
        (r#"(func (export "memory"))"#, "`memory`"),
        (
            r#"(memory (export "memory") 1) (func (export "start") (param i32))"#,
            "`start`",
        ),
        (
            r#"(memory (export "memory") 1) (func (export "update") (result i32) i32.const 0)"#,
            "`update`",
        ),
        (
            r#"(memory (export "memory") 1) (global (export "update") i32 i32.const 0)"#,
            "`update`",
        ),
        (
            r#"(memory (export "memory") 1) (func (export "event") (param i32))"#,
            "`event`",
        ),
    ] {
        let error = host
            .load(&wasm(&format!("(module {body})")), None)
            .unwrap_err()
            .to_string();
        assert!(error.contains(said), "{error} does not say {said}");
    }
    let error = host.load(b"not a module", None).unwrap_err().to_string();
    assert!(error.contains("not a valid module"), "{error}");
    // Neither `start` nor `update` has to be there; other exports are ignored.
    let mut quiet = actor(&host, &module(&[], r#"(func (export "other"))"#), vec![]);
    quiet.start(Frame::default());
    quiet.update(Frame::default());
    assert_eq!(quiet.stopped(), None);
}

#[test]
fn strings_are_read_within_bounds() {
    let host = Host::new(patient()).unwrap();
    let call = |function: &str, ptr: i64, len: i64, after: &str| {
        let body = format!(
            r#"(data (i32.const 0) "h\00i\00") (data (i32.const 8) "\00\d8a\00")
               (func (export "update") i32.const {ptr} i32.const {len} call ${function} {after})"#
        );
        let mut actor = actor(&host, &module(&[function], &body), vec![]);
        let input = Input {
            buttons: [("hi".into(), 1)].into(),
            ..Input::default()
        };
        actor.update(Frame {
            input,
            ..Frame::default()
        });
        (actor.stopped().cloned(), actor.take_log())
    };
    assert_eq!(call("log", 0, 2, "").1.lines, ["hi"]);
    assert_eq!(call("log", 8, 2, "").1.lines, ["\u{fffd}a"]);
    assert_eq!(call("log", 65532, 2, "").0, None);
    assert_eq!(call("log", 0, 1000, "").1.lines[0].chars().count(), 256);
    assert_eq!(call("button", 0, 2, "i32.const 1 i32.ne if unreachable end").0, None);
    let said = |function: &str, ptr, len, part: &str| match call(
        function,
        ptr,
        len,
        if function == "log" { "" } else { "drop" },
    )
    .0
    {
        Some(Stop::Call(text)) => assert!(text.contains(part), "{text} does not say {part}"),
        other => panic!("{function}({ptr}, {len}): {other:?}"),
    };
    said("log", 65534, 2, "past the memory");
    said("log", 65536, 1, "past the memory");
    said("log", -2, 2, "past the memory");
    said("log", 0, -1, "past the memory");
    said("button", 0, i64::from(i32::MAX), "more than 256");
    said("button", 0, 257, "more than 256");
    said("axis", 65534, 2, "past the memory");
    said("log", 1, 1, "odd address");
    said("axis", 3, 0, "odd address");
}

#[test]
fn a_frame_keeps_only_so_many_log_lines() {
    let host = Host::new(patient()).unwrap();
    let body = r#"(func (export "update") (local i32)
        (loop $l i32.const 0 i32.const 0 call $log local.get 0 i32.const 1 i32.add local.tee 0 i32.const 100 i32.lt_u br_if $l))"#;
    let mut actor = actor(&host, &module(&["log"], body), vec![]);
    for _ in 0..2 {
        actor.update(Frame::default());
        let log = actor.take_log();
        assert_eq!((log.lines.len(), log.dropped), (64, 36));
    }
    assert_eq!(actor.take_log(), Log::default());
}

#[test]
fn the_interface_is_the_one_written_down() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/api.txt");
    if std::env::var_os("CIVBB_BLESS").is_some() {
        std::fs::write(path, interface()).unwrap();
    }
    let written = std::fs::read_to_string(path).unwrap().replace('\r', "");
    assert_eq!(interface(), written, "rewrite api.txt with CIVBB_BLESS=1");
}
