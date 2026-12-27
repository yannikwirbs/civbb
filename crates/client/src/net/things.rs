//! The toy box as the node tells it (ADRs 0217, 0222): the items there are to spawn, and every thing made of them. The network
//! thread bounds how many there are.

use std::collections::BTreeMap;

use civbb_protocol::PlayerId;
use civbb_protocol::thing::{Hand, Item, MAX_THINGS, Part, Spot, Thing, ThingId};

/// Most things one player may make, as the node counts.
pub const PER_PLAYER: usize = 8;

/// What this player and another let each other do (ADR 0244).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Dressing {
    /// The other asks to dress this player, which has not answered.
    pub asks: bool,
    /// The other lets this player dress it.
    pub lets: bool,
    /// This player lets the other dress it.
    pub may: bool,
}

/// The items and the things.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Things {
    /// This player, as things name it.
    pub you: Option<PlayerId>,
    /// This player may remove everything.
    pub host: bool,
    /// What can be made, by the numbers that things and requests have for it.
    pub items: Vec<Item>,
    /// Counts the lists of items.
    pub lists: u32,
    /// The things.
    pub all: BTreeMap<ThingId, Thing>,
    /// Those of the players here with whom something of [`Dressing`] holds.
    pub dressing: BTreeMap<PlayerId, Dressing>,
    /// `all` is complete: not between a join and the end of its snapshot, when what was there before still shows.
    pub settled: bool,
}

impl Things {
    /// Forgets everything for a join as `you`; what comes next is the snapshot.
    pub fn join(&mut self, you: PlayerId) {
        *self = Things {
            you: Some(you),
            lists: self.lists,
            ..Things::default()
        };
    }

    /// Takes in a list of items.
    pub fn offer(&mut self, host: bool, items: Vec<Item>) {
        (self.host, self.items) = (host, items);
        self.lists = self.lists.wrapping_add(1);
    }

    /// Takes in the newest states of things.
    pub fn put(&mut self, things: impl IntoIterator<Item = Thing>) {
        self.all.extend(things.into_iter().map(|t| (t.id, t)));
    }

    /// What `who` holds in `hand`.
    pub fn held(&self, who: PlayerId, hand: Hand) -> Option<ThingId> {
        let holds = |t: &&Thing| matches!(t.spot, Spot::Held { by, grip, .. } if by == who && grip.hand == hand);
        self.all.values().find(holds).map(|t| t.id)
    }

    /// What `who` wears on `part`.
    pub fn worn(&self, who: PlayerId, on: Part) -> Option<ThingId> {
        let wears = |t: &&Thing| matches!(t.spot, Spot::Worn { by, part, .. } if by == who && part == on);
        self.all.values().find(wears).map(|t| t.id)
    }

    /// Whether this player can make nothing more.
    pub fn full(&self) -> bool {
        let own = self.all.values().filter(|t| Some(t.owner) == self.you).count();
        own >= PER_PLAYER || self.all.len() >= MAX_THINGS
    }
}
