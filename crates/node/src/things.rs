//! The things in one instance (ADRs 0217, 0225): what lies where, who holds or wears what and who waits for it, and the rules by which
//! requests change that. No network and no clock: the instance tells what changed, when it is time to.

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;

use civbb_protocol::pose::{Pose, ROOT_STEP, rotation};
use civbb_protocol::thing::{Adjust, Grip, Hand, MAX_THINGS, Part, Place, Request, Spot, Thing, ThingId};
use civbb_protocol::{PlayerId, ServerControl};

/// Most things one player may spawn.
const PER_PLAYER: usize = 8;
/// How far a player of [`EYE`] or less reaches, in metres from where it stands: the 3 m of a VR ray from a stretched arm, and what
/// it walks while the request is under way. Taller ones reach further by as much.
const REACH: f64 = 6.0;
/// The eye height in metres from which on the reach grows.
const EYE: f64 = 1.6;
/// The eye height in metres past which it doesn't: the client's `player::EYE_MAX`.
const EYE_MAX: f64 = 5.0;
/// How far below its feet a player may put something down, in metres: who flies lets go of things high up.
const DROP: f64 = 1000.0;

/// Whether who connects from `address` is the host: whoever sits at the node's own PC, until there are roles (#191). Behind a UDP
/// tunnel that is everybody, so it allows [`Request::Clear`] and nothing else.
pub fn is_host(address: IpAddr) -> bool {
    address.to_canonical().is_loopback()
}

/// Where a player is and how far it reaches.
#[derive(Clone, Copy)]
pub struct Stand {
    root: [i32; 3],
    reach: f64,
}

impl Stand {
    /// By its newest pose.
    pub fn of(pose: &Pose) -> Stand {
        let eye = f64::from(pose.platform.eye_height) / 1000.0;
        Stand {
            root: pose.root,
            reach: REACH * eye.clamp(EYE, EYE_MAX) / EYE,
        }
    }

    /// Metres to a position, per axis.
    fn to(&self, pos: [i32; 3]) -> [f64; 3] {
        std::array::from_fn(|i| (f64::from(pos[i]) - f64::from(self.root[i])) * f64::from(ROOT_STEP))
    }

    fn reaches(&self, pos: [i32; 3]) -> bool {
        length(self.to(pos)) <= self.reach
    }

    /// Whether one of the two reaches the other: what is held is at its holder, whose arms may be the long ones.
    pub(crate) fn meets(&self, other: &Stand) -> bool {
        length(self.to(other.root)) <= self.reach.max(other.reach)
    }

    /// Whether it may put something there: in reach, or below that, as things fall.
    fn puts(&self, place: &Place) -> bool {
        let [x, y, z] = self.to(place.pos);
        length([x, y.max(0.0), z]) <= self.reach && y >= -DROP
    }
}

fn length(v: [f64; 3]) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}

/// A player's hand and how it holds something, or will.
#[derive(Clone, Copy, PartialEq)]
struct Hold {
    by: PlayerId,
    grip: Grip,
}

impl Hold {
    fn is(&self, by: PlayerId, hand: Hand) -> bool {
        self.by == by && self.grip.hand == hand
    }
}

#[derive(Clone, Copy)]
enum At {
    Lying(Place),
    Held { hold: Hold, waits: Option<Hold> },
    Worn { by: PlayerId, part: Part, adjust: Adjust },
}

impl At {
    /// Who holds or wears it.
    fn with(&self) -> Option<PlayerId> {
        match *self {
            At::Lying(_) => None,
            At::Held { hold, .. } => Some(hold.by),
            At::Worn { by, .. } => Some(by),
        }
    }

    fn wears(&self, who: PlayerId, on: Part) -> bool {
        matches!(*self, At::Worn { by, part, .. } if by == who && part == on)
    }
}

struct Entry {
    item: u8,
    owner: PlayerId,
    at: At,
}

/// What clients are to be told.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Change {
    pub(crate) things: Vec<Thing>,
    pub(crate) gone: Vec<ThingId>,
}

impl Change {
    /// The messages that say it, none if nothing changed. More things than there may be at once can be gone: those made and put away
    /// since the last time.
    pub fn messages(&self) -> impl Iterator<Item = ServerControl> {
        let gone = self
            .gone
            .chunks(MAX_THINGS)
            .map(|gone| ServerControl::ThingsGone { things: gone.to_vec() });
        let things = self.things.chunks(MAX_THINGS).map(|things| ServerControl::Things {
            things: things.to_vec(),
        });
        gone.chain(things)
    }
}

/// The things of one instance. A hand holds one thing, waits for one, or neither; a part of a body wears one or none.
pub struct Table {
    /// How many items there are to spawn.
    items: usize,
    things: BTreeMap<ThingId, Entry>,
    /// The number the next thing may get.
    next: u16,
    /// What changed since [`Table::news`].
    changed: BTreeSet<ThingId>,
}

impl Table {
    /// An empty one, for a node with that many items.
    pub fn new(items: usize) -> Table {
        Table {
            items,
            things: BTreeMap::new(),
            next: 0,
            changed: BTreeSet::new(),
        }
    }

    /// Everything there is, for who joins.
    pub fn all(&self) -> Change {
        self.about(self.things.keys().copied())
    }

    /// Whether there is anything to tell.
    pub fn has_news(&self) -> bool {
        !self.changed.is_empty()
    }

    /// How it is now with all that changed since the last time, for everybody.
    pub fn news(&mut self) -> Change {
        let changed = std::mem::take(&mut self.changed);
        self.about(changed)
    }

    /// Does what player `who` asks if it may; `stands` says where a player is, `None` while it has sent no pose. `Err` means that
    /// nothing changed, and is for `who` alone: how it is with the thing it asked about, and with all that is yet to be told, as it may
    /// have to do with that.
    pub fn ask(
        &mut self,
        who: PlayerId,
        host: bool,
        request: &Request,
        stands: impl Fn(PlayerId) -> Option<Stand>,
    ) -> Result<(), Change> {
        if let Some(changed) = self.change(who, host, request, stands) {
            self.changed.extend(changed);
            return Ok(());
        }
        Err(self.truth(request))
    }

    /// What who asked for something refused is told.
    pub fn truth(&self, request: &Request) -> Change {
        match *request {
            Request::Take { thing, .. }
            | Request::PutDown { thing, .. }
            | Request::PutAway { thing }
            | Request::Wear { thing, .. }
            | Request::Dress { thing, .. } => {
                let mut ids = self.changed.clone();
                ids.insert(thing);
                self.about(ids)
            }
            Request::Spawn { .. } | Request::Clear | Request::AskToDress { .. } | Request::MayDress { .. } => {
                Change::default()
            }
        }
    }

    /// [`Table::ask`]: what changed, `None` if refused. Every check comes before the first change.
    fn change(
        &mut self,
        who: PlayerId,
        host: bool,
        request: &Request,
        stands: impl Fn(PlayerId) -> Option<Stand>,
    ) -> Option<Vec<ThingId>> {
        let me = stands(who)?;
        let meets = |a, b| matches!((stands(a), stands(b)), (Some(a), Some(b)) if a.meets(&b));
        match *request {
            Request::Spawn { item, ref place } => {
                let own = self.things.values().filter(|t| t.owner == who).count();
                let full = own >= PER_PLAYER || self.things.len() >= MAX_THINGS;
                if usize::from(item) >= self.items || full || !me.puts(place) {
                    return None;
                }
                // Numbers are not used again right away, so a late request is never about a newer thing.
                while self.things.contains_key(&ThingId(self.next)) {
                    self.next = self.next.wrapping_add(1);
                }
                let id = ThingId(self.next);
                self.next = self.next.wrapping_add(1);
                let entry = Entry {
                    item,
                    owner: who,
                    at: At::Lying(*place),
                };
                self.things.insert(id, entry);
                Some(vec![id])
            }
            Request::Take { thing, grip } => {
                let mine = Hold { by: who, grip };
                let at = match self.things.get(&thing)?.at {
                    At::Lying(place) if me.reaches(place.pos) => At::Held {
                        hold: mine,
                        waits: None,
                    },
                    At::Worn { by, .. } if by == who => At::Held {
                        hold: mine,
                        waits: None,
                    },
                    // Another way, or with the other hand.
                    At::Held { hold, waits } if hold.by == who => At::Held { hold: mine, waits },
                    // Who came first waits, unless it went away since.
                    At::Held { hold, waits }
                        if meets(who, hold.by) && waits.is_none_or(|w| w.by == who || !meets(w.by, hold.by)) =>
                    {
                        At::Held {
                            hold,
                            waits: Some(mine),
                        }
                    }
                    _ => return None,
                };
                let offset = grip.offset.pos.metres().map(f64::from);
                let full = self
                    .things
                    .iter()
                    .any(|(&id, t)| matches!(t.at, At::Held { hold, .. } if id != thing && hold.is(who, grip.hand)));
                if length(offset) > me.reach || full {
                    return None;
                }
                let mut changed = vec![thing];
                for (&id, t) in &mut self.things {
                    if id == thing {
                        t.at = at;
                    } else if let At::Held { waits, .. } = &mut t.at
                        && waits.is_some_and(|w| w.is(who, grip.hand))
                    {
                        *waits = None;
                        changed.push(id);
                    }
                }
                Some(changed)
            }
            Request::PutDown { thing, ref place } => {
                let entry = self.things.get_mut(&thing)?;
                entry.at = match entry.at {
                    At::Held {
                        hold,
                        waits: Some(next),
                    } if hold.by == who && meets(next.by, who) => At::Held {
                        hold: next,
                        waits: None,
                    },
                    At::Held { hold, .. } if hold.by == who && me.puts(place) => At::Lying(*place),
                    At::Held { hold, waits: Some(w) } if w.by == who => At::Held { hold, waits: None },
                    At::Worn { by, .. } if by == who && me.puts(place) => At::Lying(*place),
                    _ => return None,
                };
                Some(vec![thing])
            }
            Request::PutAway { thing } => {
                let t = self.things.get(&thing)?;
                if t.owner != who && t.at.with() != Some(who) {
                    return None;
                }
                self.things.remove(&thing);
                Some(vec![thing])
            }
            Request::Clear if host => Some(std::mem::take(&mut self.things).into_keys().collect()),
            Request::Clear => None,
            // What one has already: only [`Request::Dress`] puts anything onto another.
            Request::Wear { thing, part, adjust } => {
                let taken = |(&id, t): (&ThingId, &Entry)| id != thing && t.at.wears(who, part);
                if self.things.get(&thing)?.at.with() != Some(who) || self.things.iter().any(taken) {
                    return None;
                }
                self.things.get_mut(&thing)?.at = At::Worn { by: who, part, adjust };
                Some(vec![thing])
            }
            // Whether `on` lets `who` is for the caller to check (ADR 0244).
            Request::Dress { thing, who: on, part } => {
                let At::Held { hold, waits: None } = self.things.get(&thing)?.at else {
                    return None;
                };
                let taken = self.things.values().any(|t| t.at.wears(on, part));
                if hold.by != who || on == who || !meets(who, on) || taken {
                    return None;
                }
                let adjust = Adjust::default();
                self.things.get_mut(&thing)?.at = At::Worn { by: on, part, adjust };
                Some(vec![thing])
            }
            // Not about things: the instance's [`crate::dressing`].
            Request::AskToDress { .. } | Request::MayDress { .. } => None,
        }
    }

    /// Player `who` is gone for good; `stands` still knows it. It lets go of what it holds and wears, where it stood; then its things go,
    /// except those that somebody else holds or wears, which are theirs from now on. To be told before anybody is told that `who` left.
    pub fn leave(&mut self, who: PlayerId, stands: impl Fn(PlayerId) -> Option<Stand>) {
        // Who has sent no pose has touched nothing.
        let Some(me) = stands(who) else {
            return;
        };
        let changed = &mut self.changed;
        let stood = At::Lying(Place {
            pos: me.root,
            rot: rotation::encode([0.0, 0.0, 0.0, 1.0]),
        });
        for (&id, t) in &mut self.things {
            match &mut t.at {
                At::Held { hold, waits } if hold.by == who => {
                    let next = waits.take().filter(|w| stands(w.by).is_some_and(|s| s.meets(&me)));
                    t.at = next.map_or(stood, |hold| At::Held { hold, waits: None });
                    changed.insert(id);
                }
                At::Worn { by, .. } if *by == who => {
                    t.at = stood;
                    changed.insert(id);
                }
                At::Held { waits, .. } if waits.is_some_and(|w| w.by == who) => {
                    *waits = None;
                    changed.insert(id);
                }
                _ => {}
            }
            if t.owner == who {
                t.owner = t.at.with().unwrap_or(who);
                changed.insert(id);
            }
        }
        self.things.retain(|_, t| t.owner != who);
    }

    /// Players `a` and `b` are apart from now on: neither waits any more for what the other holds.
    pub fn part(&mut self, a: PlayerId, b: PlayerId) {
        for (&id, t) in &mut self.things {
            if let At::Held { hold, waits } = &mut t.at
                && waits.is_some_and(|w| (hold.by, w.by) == (a, b) || (hold.by, w.by) == (b, a))
            {
                *waits = None;
                self.changed.insert(id);
            }
        }
    }

    /// How it is with these things now.
    pub(crate) fn about(&self, ids: impl IntoIterator<Item = ThingId>) -> Change {
        let mut change = Change::default();
        for id in ids {
            match self.things.get(&id) {
                Some(t) => change.things.push(Thing {
                    id,
                    item: t.item,
                    owner: t.owner,
                    spot: match t.at {
                        At::Lying(place) => Spot::Lying(place),
                        At::Held { hold, waits } => Spot::Held {
                            by: hold.by,
                            grip: hold.grip,
                            waits: waits.map(|w| w.by),
                        },
                        At::Worn { by, part, adjust } => Spot::Worn { by, part, adjust },
                    },
                }),
                None => change.gone.push(id),
            }
        }
        change
    }
}

#[cfg(test)]
mod tests {
    use civbb_protocol::Message;
    use civbb_protocol::pose::{Goal, Platform, Point};

    use super::*;

    const A: PlayerId = PlayerId(1);
    const B: PlayerId = PlayerId(2);
    const C: PlayerId = PlayerId(3);
    /// Has sent no pose.
    const NOWHERE: PlayerId = PlayerId(4);
    const LEFT: Hand = Hand::Left;
    const RIGHT: Hand = Hand::Right;
    const ADJUST: Adjust = Adjust {
        shift: [1, -2, 3],
        turn: [0; 3],
        size: -128,
    };

    fn stand(x: f32, eye_height: u16) -> Stand {
        Stand::of(&Pose {
            root: Pose::root_from_metres([x, 10.0, 0.0]),
            platform: Platform {
                eye_height,
                ..Platform::default()
            },
            ..Pose::default()
        })
    }

    /// Some room: who stands where.
    struct Room {
        table: Table,
        stands: BTreeMap<PlayerId, Stand>,
    }

    fn place(x: f32, y: f32) -> Place {
        Place {
            pos: Pose::root_from_metres([x, y, 0.0]),
            rot: 7,
        }
    }

    fn grip(hand: Hand, metres: f32) -> Grip {
        let pos = Point::from_metres([0.0, 0.0, metres]);
        Grip {
            hand,
            offset: Goal { pos, rot: 9 },
        }
    }

    fn worn(by: PlayerId, part: Part) -> Spot {
        let adjust = ADJUST;
        Spot::Worn { by, part, adjust }
    }

    fn held(by: PlayerId, hand: Hand, waits: Option<PlayerId>) -> Spot {
        let grip = grip(hand, 0.1);
        Spot::Held { by, grip, waits }
    }

    impl Room {
        /// A, B and C one metre apart, with three items to spawn.
        fn new() -> Room {
            let stands = [(A, 0.0), (B, 1.0), (C, 2.0)].map(|(p, x)| (p, stand(x, 1500)));
            Room {
                table: Table::new(3),
                stands: stands.into(),
            }
        }

        fn ask(&mut self, who: PlayerId, request: Request) -> Result<Change, Change> {
            let stands = &self.stands;
            let before = self.table.all();
            let answer = self.table.ask(who, who == A, &request, |p| stands.get(&p).copied());
            if answer.is_err() {
                assert_eq!(self.table.all(), before, "refused, but changed something");
            }
            answer.map(|()| self.table.news())
        }

        /// A thing of `who`'s at the feet of A.
        fn spawn(&mut self, who: PlayerId) -> ThingId {
            let place = place(0.0, 10.0);
            let made = self.ask(who, Request::Spawn { item: 2, place }).expect("spawned");
            assert_eq!(
                (made.things.len(), made.things[0].owner, made.things[0].item),
                (1, who, 2)
            );
            assert_eq!(made.things[0].spot, Spot::Lying(place));
            made.things[0].id
        }

        fn take(&mut self, who: PlayerId, thing: ThingId, hand: Hand) -> Result<Change, Change> {
            let grip = grip(hand, 0.1);
            self.ask(who, Request::Take { thing, grip })
        }

        fn put(&mut self, who: PlayerId, thing: ThingId) -> Result<Change, Change> {
            let place = place(0.5, 10.0);
            self.ask(who, Request::PutDown { thing, place })
        }

        fn wear(&mut self, who: PlayerId, thing: ThingId, part: Part) -> Result<Change, Change> {
            let adjust = ADJUST;
            self.ask(who, Request::Wear { thing, part, adjust })
        }

        fn leave(&mut self, who: PlayerId) -> Change {
            let stands = &self.stands;
            self.table.leave(who, |p| stands.get(&p).copied());
            self.stands.remove(&who);
            self.table.news()
        }

        fn thing(&self, id: ThingId) -> Option<Thing> {
            self.table.about([id]).things.first().copied()
        }

        fn spot(&self, id: ThingId) -> Spot {
            self.thing(id).expect("there").spot
        }
    }

    #[test]
    fn two_reach_for_one_thing_and_it_goes_from_hand_to_hand() {
        let mut r = Room::new();
        let t = r.spawn(A);
        assert_eq!(
            r.take(A, t, LEFT).expect("lies there").things[0].spot,
            held(A, LEFT, None)
        );
        // Nobody can take it away; the first to reach for it waits, the next is told so.
        assert_eq!(
            r.take(B, t, RIGHT).expect("waits").things[0].spot,
            held(A, LEFT, Some(B))
        );
        assert_eq!(
            r.take(C, t, LEFT).expect_err("waits already").things[0].spot,
            held(A, LEFT, Some(B))
        );
        assert!(r.put(C, t).is_err());
        // To the other hand: it still waits.
        r.take(A, t, RIGHT).expect("one's own");
        assert_eq!(r.spot(t), held(A, RIGHT, Some(B)));
        assert_eq!(r.put(A, t).expect("lets go").things[0].spot, held(B, RIGHT, None));
        assert_eq!(r.thing(t).expect("there").owner, A);
        assert!(r.put(A, t).is_err(), "no longer A's to put down");

        // Who gives up waiting gets nothing.
        r.take(C, t, LEFT).expect("waits");
        assert_eq!(r.put(C, t).expect("gives up").things[0].spot, held(B, RIGHT, None));
        assert_eq!(
            r.put(B, t).expect("puts it down").things[0].spot,
            Spot::Lying(place(0.5, 10.0))
        );
    }

    #[test]
    fn who_waits_and_goes_away_loses_the_turn() {
        let mut r = Room::new();
        let t = r.spawn(A);
        r.take(A, t, LEFT).expect("lies there");
        r.take(B, t, RIGHT).expect("waits");
        r.stands.insert(B, stand(100.0, 1500));
        assert_eq!(
            r.take(C, t, LEFT).expect("B is away").things[0].spot,
            held(A, LEFT, Some(C))
        );
        r.stands.insert(C, stand(100.0, 1500));
        r.put(A, t).expect("lets go");
        assert_eq!(r.spot(t), Spot::Lying(place(0.5, 10.0)));
    }

    #[test]
    fn a_hand_does_one_thing() {
        let mut r = Room::new();
        let [a, b, c] = [r.spawn(A), r.spawn(A), r.spawn(A)];
        r.take(A, a, LEFT).expect("free");
        assert!(r.take(A, b, LEFT).is_err(), "full");
        r.take(A, b, RIGHT).expect("free");
        assert!(r.take(A, a, RIGHT).is_err(), "full");
        // Waiting for one, then for another: the first is told that nobody waits any more.
        r.take(B, a, LEFT).expect("waits");
        let change = r.take(B, b, LEFT).expect("waits for the other");
        assert_eq!(change.things.len(), 2);
        assert_eq!((r.spot(a), r.spot(b)), (held(A, LEFT, None), held(A, RIGHT, Some(B))));
        r.take(B, c, LEFT).expect("takes a third");
        assert_eq!((r.spot(b), r.spot(c)), (held(A, RIGHT, None), held(B, LEFT, None)));
        // A full hand cannot wait.
        assert!(r.take(B, a, LEFT).is_err());
    }

    #[test]
    fn who_wears_a_thing_put_it_on_and_alone_takes_it_off() {
        let mut r = Room::new();
        let [hat, other] = [r.spawn(A), r.spawn(A)];
        // Only what one has in a hand: nothing jumps onto a head, and none is put onto somebody else's.
        assert!(r.wear(A, hat, Part::Head).is_err(), "it lies there");
        r.take(A, hat, LEFT).expect("lies there");
        assert!(r.wear(B, hat, Part::Head).is_err(), "it is in A's hand");
        r.take(B, hat, LEFT).expect("waits");
        let change = r.wear(A, hat, Part::Head).expect("puts it on");
        assert_eq!(change.things[0].spot, worn(A, Part::Head));

        // B waited, and has it no more than anybody else now; B's hand is free and A's too.
        assert!(r.take(B, hat, LEFT).is_err() && r.put(B, hat).is_err());
        assert!(r.wear(B, hat, Part::Face).is_err());
        assert!(r.ask(B, Request::PutAway { thing: hat }).is_err());
        r.take(A, other, LEFT).expect("the hand is free");
        // One thing on each part; the same one can go to another part, or sit another way.
        assert!(r.wear(A, other, Part::Head).is_err(), "there is a hat");
        r.wear(A, other, Part::Hips).expect("free");
        assert!(r.wear(A, hat, Part::Hips).is_err(), "taken");
        r.wear(A, hat, Part::Back).expect("free");
        let (thing, part, adjust) = (hat, Part::Back, Adjust::default());
        r.ask(A, Request::Wear { thing, part, adjust }).expect("one's own");
        assert_eq!(r.spot(hat), Spot::Worn { by: A, part, adjust });

        // Off into a hand, or down; a full hand doesn't take it.
        r.take(A, hat, RIGHT).expect("one's own");
        assert_eq!(r.spot(hat), held(A, RIGHT, None));
        assert!(r.take(A, other, RIGHT).is_err(), "full");
        let far = Place {
            pos: Pose::root_from_metres([9.0, 10.0, 0.0]),
            rot: 0,
        };
        assert!(
            r.ask(
                A,
                Request::PutDown {
                    thing: other,
                    place: far
                }
            )
            .is_err()
        );
        let down = r.put(A, other).expect("takes it off");
        assert_eq!(down.things[0].spot, Spot::Lying(place(0.5, 10.0)));
        // The owner may put away what another wears; who is not there wears nothing.
        r.put(A, hat).expect("lets go");
        r.take(B, hat, LEFT).expect("lies there");
        r.wear(B, hat, Part::Head).expect("holds it");
        r.ask(A, Request::PutAway { thing: hat }).expect("owns it");
        assert!(r.wear(NOWHERE, other, Part::Head).is_err());
        assert!(r.wear(A, hat, Part::Head).is_err(), "gone");
    }

    #[test]
    fn a_thing_goes_onto_another_only_from_ones_own_hand_onto_a_free_part() {
        let mut r = Room::new();
        let [hat, other] = [r.spawn(A), r.spawn(A)];
        let dress = |r: &mut Room, who, thing, on| {
            let part = Part::Head;
            r.ask(who, Request::Dress { thing, who: on, part })
        };
        assert!(dress(&mut r, A, hat, B).is_err(), "it lies there");
        r.take(A, hat, LEFT).expect("lies there");
        assert!(dress(&mut r, C, hat, B).is_err(), "it is in A's hand");
        assert!(dress(&mut r, A, hat, A).is_err(), "that is wearing it");
        assert!(dress(&mut r, A, hat, NOWHERE).is_err(), "nowhere");
        r.stands.insert(B, stand(100.0, 1500));
        assert!(dress(&mut r, A, hat, B).is_err(), "too far");
        r.stands.insert(B, stand(1.0, 1500));
        r.take(C, hat, LEFT).expect("waits");
        assert!(dress(&mut r, A, hat, B).is_err(), "C waits for it");
        r.put(C, hat).expect("gives up");
        let change = dress(&mut r, A, hat, B).expect("onto B");
        let (part, adjust) = (Part::Head, Adjust::default());
        assert_eq!(change.things[0].spot, Spot::Worn { by: B, part, adjust });
        r.take(A, other, LEFT).expect("the hand is free");
        assert!(dress(&mut r, A, other, B).is_err(), "there is a hat");

        // The wearer's to take off and to dial, the owner's to put away.
        assert!(r.take(A, hat, RIGHT).is_err() && r.put(A, hat).is_err() && r.wear(A, hat, Part::Back).is_err());
        r.wear(B, hat, Part::Back).expect("B's to wear");
        r.ask(A, Request::PutAway { thing: hat }).expect("A's own");
    }

    #[test]
    fn who_leaves_takes_off_what_others_own_and_leaves_them_what_they_wear() {
        let mut r = Room::new();
        let [lent, own, given] = [r.spawn(B), r.spawn(A), r.spawn(A)];
        for (who, thing, part) in [(A, lent, Part::Head), (A, own, Part::Face), (B, given, Part::Head)] {
            r.take(who, thing, LEFT).expect("lies there");
            r.wear(who, thing, part).expect("holds it");
        }
        let change = r.leave(A);
        assert_eq!(change.gone, [own]);
        let of = |id| r.thing(id).map(|t| (t.owner, t.spot));
        assert_eq!(of(given), Some((B, worn(B, Part::Head))));
        let rot = rotation::encode([0.0, 0.0, 0.0, 1.0]);
        let pos = Pose::root_from_metres([0.0, 10.0, 0.0]);
        assert_eq!(of(lent), Some((B, Spot::Lying(Place { pos, rot }))));
    }

    #[test]
    fn who_leaves_takes_its_things_along_except_from_others_hands() {
        let mut r = Room::new();
        let [lies, given, waited, mine] = [r.spawn(A), r.spawn(A), r.spawn(A), r.spawn(B)];
        r.take(B, given, LEFT).expect("lies there");
        r.take(A, waited, LEFT).expect("lies there");
        r.take(C, waited, LEFT).expect("waits");
        r.take(A, mine, RIGHT).expect("lies there");
        let change = r.leave(A);
        assert_eq!(change.gone, [lies]);
        assert_eq!(change.things.len(), 3);
        let of = |id| r.thing(id).map(|t| (t.owner, t.spot));
        assert_eq!(of(given), Some((B, held(B, LEFT, None))));
        assert_eq!(of(waited), Some((C, held(C, LEFT, None))));
        let rot = rotation::encode([0.0, 0.0, 0.0, 1.0]);
        let pos = Pose::root_from_metres([0.0, 10.0, 0.0]);
        assert_eq!(of(mine), Some((B, Spot::Lying(Place { pos, rot }))));

        // Who only waited waits no more.
        r.take(B, waited, RIGHT).expect("waits");
        let change = r.leave(B);
        assert_eq!(r.spot(waited), held(C, LEFT, None));
        assert_eq!((change.things.len(), change.gone), (1, vec![given, mine]));
        assert_eq!(r.leave(NOWHERE), Change::default());
    }

    #[test]
    fn limits_hold_for_each_and_for_all() {
        let mut r = Room::new();
        let first = r.spawn(A);
        for _ in 1..PER_PLAYER {
            r.spawn(A);
        }
        let spawn = Request::Spawn {
            item: 0,
            place: place(0.0, 10.0),
        };
        assert_eq!(r.ask(A, spawn), Err(Change::default()));
        // Another's hand frees no room, putting away does, whoever of the two does it.
        r.take(B, first, LEFT).expect("lies there");
        assert!(r.ask(A, spawn).is_err());
        assert!(
            r.ask(C, Request::PutAway { thing: first }).is_err(),
            "neither owner nor holder"
        );
        let away = r.ask(B, Request::PutAway { thing: first }).expect("holds it");
        assert_eq!((away.things.len(), away.gone), (0, vec![first]));
        let next = r.ask(A, spawn).expect("room again").things[0].id;
        assert_ne!(next, first, "numbers are not used again right away");
        r.ask(A, Request::PutAway { thing: next }).expect("owns it");
        assert_eq!(
            r.ask(A, Request::PutAway { thing: next }).expect_err("gone").gone,
            [next]
        );

        for i in 10..18 {
            r.stands.insert(PlayerId(i), stand(0.0, 1500));
            while r.ask(PlayerId(i), spawn).is_ok() {}
        }
        assert_eq!(r.table.all().things.len(), MAX_THINGS);
        assert!(r.ask(B, Request::Clear).is_err(), "not the host");
        let clear = r.ask(A, Request::Clear).expect("the host");
        assert_eq!((clear.things.len(), clear.gone.len()), (0, MAX_THINGS));
        assert_eq!(r.ask(A, Request::Clear), Ok(Change::default()));
    }

    #[test]
    fn things_made_changed_and_gone_between_two_tellings_are_told_as_they_are() {
        let mut r = Room::new();
        let kept = r.spawn(A);
        let stands = &r.stands;
        let mut ask = |request| r.table.ask(A, true, &request, |p| stands.get(&p).copied());
        let place = place(0.0, 10.0);
        // More than fit a message.
        for i in 1..=100 {
            ask(Request::Spawn { item: 0, place }).expect("room");
            ask(Request::PutAway { thing: ThingId(i) }).expect("there");
        }
        ask(Request::Take {
            thing: kept,
            grip: grip(LEFT, 0.1),
        })
        .expect("lies there");
        ask(Request::Spawn { item: 1, place }).expect("room");
        let news = r.table.news();
        let messages: Vec<_> = news.messages().collect();
        for m in &messages {
            assert_eq!(ServerControl::decode(&m.encode()).as_ref(), Ok(m));
        }
        let mut known = BTreeMap::new();
        hear(&mut known, &news);
        assert_eq!(known.into_values().collect::<Vec<_>>(), r.table.all().things);
        assert_eq!((messages.len(), r.spot(kept)), (3, held(A, LEFT, None)));
        assert!(!r.table.has_news() && r.table.news() == Change::default());
    }

    #[test]
    fn reach_is_measured_from_the_newest_pose() {
        let mut r = Room::new();
        let t = r.spawn(A);
        let spawn = |x, y| Request::Spawn {
            item: 0,
            place: place(x, y),
        };
        assert!(r.ask(A, spawn(5.9, 10.0)).is_ok());
        assert!(r.ask(A, spawn(6.1, 10.0)).is_err());
        assert!(r.ask(A, spawn(0.0, 16.1)).is_err());
        // Who flies puts things down on the ground far below.
        assert!(r.ask(A, spawn(5.9, -900.0)).is_ok());
        assert!(r.ask(A, spawn(0.0, -1000.0)).is_err());
        let place = Place {
            pos: [i32::MIN, i32::MAX, i32::MIN],
            rot: u32::MAX,
        };
        assert!(r.ask(A, Request::Spawn { item: 0, place }).is_err());
        let place = super::tests::place(0.0, 10.0);
        assert!(r.ask(A, Request::Spawn { item: 3, place }).is_err(), "no such item");

        // Six metres for people, a tall avatar's more, one that says to be a tower's no more than that.
        r.stands.insert(B, stand(6.1, 1600));
        assert!(r.take(B, t, LEFT).is_err());
        r.stands.insert(B, stand(18.0, 5000));
        r.take(B, t, LEFT).expect("tall");
        // Who holds it may be the tall one of the two.
        r.take(A, t, LEFT).expect("reaches B");
        r.stands.insert(C, stand(19.0, u16::MAX));
        let u = r.spawn(A);
        assert!(r.take(C, u, LEFT).is_err());

        // Not held further away than one reaches; who has sent no pose does nothing.
        let far = |metres| Request::Take {
            thing: u,
            grip: grip(RIGHT, metres),
        };
        assert!(r.ask(A, far(7.0)).is_err());
        assert!(r.ask(A, far(5.0)).is_ok());
        for request in [spawn(0.0, 10.0), far(0.1), Request::PutAway { thing: u }] {
            assert!(r.ask(NOWHERE, request).is_err());
        }
    }

    #[test]
    fn the_host_is_who_connects_from_the_nodes_own_pc() {
        let host = |a: &str| is_host(a.parse().expect("an address"));
        assert!(host("127.0.0.1") && host("::1") && host("::ffff:127.0.0.1"));
        assert!(!host("192.168.1.2") && !host("::ffff:192.168.1.2") && !host("2001:db8::1"));
    }

    /// Brings what a client knows up to date.
    fn hear(known: &mut BTreeMap<ThingId, Thing>, change: &Change) {
        for m in change.messages() {
            match m {
                ServerControl::Things { things } => known.extend(things.into_iter().map(|t| (t.id, t))),
                ServerControl::ThingsGone { things } => known.retain(|id, _| !things.contains(id)),
                other => panic!("{other:?}"),
            }
        }
    }

    /// Clients that are told now and then what changed, or join now and then, know the whole table each time, and so does who
    /// was refused something. No two things are in one hand or on one part of a body, whatever is asked in
    /// whatever order.
    #[test]
    fn who_hears_the_changes_knows_the_table() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut roll = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let mut r = Room::new();
        let mut known: BTreeMap<_, BTreeMap<_, _>> = [A, B, C, NOWHERE].map(|p| (p, BTreeMap::new())).into();
        let (mut done, mut left, mut dressed) = (0, 0, 0);
        for _ in 0..50_000 {
            let who = PlayerId(1 + roll(4) as u16);
            let thing = ThingId((r.table.next).wrapping_sub(roll(12) as u16));
            let hand = if roll(2) == 0 { LEFT } else { RIGHT };
            let place = place(roll(8) as f32, 10.0);
            let stands = &mut r.stands;
            let mut refused = Change::default();
            let mut tell = roll(5) == 0;
            match roll(400) {
                0 => {
                    left += 1;
                    r.table.leave(who, |p| stands.get(&p).copied());
                    stands.remove(&who);
                    tell = true;
                }
                1 => _ = r.table.ask(A, true, &Request::Clear, |p| stands.get(&p).copied()),
                2 => _ = known.insert(who, r.table.all().things.into_iter().map(|t| (t.id, t)).collect()),
                3..20 => _ = stands.insert(who, stand(roll(8) as f32, 1500)),
                n => {
                    let request = match n % 10 {
                        0 => Request::Spawn { item: 1, place },
                        1 => Request::PutAway { thing },
                        2 | 3 => Request::PutDown { thing, place },
                        9 => Request::Dress {
                            thing,
                            who: PlayerId(1 + roll(4) as u16),
                            part: Part::ALL[roll(3) as usize],
                        },
                        4 => Request::Wear {
                            thing,
                            part: Part::ALL[roll(3) as usize],
                            adjust: ADJUST,
                        },
                        _ => Request::Take {
                            thing,
                            grip: grip(hand, 0.1),
                        },
                    };
                    match r.table.ask(who, false, &request, |p| stands.get(&p).copied()) {
                        Ok(()) => done += 1,
                        Err(truth) => refused = truth,
                    }
                }
            }
            let all = r.table.all().things;
            let knows = |known: &BTreeMap<_, _>| known.values().copied().collect::<Vec<_>>() == all;
            if refused != Change::default() {
                let known = known.get_mut(&who).expect("a client");
                hear(known, &refused);
                assert!(knows(known), "{who:?} after a refusal");
            }
            if tell {
                let news = r.table.news();
                for known in known.values_mut() {
                    hear(known, &news);
                    assert!(knows(known));
                }
            }
            let hands: Vec<_> = (r.table.things.values())
                .filter_map(|t| match t.at {
                    At::Held { hold, waits } => Some([Some(hold), waits]),
                    At::Lying(_) | At::Worn { .. } => None,
                })
                .flatten()
                .flatten()
                .map(|h| (h.by, h.grip.hand == LEFT))
                .collect();
            let mut different = hands.clone();
            different.sort();
            different.dedup();
            assert_eq!(different.len(), hands.len(), "a hand with two things");
            let mut parts: Vec<_> = (all.iter())
                .filter_map(|t| match t.spot {
                    Spot::Worn { by, part, .. } => Some((by, part)),
                    _ => None,
                })
                .collect();
            let worn = parts.len();
            dressed = dressed.max(worn);
            parts.sort();
            parts.dedup();
            assert_eq!(parts.len(), worn, "a part with two things");
            let here = |p| r.stands.contains_key(p);
            assert!(hands.iter().all(|(p, _)| here(p)) && all.iter().all(|t| here(&t.owner)));
            assert!(parts.iter().all(|(p, _)| here(p)));
        }
        assert!(
            done > 5000 && left > 50 && dressed > 2,
            "{done} requests done, {left} left, {dressed} worn"
        );
    }
}
