//! Who is in the world and who owns which object, as its scripts see them (ADR 0295).

use std::collections::{HashMap, HashSet};

use civbb_format::math::{Quat, Vec3};

/// Players a frame may give; of more, those with the lowest numbers stay.
const PLAYERS: usize = 128;
/// UTF-16 units of a name that are kept.
const NAME_UNITS: usize = 256;
/// Places kept of a player.
const PLACES: usize = 80;
/// The number of the first of a player's values that can be set.
const FIRST_SPEED: u32 = 4;
/// Walk, run and strafe speed, jump impulse and gravity strength before a script sets them (ADR 0295).
const SPEEDS: [f32; 5] = [2.0, 4.0, 2.0, 0.0, 1.0];
/// The numbers of a player's values: valid, local, master, in VR, then the speeds.
const VALUES: u32 = FIRST_SPEED + SPEEDS.len() as u32;

/// A player, as the host gives them with a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Player {
    /// The number scripts know the player by, above 0.
    pub number: u32,
    /// The name shown.
    pub name: String,
    /// Whether this is the player of the machine that runs the module.
    pub local: bool,
    /// Whether this player owns what nobody took.
    pub master: bool,
    /// Whether they are in VR.
    pub vr: bool,
    /// Position and rotation of places (ADR 0295's numbers), in the scene's axes.
    pub places: Vec<(u32, Vec3, Quat)>,
}

/// What lives across frames of players and owners.
#[derive(Debug)]
pub(crate) struct Players {
    /// Sorted by number.
    list: Vec<Player>,
    /// The numbers the module has been told are there, sorted.
    told: Vec<u32>,
    /// Names of those who left and the module has not been told of yet.
    gone: Vec<(u32, String)>,
    /// The owner of each object somebody took, by its index.
    owners: HashMap<u32, u32>,
    /// Objects whose owner a script changed, in the order of the first change.
    changed: Vec<u32>,
    is_changed: HashSet<u32>,
    speeds: [f32; SPEEDS.len()],
    speed_changed: [bool; SPEEDS.len()],
}

impl Default for Players {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            told: Vec::new(),
            gone: Vec::new(),
            owners: HashMap::new(),
            changed: Vec::new(),
            is_changed: HashSet::new(),
            speeds: SPEEDS,
            speed_changed: [false; SPEEDS.len()],
        }
    }
}

/// The players within the bounds, sorted by number.
fn bounded(mut players: Vec<Player>) -> Vec<Player> {
    players.retain(|p| p.number != 0);
    // Stable, so of two with one number the first one stays.
    players.sort_by_key(|p| p.number);
    players.dedup_by_key(|p| p.number);
    players.truncate(PLAYERS);
    for player in &mut players {
        let mut units = 0;
        let end = player.name.char_indices().find(|(_, c)| {
            units += c.len_utf16();
            units > NAME_UNITS
        });
        if let Some((end, _)) = end {
            player.name.truncate(end);
        }
        player
            .places
            .retain(|(_, at, turn)| at.iter().chain(turn).all(|v| v.is_finite()));
        player.places.truncate(PLACES);
    }
    players
}

impl Players {
    /// Takes a frame's players and the host's changes of owners; `objects` is how many the scene has.
    pub(crate) fn take_in(&mut self, players: Vec<Player>, owners: Vec<(u32, u32)>, objects: usize) {
        let before = std::mem::replace(&mut self.list, bounded(players));
        let list = &self.list;
        let there = |number: u32| list.binary_search_by_key(&number, |p| p.number).is_ok();
        let told = &self.told;
        let left = |number: u32| told.binary_search(&number).is_ok() && !there(number);
        self.gone.retain(|(number, _)| left(*number));
        let leaving = before.into_iter().filter(|p| left(p.number));
        self.gone.extend(leaving.map(|p| (p.number, p.name)));
        self.owners.retain(|_, owner| there(*owner));
        for (object, owner) in owners {
            if (object as usize) < objects && (owner == 0 || there(owner)) {
                if owner == 0 {
                    self.owners.remove(&object);
                } else {
                    self.owners.insert(object, owner);
                }
                // The host's word wins over what a script did before.
                self.is_changed.remove(&object);
            }
        }
        self.changed.retain(|object| self.is_changed.contains(object));
    }

    /// Who has joined (0) and then who has left (1) since the last call.
    pub(crate) fn news(&mut self) -> Vec<(i32, u32)> {
        let now: Vec<u32> = self.list.iter().map(|p| p.number).collect();
        let joined = now.iter().filter(|n| self.told.binary_search(n).is_err());
        let left = self.told.iter().filter(|n| now.binary_search(n).is_err());
        let news = joined.map(|&n| (0, n)).chain(left.map(|&n| (1, n))).collect();
        self.told = now;
        news
    }

    /// The names of those who left are needed no longer.
    pub(crate) fn forget_gone(&mut self) {
        self.gone.clear();
    }

    /// A player's name, also of one who is just being told as gone; empty for nobody.
    pub(crate) fn name(&self, number: u32) -> &str {
        let gone = || {
            self.gone
                .iter()
                .find(|(n, _)| *n == number)
                .map(|(_, name)| name.as_str())
        };
        self.get(number).map(|p| p.name.as_str()).or_else(gone).unwrap_or("")
    }

    /// How many are there.
    pub(crate) fn count(&self) -> usize {
        self.list.len()
    }

    /// The player at this place in the order of numbers.
    pub(crate) fn at(&self, index: usize) -> Option<&Player> {
        self.list.get(index)
    }

    /// The player of this number, if there.
    pub(crate) fn get(&self, number: u32) -> Option<&Player> {
        let i = self.list.binary_search_by_key(&number, |p| p.number).ok()?;
        self.list.get(i)
    }

    /// A player's value; 0 for one who is not there, `None` for a number that names no value.
    pub(crate) fn value(&self, number: u32, what: u32) -> Option<f32> {
        if what >= VALUES {
            return None;
        }
        let Some(player) = self.get(number) else {
            return Some(0.0);
        };
        let flag = |on: bool| f32::from(u8::from(on));
        Some(match what {
            0 => 1.0,
            1 => flag(player.local),
            2 => flag(player.master),
            3 => flag(player.vr),
            // Only the local player's are kept; the others have the defaults.
            _ => {
                let speeds = if player.local { &self.speeds } else { &SPEEDS };
                speeds[(what - FIRST_SPEED) as usize]
            }
        })
    }

    /// Sets a speed of the local player; anything else is ignored. False for a number that names no value.
    pub(crate) fn set_value(&mut self, number: u32, what: u32, value: f32) -> bool {
        if what >= VALUES {
            return false;
        }
        if what >= FIRST_SPEED && value.is_finite() && self.get(number).is_some_and(|p| p.local) {
            let i = (what - FIRST_SPEED) as usize;
            self.speeds[i] = value;
            self.speed_changed[i] = true;
        }
        true
    }

    /// The object's owner: who took it, else the master; 0 if there is none.
    pub(crate) fn owner(&self, object: u32) -> u32 {
        self.owners.get(&object).copied().unwrap_or_else(|| self.master())
    }

    /// The master's number, 0 if there is none.
    pub(crate) fn master(&self) -> u32 {
        self.list.iter().find(|p| p.master).map_or(0, |p| p.number)
    }

    /// Like [`Self::owner`] with the master already found, for many objects in a row.
    pub(crate) fn owner_or(&self, object: u32, master: u32) -> u32 {
        self.owners.get(&object).copied().unwrap_or(master)
    }

    /// A script's change of an object's owner; ignored for a player who is not there.
    pub(crate) fn set_owner(&mut self, object: u32, number: u32) {
        if self.get(number).is_none() || self.owners.get(&object) == Some(&number) {
            return;
        }
        self.owners.insert(object, number);
        if self.is_changed.insert(object) {
            self.changed.push(object);
        }
    }

    /// The owners the scripts changed since the last call, each object once.
    pub(crate) fn take_owners(&mut self) -> Vec<(u32, u32)> {
        self.is_changed.clear();
        let changed = std::mem::take(&mut self.changed);
        changed
            .into_iter()
            // An owner who has left since is no longer there to report.
            .filter_map(|object| Some((object, *self.owners.get(&object)?)))
            .collect()
    }

    /// The speeds the scripts set since the last call, by their numbers.
    pub(crate) fn take_speeds(&mut self) -> Vec<(u32, f32)> {
        let changed = std::mem::take(&mut self.speed_changed);
        (FIRST_SPEED..)
            .zip(self.speeds)
            .zip(changed)
            .filter_map(|(speed, changed)| changed.then_some(speed))
            .collect()
    }
}
