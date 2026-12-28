//! A few thousand generated modules; the fuzz target `script_module` goes on from here.

use crate::generate::{Outcome, host, run, script};
use crate::wasm;

#[test]
fn random_calls_break_nothing() {
    let host = host();
    let mut state = 0u64;
    let mut byte = move || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (state >> 56) as u8
    };
    let (mut finished, mut stopped) = (0, 0);
    for _ in 0..3000 {
        let data: Vec<u8> = (0..byte() / 2).map(|_| byte()).collect();
        match run(&host, &wasm(&script(&data))) {
            Outcome::Refused(error) => panic!("{error}\n{}", script(&data)),
            Outcome::Finished => finished += 1,
            Outcome::Stopped(_) => stopped += 1,
        }
    }
    assert!(
        finished > 500 && stopped > 500,
        "{finished} finished, {stopped} stopped"
    );
}
