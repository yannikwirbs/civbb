//! The menu's page of the toy box (ADR 0222): what the hands hold goes away, for a host everything does, and one of every item there
//! is comes to lie in front of the player.

use civbb_format::expressions::{Control, ControlKind, Menu};
use civbb_format::state::EntryIndex;
use civbb_protocol::AvatarId;
use civbb_protocol::thing::Item;

use super::control;
use crate::net::Network;
use crate::toys::Toys;

/// Controls on one page; the rest are a page further.
const CONTROLS: usize = 7;
/// Letters of a name that are shown.
const LETTERS: usize = 32;

// The values of the page's one entry; those up to the number of items make one.
const PUT_AWAY: u8 = 101;
const CLEAR: u8 = 102;

/// What the page was built for: the list of items by its count, how many of them the folder names, whether there is room for more,
/// and whether this player is a host.
type Built = (u32, usize, bool, bool);

/// The page's state.
#[derive(Default)]
pub(super) struct Page {
    built: Option<Built>,
}

impl Page {
    /// Whether the page has to be built again.
    pub fn refresh(&mut self, toys: Option<&Toys>, net: Option<&Network>) -> bool {
        let built = toys.and_then(|toys| {
            let things = toys.things(net)?;
            Some((things.lists, toys.known(), things.full(), things.host))
        });
        std::mem::replace(&mut self.built, built) != built
    }

    /// The page's control for the root, its entry `entry`; `None` where there are no items.
    pub fn build(&self, entry: EntryIndex, toys: Option<&Toys>, net: Option<&Network>) -> Option<Control> {
        let toys = toys?;
        let things = toys.things(net).filter(|t| !t.items.is_empty())?;
        let button = |name: &str, value: u8| control(name, ControlKind::Button, Some(entry), f32::from(value));
        let sub = |name: &str, controls| control(name, ControlKind::SubMenu(Menu { controls }), None, 0.0);
        let clear = things.host.then(|| button("Clear all", CLEAR));
        let items = things.items.iter().zip(1..PUT_AWAY);
        let controls: Vec<Control> = std::iter::once(button("Put away what I hold", PUT_AWAY))
            .chain(clear)
            .chain(items.map(|(item, i)| button(&label(toys, item, i), i)))
            .collect();
        // The last page first, as each holds the next.
        let page = controls.chunks(CONTROLS).rev().fold(Vec::new(), |further, page| {
            let more = (!further.is_empty()).then(|| sub("More", further));
            page.iter().cloned().chain(more).collect()
        });
        let name = if things.full() {
            "Items (no room for more)"
        } else {
            "Items"
        };
        Some(sub(name, page))
    }
}

/// Notes in `toys` what value `v` of the page's entry asks for.
pub(super) fn apply(v: f32, toys: &mut Toys) {
    match v as u8 {
        0 => {}
        PUT_AWAY => toys.wishes.put_away = true,
        CLEAR => toys.wishes.clear = true,
        i => toys.make(i - 1),
    }
}

/// How the `i`th item is called, from 1: as its package says if this player has it, else as the host does.
fn label(toys: &Toys, item: &Item, i: u8) -> String {
    let name = toys.name(&AvatarId(item.package)).unwrap_or(&item.name);
    // Nothing that breaks a line or turns the text around.
    let shown = |c: &char| {
        !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}')
    };
    let mut letters = name.trim().chars().filter(shown);
    let mut name: String = letters.by_ref().take(LETTERS).collect();
    if letters.next().is_some() {
        name.push('…');
    }
    if name.is_empty() { format!("Item {i}") } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hosts_names_are_one_short_line_each() {
        let toys = Toys::default();
        let label = |name: &str| {
            let item = Item {
                package: [0; 32],
                name: name.into(),
            };
            label(&toys, &item, 7)
        };
        assert_eq!(label(" duck\u{202e}\n "), "duck");
        assert_eq!(label("\n\u{200b}"), "Item 7");
        assert_eq!(label(&"x".repeat(33)), "x".repeat(32) + "…");
        assert_eq!(label(&"ü".repeat(32)), "ü".repeat(32));
    }
}
