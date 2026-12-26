//! The `saved` parameters of the avatars the player wore (ADR 0230) and the calibration of the body trackers for each (ADR
//! 0235): given to an avatar when it is put on, and kept when they change. An avatar is known by its package's content id; one that was built again, by its name.

use std::collections::BTreeMap;

use bevy_ecs::prelude::*;
use civbb_anim::action::{coerce, held};
use civbb_anim::ik::Goal;
use civbb_anim::tracking::{Calibration, Devices, Role};
use civbb_core::math::length;
use civbb_format::state::{Entry, EntryIndex, EntryKind, Range};
use serde::{Deserialize, Serialize};

use super::{Kept, Settings, seconds};
use crate::island::Island;
use crate::net::remote::hex;
use crate::package::Package;
use crate::tracking::Trackers;

/// The most that one avatar's parameters take in the file, about: a stranger's avatar can have any number of long names.
const MAX_BYTES: usize = 32 << 10;
/// About what a parameter takes besides its name.
const VALUE: usize = 32;
/// The characters of an avatar's name that count.
const MAX_NAME: usize = 200;

/// The roles of body trackers, the only ones that are calibrated, and their names in the file.
const BODY: [(Role, &str); 8] = [
    (Role::Hips, "hips"),
    (Role::Chest, "chest"),
    (Role::LeftFoot, "left_foot"),
    (Role::RightFoot, "right_foot"),
    (Role::LeftElbow, "left_elbow"),
    (Role::RightElbow, "right_elbow"),
    (Role::LeftKnee, "left_knee"),
    (Role::RightKnee, "right_knee"),
];
/// How far a tracker's bone can be from it, in metres, with room to spare.
const REACH: f32 = 10.0;

/// Where a body tracker's bone sits on it ([`Calibration`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tracker {
    /// Which tracker: `hips`, `left_foot`, ...
    pub role: String,
    /// In the tracker's frame, in avatar metres.
    pub pos: [f32; 3],
    /// Its rotation there, a unit quaternion.
    pub rot: [f32; 4],
}

/// The body trackers of `offsets`, as they are kept.
fn trackers(offsets: &Devices) -> Vec<Tracker> {
    (BODY.iter())
        .filter_map(|&(role, name)| {
            let Goal { pos, rot } = offsets[role as usize]?;
            Some(Tracker {
                role: name.into(),
                pos,
                rot,
            })
        })
        .collect()
}

/// Puts the `kept` body trackers into `offsets`, but for what nobody could have calibrated.
fn offsets(kept: &[Tracker], offsets: &mut Devices) {
    for &(role, name) in &BODY {
        let Some(t) = kept.iter().find(|t| t.role == name) else {
            continue;
        };
        let unit = (t.rot.iter().map(|v| v * v).sum::<f32>().sqrt() - 1.0).abs() <= 1e-3;
        // Both are false for what is not finite.
        if unit && length(t.pos) <= REACH {
            offsets[role as usize] = Some(Goal { pos: t.pos, rot: t.rot });
        }
    }
}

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
    /// The calibrated body trackers; `None`: never calibrated. Of this build only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trackers: Option<Vec<Tracker>>,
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
    /// Its calibration, as it was after the last frame; `None`: not seen yet.
    calibration: Option<Calibration>,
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
    /// The player has `island`, showing `package`: gives it its parameters, and `trackers` their calibration, if it has just been
    /// put on.
    pub(super) fn wear(&mut self, e: Entity, package: &Package, island: &mut Island, trackers: Option<&mut Trackers>) {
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
        // Of this build only, and read before the record changes.
        let calibrated = own.and_then(|a| a.trackers.clone());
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
        let calibration = calibrated.zip(trackers).map(|(kept, trackers)| {
            let mut calibration = Calibration::new(&package.avatar);
            offsets(&kept, &mut calibration.offsets);
            trackers.calibrations.insert(package.id, calibration);
            calibration
        });
        self.worn = Some(Worn {
            calibration,
            island: e,
            package: package.id,
            key,
            name,
            saved,
        });
    }

    /// Keeps the saved parameters of the player's `island` that changed since the last frame, and its calibration in `trackers`.
    pub(super) fn notice_avatar(&mut self, island: &Island, trackers: Option<&Trackers>) {
        let Some(mut worn) = self.worn.take() else { return };
        let calibration = trackers.and_then(|t| t.calibrations.get(&worn.package));
        if let Some(&now) = calibration
            && worn.calibration.replace(now).is_some_and(|was| was != now)
        {
            self.keep_trackers(&worn.key, &worn.name, &self::trackers(&now.offsets));
        }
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

    /// Keeps the calibrated body trackers of the avatar `key`.
    fn keep_trackers(&mut self, key: &str, name: &str, trackers: &[Tracker]) {
        let used = seconds();
        self.set(|s| {
            if let Some(avatar) = record(s, key, name, used) {
                avatar.trackers = Some(trackers.to_vec());
            }
        });
    }

    /// Keeps `parameters` for the avatar `key`, beside its others. Takes no memory for what is there: a dial being turned comes
    /// here every frame.
    fn keep<'a>(&mut self, key: &str, name: &str, parameters: impl Iterator<Item = (&'a str, f32)> + Clone) {
        let used = seconds();
        self.set(|s| {
            let Some(avatar) = record(s, key, name, used) else {
                return;
            };
            for (name, v) in parameters.clone() {
                match avatar.parameters.get_mut(name) {
                    Some(kept) => *kept = v,
                    None => drop(avatar.parameters.insert(name.to_owned(), v)),
                }
            }
        });
    }
}

/// The record of the avatar `key`, made if there is none, as `used` now.
fn record<'a>(settings: &'a mut Settings, key: &str, name: &str, used: u64) -> Option<&'a mut Avatar> {
    if !settings.avatars.contains_key(key) {
        let avatar = Avatar {
            name: name.to_owned(),
            ..Avatar::default()
        };
        settings.avatars.insert(key.to_owned(), avatar);
    }
    let avatar = settings.avatars.get_mut(key)?;
    avatar.used = used;
    Some(avatar)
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

    #[test]
    fn what_nobody_could_have_calibrated_is_left_out() {
        let tracker = |role: &str, pos: [f32; 3], w: f32| Tracker {
            role: role.into(),
            pos,
            rot: [0.0, 0.0, 0.0, w],
        };
        let kept = [
            tracker("head", [0.0; 3], 1.0),
            tracker("tail", [0.0; 3], 1.0),
            tracker("hips", [0.0, 0.1, 0.0], 1.0),
            tracker("hips", [0.0, 0.2, 0.0], 1.0),
            tracker("chest", [11.0, 0.0, 0.0], 1.0),
            tracker("left_foot", [f32::INFINITY, 0.0, 0.0], 1.0),
            tracker("right_foot", [0.0; 3], 1.01),
            tracker("left_knee", [f32::NAN, 0.0, 0.0], 1.0),
            tracker("right_knee", [0.0; 3], f32::NAN),
        ];
        let mut taken = [None; civbb_anim::tracking::ROLES];
        offsets(&kept, &mut taken);
        assert_eq!(trackers(&taken), [kept[2].clone()]);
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
