//! The menu's pages of dressing others (ADR 0244): one per player, to put on it what a hand holds, to ask it, and to let it or not.

use civbb_format::expressions::{Control, ControlKind, Menu};
use civbb_protocol::{Identity, PlayerId};

use super::control;
use crate::net::Network;
use crate::net::names::Names;
use crate::net::things::Dressing;
use crate::toys::Toys;

/// Players on one page; the rest are a page further.
const PLAYERS: usize = super::voice::PLAYERS;
/// What a player's page does, by its value from the first on: [`BUTTONS`] for each place in the list.
const PUT_ON: u16 = 0;
const ASK: u16 = 1;
const LET: u16 = 2;
const DONT: u16 = 3;
const BUTTONS: u16 = 4;

/// Another player as the pages list it.
struct Other {
    player: PlayerId,
    /// Who it is, as it was when the menu opened: it may leave while that is open.
    who: Identity,
    /// Metres away when the menu was opened.
    away: f32,
    now: Now,
}

/// What of another player can change while the menu is open.
#[derive(Clone, Copy, Default, PartialEq)]
struct Now {
    named: bool,
    dressing: Dressing,
    /// What this player decided about it, which the node may not have yet.
    decided: Option<bool>,
}

impl Now {
    fn asks(&self) -> bool {
        self.dressing.asks && self.decided.is_none()
    }

    fn may(&self) -> bool {
        self.decided.unwrap_or(self.dressing.may)
    }
}

/// The list. Who is in it stays as it was when the menu opened, so that no control moves away under the pointer.
#[derive(Default)]
pub(super) struct Others(Vec<Other>);

impl Others {
    /// Lists `others`, with how far away each is, for a menu that opens now.
    pub fn open(&mut self, net: Option<&Network>, others: &[(PlayerId, f32)]) {
        self.0.clear();
        self.0.extend(others.iter().filter_map(|&(player, away)| {
            let who = net?.players.get(&player)?.who;
            let now = Now::default();
            Some(Other { player, who, away, now })
        }));
        (self.0).sort_by(|a, b| a.away.total_cmp(&b.away).then(a.player.cmp(&b.player)));
    }

    /// The menu is closed: nobody is listed until it opens again.
    pub fn close(&mut self) {
        self.0.clear();
    }

    /// Notes what the pages depend on; whether they have to be built again.
    pub fn refresh(&mut self, toys: &Toys, net: Option<&Network>, names: Option<&Names>) -> bool {
        let mut changed = false;
        for other in &mut self.0 {
            let there = net.filter(|n| n.players.get(&other.player).is_some_and(|r| r.who == other.who));
            let now = Now {
                named: names.is_some_and(|n| n.of(other.who).is_some()),
                dressing: there
                    .and_then(|n| n.things.dressing.get(&other.player).copied())
                    .unwrap_or_default(),
                decided: toys.decided(other.player, other.who),
            };
            changed |= now != other.now;
            other.now = now;
        }
        changed
    }

    /// The control that leads to the players, its buttons the values of `button` from 0 on; `ready` while a hand holds something
    /// to put on.
    pub fn build(&self, names: Option<&Names>, ready: bool, button: impl Fn(&str, u16) -> Control) -> Control {
        let sub = |name: &str, controls| control(name, ControlKind::SubMenu(Menu { controls }), None, 0.0);
        let pages: Vec<Control> = (self.0.iter().zip((0..).step_by(usize::from(BUTTONS))))
            .map(|(o, first)| {
                let known = names.and_then(|n| n.of(o.who));
                let who = known.map_or_else(|| format!("Player {}", o.player.0), String::from);
                let state = match () {
                    () if o.now.asks() => ", asks to dress you",
                    () if o.now.may() => ", may dress you",
                    () => "",
                };
                let put_on = if !o.now.dressing.lets {
                    "Put on what I hold (they don't let you)"
                } else if !ready {
                    "Put on what I hold (nothing to wear)"
                } else {
                    "Put on what I hold"
                };
                // Two buttons, not one that turns around, so that a press means the same whatever changed meanwhile.
                let (lets, donts) = match () {
                    () if o.now.asks() => ("Let them dress me", "Don't let them dress me"),
                    () if o.now.may() => ("Let them dress me (as now)", "Don't let them dress me"),
                    () => ("Let them dress me", "Don't let them dress me (as now)"),
                };
                let buttons = [
                    button(put_on, first + PUT_ON),
                    button("Ask to dress them", first + ASK),
                    button(lets, first + LET),
                    button(donts, first + DONT),
                ];
                sub(&format!("{who}, {:.0} m{state}", o.away), buttons.to_vec())
            })
            .collect();
        // The last page first, as each holds the next.
        let players = pages.chunks(PLAYERS).rev().fold(Vec::new(), |further, page| {
            let more = (!further.is_empty()).then(|| sub("More", further));
            page.iter().cloned().chain(more).collect()
        });
        sub("Others", players)
    }

    /// Notes in `toys` what button `b` asks for, if the player it is about is still the one that was listed.
    pub fn apply(&self, b: u16, toys: &mut Toys, net: Option<&Network>) {
        let Some(other) = self.0.get(usize::from(b / BUTTONS)) else {
            return;
        };
        let (player, who) = (other.player, other.who);
        if net.and_then(|n| n.players.get(&player)).is_none_or(|r| r.who != who) {
            return;
        }
        match b % BUTTONS {
            PUT_ON => toys.dress(player),
            ASK => toys.ask_to_dress(player),
            which => toys.let_dress(player, who, which == LET),
        }
    }
}
