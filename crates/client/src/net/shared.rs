//! What the node says of the world's scripts (ADR 0298), kept until the scripts take it.

use std::collections::{BTreeMap, BTreeSet};

use civbb_protocol::PlayerId;
use civbb_protocol::script::{Owner, Script, State};

/// The owners and the states a client believes in: the node's own limits, as it is not trusted.
const ENTRIES: usize = 4096;
/// The bytes of all states that wait together: the node's own limit too.
const BYTES: usize = 1 << 20;
/// Calls that wait; more are lost.
const CALLS: usize = 1024;

/// The node's answer to the module this client named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// Whether the instance has that module; if not, the scripts run for this player alone.
    pub shared: bool,
    /// Who owns what nobody took, or [`SOMEBODY`](civbb_protocol::script::SOMEBODY).
    pub master: PlayerId,
}

/// What is new since the last [`Shared::take`], in the order it is to be applied.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct News {
    /// The node has answered on a new connection: `owners` has all that changed meanwhile, and what this client sent before may
    /// not have arrived.
    pub fresh: bool,
    /// Objects and whose they are now; `None` is the master's.
    pub owners: Vec<(u32, Option<PlayerId>)>,
    /// The newest states, one a script.
    pub states: Vec<State>,
    /// Calls, in the order they came.
    pub calls: Vec<(Script, String)>,
}

/// The node's table as this client knows it.
#[derive(Debug, Default)]
pub struct Shared {
    answer: Option<Answer>,
    fresh: bool,
    owners: BTreeMap<u32, PlayerId>,
    /// Objects whose owner the scripts have not been told.
    changed: BTreeSet<u32>,
    states: BTreeMap<Script, Vec<u8>>,
    bytes: usize,
    calls: Vec<(Script, String)>,
    /// Objects this client gave away that the node has not spoken of since: to whom, and whom the table named before
    /// (`None`: nobody, so the master's).
    unheard: BTreeMap<u32, (PlayerId, Option<PlayerId>)>,
}

impl Shared {
    /// The node's answer; `None` until it comes. After a lost connection the last one holds until the next join.
    pub fn answer(&self) -> Option<Answer> {
        self.answer
    }

    /// Whose the object is, the master's if nobody took it; [`SOMEBODY`](civbb_protocol::script::SOMEBODY) is a player this one isn't told of.
    pub fn owner(&self, object: u32) -> Option<PlayerId> {
        self.owners
            .get(&object)
            .copied()
            .or(self.answer.map(|answer| answer.master))
    }

    /// This client's scripts gave the object to `player`: so it is until the node says otherwise.
    pub fn own(&mut self, object: u32, player: PlayerId) {
        let before = self.owners.get(&object).copied();
        if self.put(object, player) {
            let unheard = self.unheard.entry(object).or_insert((player, before));
            unheard.0 = player;
        }
        self.changed.remove(&object);
    }

    /// Takes the objects this client gave away and the node, joined anew, knows nothing of: the line may have died
    /// under them. Not those it names the player given, or somebody newer.
    pub(crate) fn unheard(&mut self) -> Vec<Owner> {
        let owners = &self.owners;
        (std::mem::take(&mut self.unheard).into_iter())
            .filter(|&(object, (player, before))| {
                let named = owners.get(&object).copied();
                named.is_none() || (named == before && named != Some(player))
            })
            .map(|(object, (player, _))| Owner { object, player })
            .collect()
    }

    /// The players are numbered anew: who was given what says nothing any more.
    pub(crate) fn renumbered(&mut self) {
        self.unheard.clear();
    }

    /// Whether the node has answered on a new connection and [`Shared::take`] has not said so yet.
    pub fn fresh(&self) -> bool {
        self.fresh
    }

    /// What is new. Nothing while the node hasn't answered, so that nobody takes half of its table for all.
    pub fn take(&mut self) -> News {
        if self.answer.is_none() {
            return News::default();
        }
        self.bytes = 0;
        News {
            fresh: std::mem::take(&mut self.fresh),
            owners: (std::mem::take(&mut self.changed).into_iter())
                .map(|object| (object, self.owners.get(&object).copied()))
                .collect(),
            states: (std::mem::take(&mut self.states).into_iter())
                .map(|(of, bytes)| State { of, bytes })
                .collect(),
            calls: std::mem::take(&mut self.calls),
        }
    }

    /// Joined on a new connection: the node tells everything anew.
    pub(crate) fn join(&mut self) {
        let mut changed = std::mem::take(&mut self.changed);
        changed.extend(self.owners.keys());
        *self = Shared {
            changed,
            unheard: std::mem::take(&mut self.unheard),
            ..Shared::default()
        };
    }

    pub(crate) fn world(&mut self, now: Answer) {
        match self.answer.replace(now) {
            None => self.fresh = true,
            // A master ends by leaving the world: what it was named as the owner of goes to the next. Of a master who is
            // somebody that may be too much; the node says so again when this client writes to such an object.
            Some(before) if before.master != now.master => self.leave(before.master),
            Some(_) => {}
        }
    }

    pub(super) fn owned(&mut self, owners: Vec<Owner>) {
        for Owner { object, player } in owners {
            // Before the answer to a join it is the new table, which `unheard` is compared against.
            if self.answer.is_some() {
                self.unheard.remove(&object);
            }
            if self.put(object, player) {
                self.changed.insert(object);
            }
        }
    }

    pub(super) fn stated(&mut self, states: Vec<State>) {
        for State { of, bytes } in states {
            let before = self.states.get(&of).map(Vec::len);
            let all = self.bytes - before.unwrap_or(0) + bytes.len();
            if all <= BYTES && (before.is_some() || self.states.len() < ENTRIES) {
                self.bytes = all;
                self.states.insert(of, bytes);
            }
        }
    }

    pub(super) fn called(&mut self, of: Script, name: String) {
        if self.calls.len() < CALLS {
            self.calls.push((of, name));
        }
    }

    /// The player has left: what it owned is the master's.
    pub(super) fn leave(&mut self, player: PlayerId) {
        let gone = self.owners.iter().filter(|&(_, &owner)| owner == player);
        self.changed.extend(gone.map(|(&object, _)| object));
        self.owners.retain(|_, owner| *owner != player);
    }

    fn put(&mut self, object: u32, player: PlayerId) -> bool {
        let room = self.owners.contains_key(&object) || self.owners.len() < ENTRIES;
        if room {
            self.owners.insert(object, player);
        }
        room
    }
}

#[cfg(test)]
mod tests {
    use civbb_protocol::script::SOMEBODY;

    use super::*;

    const ANN: PlayerId = PlayerId(1);
    const BEN: PlayerId = PlayerId(2);

    fn answer(master: PlayerId) -> Answer {
        Answer { shared: true, master }
    }

    fn owner(object: u32, player: PlayerId) -> Owner {
        Owner { object, player }
    }

    fn state(object: u32, bytes: Vec<u8>) -> State {
        let of = Script { object, script: 0 };
        State { of, bytes }
    }

    #[test]
    fn nothing_is_told_before_the_answer_and_all_with_it() {
        let mut shared = Shared::default();
        shared.join();
        shared.owned(vec![owner(3, BEN)]);
        assert_eq!((shared.take(), shared.owner(4)), (News::default(), None));
        shared.world(answer(ANN));
        shared.stated(vec![state(3, vec![1]), state(3, vec![2])]);
        shared.called(Script { object: 3, script: 0 }, "Ding".into());
        let news = News {
            fresh: true,
            owners: vec![(3, Some(BEN))],
            states: vec![state(3, vec![2])],
            calls: vec![(Script { object: 3, script: 0 }, "Ding".into())],
        };
        assert_eq!(shared.take(), news);
        assert_eq!(shared.take(), News::default());
        assert_eq!((shared.owner(3), shared.owner(4)), (Some(BEN), Some(ANN)));
    }

    #[test]
    fn what_nobody_owns_after_a_new_join_is_the_masters() {
        let mut shared = Shared::default();
        shared.world(answer(ANN));
        shared.owned(vec![owner(3, BEN), owner(4, BEN)]);
        shared.take();
        shared.join();
        shared.owned(vec![owner(4, ANN)]);
        shared.world(answer(BEN));
        assert_eq!(shared.take().owners, [(3, None), (4, Some(ANN))]);
        assert_eq!(shared.owner(3), Some(BEN));
    }

    #[test]
    fn who_leaves_and_a_master_who_is_none_any_more_own_nothing() {
        let mut shared = Shared::default();
        shared.world(answer(ANN));
        shared.owned(vec![owner(3, BEN), owner(4, ANN), owner(5, SOMEBODY)]);
        shared.take();
        shared.leave(BEN);
        assert_eq!(shared.take().owners, [(3, None)]);
        shared.world(answer(SOMEBODY));
        assert_eq!(shared.take().owners, [(4, None)]);
        assert_eq!(shared.owner(4), Some(SOMEBODY));
        shared.world(answer(BEN));
        assert_eq!(shared.take().owners, [(5, None)]);
        assert_eq!((shared.owner(4), shared.owner(5)), (Some(BEN), Some(BEN)));
    }

    #[test]
    fn ones_own_word_holds_until_the_nodes_next() {
        let mut shared = Shared::default();
        shared.world(answer(ANN));
        shared.owned(vec![owner(3, ANN)]);
        shared.own(3, BEN);
        assert_eq!((shared.take().owners, shared.owner(3)), (vec![], Some(BEN)));
        shared.owned(vec![owner(3, ANN)]);
        assert_eq!(shared.take().owners, [(3, Some(ANN))]);
    }

    #[test]
    fn an_owner_the_node_never_answered_is_told_again() {
        // What the node names for the object after the join, and whether the owner is given out again.
        for (named, again) in [
            (None, true),
            (Some(ANN), true),
            (Some(BEN), false),
            (Some(SOMEBODY), false),
        ] {
            let mut shared = Shared::default();
            shared.world(answer(ANN));
            shared.owned(vec![owner(3, ANN)]);
            shared.own(3, BEN);
            shared.join();
            shared.owned(named.map(|player| owner(3, player)).into_iter().collect());
            shared.world(answer(ANN));
            let lost = if again { vec![owner(3, BEN)] } else { vec![] };
            assert_eq!(shared.unheard(), lost, "{named:?}");
            assert_eq!(shared.unheard(), []);
        }
        for renumbered in [false, true] {
            let mut shared = Shared::default();
            shared.world(answer(ANN));
            shared.own(3, BEN);
            // Answered before the line was lost.
            if renumbered {
                shared.renumbered();
            } else {
                shared.owned(vec![owner(3, BEN)]);
            }
            shared.join();
            shared.world(answer(ANN));
            assert_eq!(shared.unheard(), [], "renumbered: {renumbered}");
        }
    }

    #[test]
    fn a_node_that_never_ends_fills_only_so_much() {
        let mut shared = Shared::default();
        shared.world(answer(ANN));
        for object in 0..5000 {
            shared.owned(vec![owner(object, BEN)]);
            shared.stated(vec![state(object, vec![0; 1000])]);
            shared.called(Script { object, script: 0 }, "Ding".into());
        }
        // A script that has a state still gets its next one, if it fits.
        shared.stated(vec![state(0, vec![7])]);
        let news = shared.take();
        assert_eq!((news.owners.len(), news.calls.len()), (ENTRIES, CALLS));
        assert_eq!((news.states.len(), &news.states[0]), (BYTES / 1000, &state(0, vec![7])));
        // What was taken makes room.
        shared.stated(vec![state(1, vec![0; 8192])]);
        assert_eq!(shared.take().states.len(), 1);
    }
}
