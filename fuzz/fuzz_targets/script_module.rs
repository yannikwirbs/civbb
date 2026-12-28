//! Fuzzes the script host (ADR 0278). The first byte picks what the rest is: even, a Wasm module given to the host as
//! it is (and run if it loads); odd, a list of host calls, written as a module by the generator the crate's test uses
//! and run within small limits.
#![no_main]

use std::sync::OnceLock;

use civbb_script_host::Host;
use libfuzzer_sys::fuzz_target;

#[allow(dead_code)]
#[path = "../../crates/script-host/tests/generate.rs"]
mod generate;

fuzz_target!(|data: &[u8]| {
    // Cranelift's frames are huge under ASan: more than the 1 MiB of a Windows main thread, on which libFuzzer runs.
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(16 << 20);
        thread.spawn_scoped(scope, || one(data)).expect("a thread");
    });
});

fn one(data: &[u8]) {
    static HOST: OnceLock<Host> = OnceLock::new();
    let host = HOST.get_or_init(generate::host);
    let Some((&kind, rest)) = data.split_first() else {
        return;
    };
    if kind % 2 == 0 {
        generate::run(host, rest);
    } else {
        let wasm = wat::parse_str(generate::script(rest)).expect("the generator writes modules");
        match generate::run(host, &wasm) {
            generate::Outcome::Refused(error) => panic!("{error}"),
            generate::Outcome::Finished | generate::Outcome::Stopped(_) => {}
        }
    }
}
