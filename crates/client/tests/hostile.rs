//! Avatars from strangers: what passes validation runs without a panic (ADR 0179). The fuzz target `avatar_run` does the
//! same for longer.

#[path = "hostile/avatar.rs"]
mod avatar;

use avatar::{Base, CHANGE, show};

/// Random changes to an avatar with some of everything. A failure prints the changes that led to it last.
#[test]
fn what_validation_lets_through_runs() {
    let base = Base::new();
    show(base.change(&[]).expect("valid as it is"));
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut byte = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as u8
    };
    let mut shown = 0;
    for i in 0..600 {
        let data: Vec<u8> = (0..CHANGE * (1 + i % 3)).map(|_| byte()).collect();
        if let Some(a) = base.change(&data) {
            println!("{data:?}");
            show(a);
            shown += 1;
        }
    }
    println!("{shown} shown");
    assert!(shown > 100, "only {shown} were valid");
}
