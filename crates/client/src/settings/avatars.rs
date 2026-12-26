//! The `saved` parameters of the avatars the player wore (ADR 0230): given to an avatar when it is put on, and kept when they
//! change. An avatar is known by its package's content id; one that was built again, by its name.

use std::collections::BTreeMap;
use std::time::SystemTime;

use bevy_ecs::prelude::*;
use civbb_anim::action::{coerce, held};
use civbb_format::state::{Entry, EntryIndex, EntryKind, Range};
use serde::{Deserialize, Serialize};

use super::Kept;
use crate::island::Island;
use crate::net::remote::hex;
use crate::package::Package;

/// The most that one avatar's parameters take in the file, about: a stranger's avatar can have any number of long names.
const MAX_BYTES: usize = 32 << 10;
/// About what a parameter takes besides its name.
const VALUE: usize = 32;
/// The characters of an avatar's name that count.
const MAX_NAME: usize = 200;

/// What is kept for one avatar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Avatar {
    /// Its name.
    pub name: String,
    /// When it was last put on, in seconds since 1970.
    pub used: u64,
    /// The `saved` parameters that were ever changed, by name; the others keep the avatar's defaults, also new ones.
    pub parameters: BTreeMap<String, f32>,
}

/// The avatar the player has on.
pub(super) struct Worn {
    island: Entity,
    package: u64,
    /// Its content id in hex.
    key: String,
    name: String,
    /// Its saved parameters, as they were after the last frame.
    saved: Vec<(EntryIndex, f32)>,
}

/// The entries of `entries` that are kept, as far as [`MAX_BYTES`] go.
fn saved(entries: &[Entry]) -> impl Iterator<Item = (EntryIndex, &Entry)> {
    let mut bytes = 0;
    (entries.iter().zip(0..))
        .filter(|(e, _)| e.saved && e.kind != EntryKind::Trigger)
        .take_while(move |(e, _)| {
            bytes += VALUE + serde_json::to_string(&e.name).map_or(MAX_BYTES, |n| n.len());
            bytes <= MAX_BYTES
        })
        .map(|(e, i)| (i, e))
}

/// Whether `e` can hold `v`.
fn takes(e: &Entry, v: f32) -> bool {
    let within = match e.range {
        None => true,
        Some(Range::Int { min, max }) => (min as f32..=max as f32).contains(&v),
        Some(Range::Float { min, max, .. }) => (min..=max).contains(&v),
    };
    v.is_finite() && within && coerce(held(e), v) == v
}

impl Kept {
    /// The player has `island`, showing `package`: gives it its parameters if it has just been put on.
    pub(super) fn wear(&mut self, e: Entity, package: &Package, island: &mut Island) {
        if self
            .worn
            .as_ref()
            .is_some_and(|w| (w.island, w.package) == (e, package.id))
        {
            return;
        }
        self.worn = None;
        let Some(key) = package.content.map(hex) else { return };
        let name: String = package.avatar.name.chars().take(MAX_NAME).collect();
        let entries = &package.avatar.state.entries;
        let avatars = &self.now.avatars;
        let own = avatars.get(&key);
        // Built again, it is another package: what the one of its name had that was worn last.
        let earlier = || (avatars.values().filter(|a| !name.is_empty() && a.name == name)).max_by_key(|a| a.used);
        if let Some(known) = own.or_else(earlier) {
            let taken: BTreeMap<String, f32> = saved(entries)
                .filter_map(|(i, e)| {
                    let v = known.parameters.get(&e.name).copied().filter(|v| takes(e, *v))?;
                    island.set_param(i, v);
                    Some((e.name.clone(), v))
                })
                .collect();
            let taken = if own.is_some() { BTreeMap::new() } else { taken };
            self.keep(&key, &name, taken.iter().map(|(name, v)| (name.as_str(), *v)));
        }
        let now = island.params();
        let saved = saved(entries)
            .filter_map(|(i, _)| Some((i, *now.get(i as usize)?)))
            .collect();
        self.worn = Some(Worn {
            island: e,
            package: package.id,
            key,
            name,
            saved,
        });
    }

    /// Keeps the saved parameters of the player's `island` that changed since the last frame.
    pub(super) fn notice_avatar(&mut self, island: &Island) {
        let Some(mut worn) = self.worn.take() else { return };
        let entries = island.model().controller().map_or(&[][..], |c| &c.state.entries);
        for (i, was) in &mut worn.saved {
            let (Some(&now), Some(entry)) = (island.params().get(*i as usize), entries.get(*i as usize)) else {
                continue;
            };
            if now.to_bits() != was.to_bits() {
                *was = now;
                if takes(entry, now) {
                    self.keep(&worn.key, &worn.name, std::iter::once((entry.name.as_str(), now)));
                }
            }
        }
        self.worn = Some(worn);
    }

    /// Keeps `parameters` for the avatar `key`, beside its others. Takes no memory for what is there: a dial being turned comes
    /// here every frame.
    fn keep<'a>(&mut self, key: &str, name: &str, parameters: impl Iterator<Item = (&'a str, f32)> + Clone) {
        let used = (SystemTime::UNIX_EPOCH.elapsed()).map_or(0, |d| d.as_secs());
        self.set(|s| {
            if !s.avatars.contains_key(key) {
                let name = name.to_owned();
                s.avatars.insert(
                    key.to_owned(),
                    Avatar {
                        name,
                        ..Avatar::default()
                    },
                );
            }
            let Some(avatar) = s.avatars.get_mut(key) else { return };
            avatar.used = used;
            for (name, v) in parameters.clone() {
                match avatar.parameters.get_mut(name) {
                    Some(kept) => *kept = v,
                    None => drop(avatar.parameters.insert(name.to_owned(), v)),
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_fits_its_entry_or_is_not_taken() {
        let entry = |kind, range| Entry {
            range,
            ..Entry::new("a", kind, 0.0)
        };
        let float = entry(
            EntryKind::Float,
            Some(Range::Float {
                min: -1.0,
                max: 1.0,
                bits: 8,
            }),
        );
        let int = entry(EntryKind::Int, Some(Range::Int { min: 0, max: 255 }));
        let bool = entry(EntryKind::Bool, None);
        for (e, v, ok) in [
            (&float, 0.3, true),
            (&float, 1.1, false),
            (&float, f32::NAN, false),
            (&int, 7.0, true),
            (&int, 7.5, false),
            (&int, 256.0, false),
            (&bool, 1.0, true),
            (&bool, 0.3, false),
            (&entry(EntryKind::Float, None), f32::INFINITY, false),
        ] {
            assert_eq!(takes(e, v), ok, "{e:?} {v}");
        }
    }

    /// A stranger's avatar with thousands of long names fills neither the file nor the memory.
    #[test]
    fn only_so_many_parameters_are_kept() {
        let entries: Vec<Entry> = (0..10_000)
            .map(|i| Entry {
                saved: true,
                ..Entry::new(format!("{i:0>1000}\u{1}"), EntryKind::Bool, 0.0)
            })
            .collect();
        assert_eq!(saved(&entries).count(), MAX_BYTES / (1000 + 6 + 2 + VALUE));
    }
}
