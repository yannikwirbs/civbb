//! The menu's page of the toy box (ADRs 0222, 0225): what the hands hold goes away or onto the body, what is worn comes off or is moved a
//! little, for a host everything goes away, and one of every item there is comes to lie in front of the player.

use civbb_format::expressions::{Control, ControlKind, Menu};
use civbb_format::state::EntryIndex;
use civbb_protocol::AvatarId;
use civbb_protocol::thing::{Item, Part};

use super::control;
use crate::net::Network;
use crate::toys::Toys;
use crate::toys::wear::{self, DIALS};

/// Controls on one page; the rest are a page further.
const CONTROLS: usize = 7;
/// Letters of a name that are shown.
const LETTERS: usize = 32;

// The values of the page's one entry; those up to the number of items make one.
const PUT_AWAY: u8 = 101;
const CLEAR: u8 = 102;
const PUT_ON: u8 = 103;
/// From here on, taking off what the parts wear.
const TAKE_OFF: u8 = 104;

/// Entries after that one: how what each part wears sits.
pub(super) const SITS: usize = Part::ALL.len() * DIALS;
/// What the dials of a part are called.
const NAMES: [&str; DIALS] = [
    "Sideways",
    "Up or down",
    "Forward or back",
    "Tilt",
    "Turn",
    "Lean",
    "Size",
];

/// What the page was built for: the list of items by its count, how many of them the folder names, whether there is room for more,
/// whether this player is a host, whether a hand holds something to put on, and which item each part wears.
type Built = (u32, usize, bool, bool, bool, [Option<u8>; 6]);

fn part_name(part: Part) -> &'static str {
    match part {
        Part::Head => "Head",
        Part::Face => "Face",
        Part::Back => "Back",
        Part::LeftHand => "Left hand",
        Part::RightHand => "Right hand",
        Part::Hips => "Hips",
    }
}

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
            let worn = Part::ALL.map(|part| Some(things.all[&things.worn(things.you?, part)?].item));
            let ready = toys.wearable(net);
            Some((things.lists, toys.known(), things.full(), things.host, ready, worn))
        });
        std::mem::replace(&mut self.built, built) != built
    }

    /// The page's control for the root, its entry `entry`; `None` where there are no items.
    pub fn build(&self, entry: EntryIndex, toys: Option<&Toys>, net: Option<&Network>) -> Option<Control> {
        let toys = toys?;
        let things = toys.things(net).filter(|t| !t.items.is_empty())?;
        let button = |name: &str, value: u8| control(name, ControlKind::Button, Some(entry), f32::from(value));
        let sub = |name: &str, controls| control(name, ControlKind::SubMenu(Menu { controls }), None, 0.0);
        // The same controls whatever is worn, so that none moves away under the pointer.
        let (_, _, _, _, ready, worn) = self.built?;
        let parts = Part::ALL.iter().zip(worn).enumerate().map(|(p, (part, worn))| {
            let item = worn.and_then(|i| Some((things.items.get(usize::from(i))?, i + 1)));
            let what = worn.map(|_| item.map_or("?".into(), |(item, i)| label(toys, item, i)));
            let name = format!("{}: {}", part_name(*part), what.as_deref().unwrap_or("nothing"));
            let dials = NAMES.iter().enumerate().map(|(k, name)| Control {
                sub_parameters: vec![Some(entry + (1 + p * DIALS + k) as EntryIndex)],
                ..control(name, ControlKind::RadialPuppet, None, 0.0)
            });
            let off = button("Take off", TAKE_OFF + p as u8);
            sub(&name, std::iter::once(off).chain(dials).collect())
        });
        let put_on = if ready {
            "Put on what I hold"
        } else {
            "Put on what I hold (nothing to wear)"
        };
        let wear = sub("Wear", std::iter::once(button(put_on, PUT_ON)).chain(parts).collect());
        let clear = things.host.then(|| button("Clear all", CLEAR));
        let items = things.items.iter().zip(1..PUT_AWAY);
        let controls: Vec<Control> = std::iter::once(button("Put away what I hold", PUT_AWAY))
            .chain([wear])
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
        PUT_ON => toys.put_on(),
        i if i >= TAKE_OFF => toys.wishes.take_off = Part::ALL.get(usize::from(i - TAKE_OFF)).copied(),
        i => toys.make(i - 1),
    }
}

/// Appends the values of the [`SITS`] entries.
pub(super) fn fill(params: &mut Vec<f32>, toys: Option<&Toys>, net: Option<&Network>) {
    for part in Part::ALL {
        params.extend(wear::dials(
            toys.map_or_else(Default::default, |toys| toys.sits(net, part)),
        ));
    }
}

/// Sets the `i`th of the [`SITS`] entries to `v`.
pub(super) fn dial(i: usize, v: f32, toys: &mut Toys, net: Option<&Network>) {
    if let Some(part) = Part::ALL.get(i / DIALS) {
        toys.dial(net, *part, i % DIALS, v);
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
