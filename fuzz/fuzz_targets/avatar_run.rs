//! Fuzzes what a client does with a stranger's avatar that passed validation (ADR 0179): its materials, animator, constraints,
//! IK, dynamics and contacts, for a few frames. The input: changes to an avatar with some of everything.
#![no_main]

#[path = "../../crates/client/tests/hostile/avatar.rs"]
mod avatar;

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;

static BASE: LazyLock<avatar::Base> = LazyLock::new(avatar::Base::new);

fuzz_target!(|data: &[u8]| {
    if let Some(a) = BASE.change(data) {
        avatar::show(a);
    }
});
