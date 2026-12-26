//! How the worn items sit (ADR 0235): what the player dialled is kept by the item's content id and the part, and given to the
//! toys of each world.

use std::collections::BTreeMap;

use civbb_protocol::AvatarId;
use civbb_protocol::thing::Adjust;
use serde::{Deserialize, Serialize};

use super::{Kept, seconds};
use crate::toys::Toys;
use crate::toys::wear::numbers;

/// What is kept for one item.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    /// When it was last dialled, in seconds since 1970.
    pub used: u64,
    /// By the part it was worn on: shift, turn and size of its [`Adjust`]; wider than that takes, so that a number nobody
    /// could have set spoils that part only.
    pub parts: BTreeMap<String, [i64; 7]>,
}

/// The parts in the file, in the order of [`Part::ALL`].
const PARTS: [&str; 6] = ["head", "face", "back", "left_hand", "right_hand", "hips"];

/// `id` in hex, without memory of its own.
fn hex(id: &AvatarId) -> [u8; 64] {
    std::array::from_fn(|i| {
        let byte = id.0[i / 2];
        b"0123456789abcdef"[usize::from(if i % 2 == 0 { byte >> 4 } else { byte & 15 })]
    })
}

/// The id that [`hex`] wrote.
fn id(hex: &str) -> Option<AvatarId> {
    let mut id = [0; 32];
    for (i, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    (hex.len() == 64).then_some(AvatarId(id))
}

/// The adjustment with these numbers, if it can have them.
fn adjust(kept: &[i64; 7]) -> Option<Adjust> {
    let mut adjust = Adjust::default();
    for (n, kept) in numbers(&mut adjust).into_iter().zip(kept) {
        *n = i8::try_from(*kept).ok()?;
    }
    Some(adjust)
}

impl Kept {
    /// The toys of a new world get how their items are to sit.
    pub(super) fn give_items(&self, toys: &mut Toys) {
        for (key, item) in &self.now.items {
            let Some(id) = id(key) else { continue };
            for (part, name) in PARTS.iter().enumerate() {
                if let Some(adjust) = item.parts.get(*name).and_then(adjust) {
                    toys.remembered.insert((id, part as u8), adjust);
                }
            }
        }
    }

    /// Keeps what was dialled since the last frame. Takes no memory for what is there: a dial being turned comes here every
    /// frame.
    pub(super) fn notice_items(&mut self, toys: &mut Toys) {
        for (item, part) in toys.dialled.drain(..) {
            let Some(mut adjust) = toys.remembered.get(&(item, part as u8)).copied() else {
                continue;
            };
            let numbers = numbers(&mut adjust).map(|n| i64::from(*n));
            let hex = hex(&item);
            let Ok(key) = std::str::from_utf8(&hex) else { continue };
            let (name, used) = (PARTS[part as usize], seconds());
            self.set(|s| {
                if !s.items.contains_key(key) {
                    s.items.insert(key.to_owned(), Item::default());
                }
                let Some(item) = s.items.get_mut(key) else { return };
                item.used = used;
                match item.parts.get_mut(name) {
                    Some(kept) => *kept = numbers,
                    None => drop(item.parts.insert(name.to_owned(), numbers)),
                }
            });
        }
    }
}
