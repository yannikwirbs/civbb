//! What the player's hands hold of a world's pickups, and what the scripts hear and read of it (ADRs 0303, 0306).

use civbb_format::hierarchy::Node;
use civbb_format::math::{Quat, Transform, Vec3};
use civbb_script_host::{Event, Frame, Kind};

use super::{PRESSES, Scripts, mirrored};

/// One node of the world, as far as hands care.
struct Thing {
    parent: Option<u32>,
    pickup: bool,
    /// What the scripts last said.
    pickupable: bool,
    /// At or below a pickup: something to take along, which blocks nobody.
    loose: bool,
}

/// What one hand holds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Held {
    pub node: u32,
    /// Where it is from the palm, along the wrist's axes.
    pub pos: Vec3,
    /// How it is turned to the wrist.
    pub rot: Quat,
    using: bool,
    /// Its `Pickup` has been in a frame.
    told: bool,
    /// Seconds since it was taken.
    since: f32,
}

/// The hands, and what has not reached the scripts yet.
#[derive(Default)]
pub(super) struct Holding {
    nodes: Vec<Thing>,
    hands: [Option<Held>; 2],
    /// Where hands have put objects since the last frame given, one entry a node, in our axes.
    moved: Vec<(u32, Transform)>,
    /// What was taken since then.
    pub(super) taken: Vec<u32>,
}

impl Holding {
    /// For a world of `nodes`, whose components are `kinds`.
    pub(super) fn new(nodes: &[Node], kinds: &[u32]) -> Self {
        let mut all: Vec<Thing> = Vec::with_capacity(nodes.len());
        for (i, n) in nodes.iter().enumerate() {
            let pickup = kinds.get(i).is_some_and(|&k| k & Kind::Pickup.bit() != 0);
            // Parents come before children.
            let above = n.parent.and_then(|p| all.get(p as usize)).is_some_and(|p| p.loose);
            all.push(Thing {
                parent: n.parent,
                pickup,
                pickupable: true,
                loose: pickup || above,
            });
        }
        Self {
            nodes: all,
            ..Self::default()
        }
    }

    pub(super) fn set_pickupable(&mut self, node: u32, on: bool) {
        if let Some(n) = self.nodes.get_mut(node as usize) {
            n.pickupable = on;
        }
    }

    /// The nodes that are loose.
    pub(super) fn loose(&self) -> impl Iterator<Item = u32> + '_ {
        (0..).zip(&self.nodes).filter(|(_, n)| n.loose).map(|(i, _)| i)
    }

    /// `node` and those above it.
    fn up(&self, node: u32) -> impl Iterator<Item = u32> + '_ {
        std::iter::successors(Some(node), |&n| self.nodes.get(n as usize)?.parent)
    }

    /// Where a hand has put `node` since the last frame given.
    pub(super) fn put(&self, node: u32) -> Option<Transform> {
        self.moved.iter().find(|m| m.0 == node).map(|m| m.1)
    }

    /// Nothing is held, without events.
    pub(super) fn empty(&mut self) {
        self.hands = [None; 2];
    }

    /// `delta` seconds have passed for what is held.
    pub(super) fn tick(&mut self, delta: f32) {
        for held in self.hands.iter_mut().flatten() {
            held.since += delta;
        }
    }

    /// Puts into `frame` what hands did since the last, and what they hold, for the player with `number`.
    pub(super) fn give(&mut self, frame: &mut Frame, number: Option<u32>) {
        frame.moved = self.moved.drain(..).map(|(node, t)| (node, mirrored(t))).collect();
        if let Some(number) = number {
            frame.held = (self.hands.iter().zip(1..))
                .filter_map(|(held, hand)| Some((held.as_ref()?.node, number, hand)))
                .collect();
            for held in self.hands.iter_mut().flatten() {
                held.told = true;
            }
        }
    }
}

impl Scripts {
    /// What the own hand (0 left, 1 right) holds.
    pub fn holds(&self, hand: usize) -> Option<u32> {
        self.holding.hands[hand].map(|h| h.node)
    }

    /// What both hands hold.
    pub(crate) fn held(&self) -> [Option<Held>; 2] {
        self.holding.hands
    }

    /// Whether a hand can take `node` now.
    pub(crate) fn takeable(&self, node: u32) -> bool {
        let running = self.ready && self.frames.is_some();
        running && (self.holding.nodes.get(node as usize)).is_some_and(|n| n.pickup && n.pickupable)
    }

    /// Every node a hand can take now.
    pub(crate) fn takeables(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.holding.nodes.len() as u32).filter(|&n| self.takeable(n))
    }

    /// The object meant by what meets `node` first: it, or the nearest above it that a hand can take.
    pub(crate) fn meant(&self, node: u32) -> Option<u32> {
        self.holding.up(node).find(|&n| self.takeable(n))
    }

    /// Whether `node` is at or below what a hand holds.
    pub(crate) fn in_hand(&self, node: u32) -> bool {
        let held = self.holding.hands.map(|h| h.map(|h| h.node));
        held != [None; 2] && self.holding.up(node).any(|n| held.contains(&Some(n)))
    }

    /// Whether `node` is at or below a pickup.
    pub(crate) fn loose(&self, node: u32) -> bool {
        (self.holding.nodes.get(node as usize)).is_some_and(|n| n.loose)
    }

    /// The hand takes `node`, which is `pos` from its palm and turned by `rot` to its wrist; what the other hand has,
    /// that one lets go of. False if it cannot be taken now.
    pub(crate) fn hold(&mut self, hand: usize, node: u32, pos: Vec3, rot: Quat) -> bool {
        if !self.takeable(node) || self.events.len() >= PRESSES {
            return false;
        }
        for h in 0..2 {
            if h == hand || self.holds(h) == Some(node) {
                self.let_go(h);
            }
        }
        self.holding.hands[hand] = Some(Held {
            node,
            pos,
            rot,
            using: false,
            told: false,
            since: 0.0,
        });
        self.events.push((Event::Pickup, node));
        if !self.holding.taken.contains(&node) {
            self.holding.taken.push(node);
        }
        true
    }

    /// The hand lets go of what it holds, if anything. Never refused: each drop belongs to a take that was let in.
    pub(crate) fn let_go(&mut self, hand: usize) {
        self.using(hand, false);
        if let Some(held) = self.holding.hands[hand].take() {
            self.events.push((Event::Drop, held.node));
        }
    }

    /// The hand starts or stops to use what it holds.
    pub(crate) fn using(&mut self, hand: usize, on: bool) {
        let room = self.events.len() < PRESSES;
        let Some(held) = &mut self.holding.hands[hand] else {
            return;
        };
        if on == held.using || (on && !room) {
            return;
        }
        held.using = on;
        let event = if on { Event::PickupUseDown } else { Event::PickupUseUp };
        self.events.push((event, held.node));
    }

    /// A hand has put `node` at `local`; the scripts hear of it with their next frame.
    pub(crate) fn carried(&mut self, node: u32, local: Transform) {
        match self.holding.moved.iter_mut().find(|m| m.0 == node) {
            Some(m) => m.1 = local,
            None => self.holding.moved.push((node, local)),
        }
    }

    /// Lets go with each hand whose hold the scripts have heard of and of which `lost` says it is over. Not before:
    /// what is said of the object may be meant for the hold before.
    pub(super) fn let_go_of(&mut self, lost: impl Fn(u32, f32) -> bool) {
        for h in 0..2 {
            if self.holding.hands[h].is_some_and(|held| held.told && lost(held.node, held.since)) {
                self.let_go(h);
            }
        }
    }

    /// A script's `Drop` of `node`. With `placed` the script has put it somewhere since, so where the hand had it is
    /// forgotten.
    pub(super) fn drop_object(&mut self, node: u32, placed: bool) {
        for h in 0..2 {
            if self.holding.hands[h].is_some_and(|held| held.node == node && held.told) {
                self.let_go(h);
                if placed {
                    self.holding.moved.retain(|m| m.0 != node);
                }
            }
        }
    }
}
