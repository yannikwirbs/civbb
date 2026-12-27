//! The menu's page of the toy box (ADRs 0222, 0225): what the hands hold goes away or onto the body, what is worn comes off or is moved a
//! little, for a host everything goes away, and one of every item there is comes to lie in front of the player.

use civbb_format::expressions::{Control, ControlKind, Menu};
use civbb_format::state::EntryIndex;
use civbb_protocol::thing::{Item, Part};
use civbb_protocol::{AvatarId, PlayerId};

use super::control;
use super::dressing::Others;
use crate::net::Network;
use crate::net::names::Names;
use crate::toys::Toys;
use crate::toys::wear::{self, DIALS};

/// Controls on one page; the rest are a page further.
const CONTROLS: usize = 7;
/// Letters of a name that are shown.
const LETTERS: usize = 32;

// The values of the page's one entry; those up to the number of items make one.
const PUT_AWAY: u16 = 101;
const CLEAR: u16 = 102;
const PUT_ON: u16 = 103;
const STOP_EFFECTS: u16 = 150;
/// From here on, taking off what the parts wear.
const TAKE_OFF: u16 = 104;
/// From here on, the buttons of the other players' pages.
const OTHERS: u16 = 200;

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
/// whether this player is a host, whether a hand holds something to put on, which item each part wears, and whether somebody asks
/// to dress this player.
type Built = (u32, usize, bool, bool, bool, [Option<u8>; 6], bool);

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
    others: Others,
}

impl Page {
    /// Lists `others`, with how far away each is, for a menu that opens now.
    pub fn open(&mut self, net: Option<&Network>, others: &[(PlayerId, f32)]) {
        self.others.open(net, others);
        self.built = None;
    }

    /// The menu is closed.
    pub fn close(&mut self) {
        self.others.close();
    }

    /// Whether the page has to be built again.
    pub fn refresh(&mut self, toys: Option<&Toys>, net: Option<&Network>, names: Option<&Names>) -> bool {
        let listed = toys.is_some_and(|toys| self.others.refresh(toys, net, names));
        let built = toys.and_then(|toys| {
            let things = toys.things(net)?;
            let worn = Part::ALL.map(|part| Some(things.all[&things.worn(things.you?, part)?].item));
            let ready = toys.wearable(net);
            // Whom the player has not answered.
            let asks = net.is_some_and(|n| {
                things
                    .dressing
                    .iter()
                    .any(|(who, d)| d.asks && n.players.get(who).is_some_and(|r| toys.decided(*who, r.who).is_none()))
            });
            Some((
                things.lists,
                toys.known(),
                things.full(),
                things.host,
                ready,
                worn,
                asks,
            ))
        });
        std::mem::replace(&mut self.built, built) != built || listed
    }

    /// The page's control for the root, its entry `entry` and that of the effects' strength `strength`; `None` where there
    /// are no items.
    pub fn build(
        &self,
        (entry, strength): (EntryIndex, EntryIndex),
        toys: Option<&Toys>,
        net: Option<&Network>,
        names: Option<&Names>,
    ) -> Option<Control> {
        let toys = toys?;
        let things = toys.things(net).filter(|t| !t.items.is_empty())?;
        let button = |name: &str, value: u16| control(name, ControlKind::Button, Some(entry), f32::from(value));
        let sub = |name: &str, controls| control(name, ControlKind::SubMenu(Menu { controls }), None, 0.0);
        // The same controls whatever is worn, so that none moves away under the pointer.
        let (_, _, _, _, ready, worn, asks) = self.built?;
        let parts = Part::ALL.iter().zip(worn).enumerate().map(|(p, (part, worn))| {
            let item = worn.and_then(|i| Some((things.items.get(usize::from(i))?, i + 1)));
            let what = worn.map(|_| item.map_or("?".into(), |(item, i)| label(toys, item, i)));
            let name = format!("{}: {}", part_name(*part), what.as_deref().unwrap_or("nothing"));
            let dials = NAMES.iter().enumerate().map(|(k, name)| Control {
                sub_parameters: vec![Some(entry + (1 + p * DIALS + k) as EntryIndex)],
                ..control(name, ControlKind::RadialPuppet, None, 0.0)
            });
            let off = button("Take off", TAKE_OFF + p as u16);
            sub(&name, std::iter::once(off).chain(dials).collect())
        });
        let put_on = if ready {
            "Put on what I hold"
        } else {
            "Put on what I hold (nothing to wear)"
        };
        let others = self.others.build(names, ready, |name, b| button(name, OTHERS + b));
        let wear = std::iter::once(button(put_on, PUT_ON)).chain(parts).chain([others]);
        let wear = sub("Wear", wear.collect());
        let strength = Control {
            sub_parameters: vec![Some(strength)],
            ..control("Strength", ControlKind::RadialPuppet, None, 0.0)
        };
        let effects = sub("Effects", vec![strength, button("Stop effects", STOP_EFFECTS)]);
        let clear = things.host.then(|| button("Clear all", CLEAR));
        let items = things.items.iter().zip(1u8..);
        let controls: Vec<Control> = std::iter::once(button("Put away what I hold", PUT_AWAY))
            .chain([wear, effects])
            .chain(clear)
            .chain(items.map(|(item, i)| button(&label(toys, item, i), u16::from(i))))
            .collect();
        // The last page first, as each holds the next.
        let page = controls.chunks(CONTROLS).rev().fold(Vec::new(), |further, page| {
            let more = (!further.is_empty()).then(|| sub("More", further));
            page.iter().cloned().chain(more).collect()
        });
        let name = if asks {
            "Items (somebody asks to dress you)"
        } else if things.full() {
            "Items (no room for more)"
        } else {
            "Items"
        };
        Some(sub(name, page))
    }

    /// Notes in `toys` what value `v` of the page's entry asks for.
    pub fn apply(&self, v: f32, toys: &mut Toys, net: Option<&Network>) {
        match v as u16 {
            0 => {}
            PUT_AWAY => toys.wishes.put_away = true,
            CLEAR => toys.wishes.clear = true,
            PUT_ON => toys.put_on(),
            STOP_EFFECTS => toys.stop_effects(),
            b if b >= OTHERS => self.others.apply(b - OTHERS, toys, net),
            i if i >= TAKE_OFF => toys.wishes.take_off = Part::ALL.get(usize::from(i - TAKE_OFF)).copied(),
            i => toys.make(i as u8 - 1),
        }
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
