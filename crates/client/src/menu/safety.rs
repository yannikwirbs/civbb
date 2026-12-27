//! The menu's safety page (ADR 0246): "Friends only", who may touch the contacts of the own avatar, whether names are
//! shown over the others (ADR 0247), and the personal space (ADR 0248).

use civbb_format::expressions::{Control, ControlKind, Menu};
use civbb_format::state::EntryIndex;

use super::control;
use crate::safety::{SPACE_MAX, Safety, Who};

/// As the page numbers them, from 1.
const WHO: [(Who, &str); 3] = [
    (Who::Everyone, "Everyone"),
    (Who::Friends, "Friends"),
    (Who::Nobody, "Nobody"),
];

/// The page's control for the root: "Friends only" on entry `first`, who touches on the one after, then "Names" and "Personal
/// space" on the three after.
pub(super) fn build(first: EntryIndex) -> Control {
    let toggle = |name: &str, entry, value: usize| control(name, ControlKind::Toggle, Some(entry), value as f32);
    let sub = |name: &str, controls| control(name, ControlKind::SubMenu(Menu { controls }), None, 0.0);
    let who = WHO.iter().zip(1..).map(|((_, name), i)| toggle(name, first + 1, i));
    let distance = Control {
        sub_parameters: vec![Some(first + 3)],
        ..control("Distance", ControlKind::RadialPuppet, None, 0.0)
    };
    let space = vec![distance, toggle("Friends too", first + 4, 1)];
    let page = vec![
        toggle("Friends only", first, 1),
        sub("Who touches me", who.collect()),
        toggle("Names", first + 2, 1),
        sub("Personal space", space),
    ];
    sub("Safety", page)
}

/// The values of the page's five entries.
pub(super) fn values(safety: Option<&Safety>, named: bool) -> [f32; 5] {
    let flag = |b: bool| f32::from(u8::from(b));
    let who = safety.and_then(|s| WHO.iter().position(|w| w.0 == s.contacts));
    [
        flag(safety.is_some_and(|s| s.friends_only)),
        who.map_or(0.0, |i| i as f32 + 1.0),
        flag(named),
        safety.map_or(0.0, |s| s.space / SPACE_MAX),
        flag(safety.is_some_and(|s| s.friends_too)),
    ]
}

/// Sets the personal space to the dial's `v`, 0 to 1.
pub(super) fn space(safety: &mut Safety, v: f32) {
    safety.space = v.clamp(0.0, 1.0) * SPACE_MAX;
}

/// Sets who touches to `v`; pressing the marked one again gives 0, and it stays.
pub(super) fn touch(safety: &mut Safety, v: f32) {
    if let Some((who, _)) = (v as usize).checked_sub(1).and_then(|i| WHO.get(i)) {
        safety.contacts = *who;
    }
}
