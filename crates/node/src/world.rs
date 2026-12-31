//! What players share of their world's scripts in one instance (ADR 0298): who owns which object, each script's newest
//! state, and what each player has yet to be told. No network and no clock.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Unbounded};

use civbb_protocol::PlayerId;
use civbb_protocol::script::{Owner, SOMEBODY, Script, State, To, UNSHARED_MODULE};

/// Objects whose owner the table keeps at most.
pub const MAX_OBJECTS: usize = 4096;
/// Scripts whose state the table keeps at most.
pub const MAX_SCRIPTS: usize = 4096;
/// Bytes of all states together at most.
pub const MAX_BYTES: usize = 1 << 20;

/// What a player has yet to be told, as it is when taken. Players are named here whoever they are; who the receiver is
/// apart from is the caller's to hide.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct News {
    /// Objects and whose they are.
    pub owners: Vec<Owner>,
    /// Who the master is, if that is news.
    pub master: Option<PlayerId>,
    /// Scripts and their states.
    pub states: Vec<State>,
}

/// One who shares the world.
struct Member {
    player: PlayerId,
    /// Whether its connection has said `World`: a seat that came back gets and says nothing until it does.
    asked: bool,
    /// Objects whose owner it has yet to be told.
    owners: BTreeSet<u32>,
    /// Scripts whose state it has yet to be told.
    states: BTreeSet<Script>,
    /// Scripts whose state it was told since its last accepted one of them.
    told: BTreeSet<Script>,
    /// Those of `states` that only give its own word back to it.
    echoes: BTreeSet<Script>,
    /// Whether it has yet to be told the master.
    master: bool,
    /// The last script whose state it was given: the next one is after it, so that none waits for ever.
    cursor: Option<Script>,
    /// Bytes of states it was given ahead of calls since the last [`World::take`] of states.
    early: usize,
}

impl Member {
    fn has_news(&self) -> bool {
        // What went ahead counts as news until a `take` has ended it, which nothing else might call.
        self.master || !self.owners.is_empty() || !self.states.is_empty() || self.early > 0
    }

    /// It is told the state of `of` now: that is news no more.
    fn given(&mut self, of: Script) {
        if !self.echoes.remove(&of) {
            self.told.insert(of);
        }
        self.states.remove(&of);
    }
}

/// The table of one instance.
#[derive(Default)]
pub struct World {
    /// Who runs a script module without sharing the world: no member.
    alone: BTreeSet<PlayerId>,
    /// The hash of the script module, while somebody shares it.
    module: Option<[u8; 32]>,
    /// In the order they came: the first is the master.
    members: Vec<Member>,
    /// Objects that somebody took or was given; all others are the master's.
    owners: BTreeMap<u32, PlayerId>,
    states: BTreeMap<Script, Vec<u8>>,
    /// Bytes of `states` together.
    used: usize,
}

impl World {
    /// Whether a player here runs a script module.
    pub fn runs(&self) -> bool {
        self.module.is_some() || !self.alone.is_empty()
    }

    /// `player` has the script module `module` and says so: whether it shares the world. If it does, everything is news
    /// for it. Who was in with another module leaves first. [`UNSHARED_MODULE`] shares nothing with anybody.
    pub fn enter(&mut self, player: PlayerId, module: [u8; 32]) -> bool {
        if self.module != Some(module) {
            self.leave(player);
        }
        if module == UNSHARED_MODULE || *self.module.get_or_insert(module) != module {
            self.alone.insert(player);
            return false;
        }
        self.alone.remove(&player);
        let at = self.at(player).unwrap_or_else(|| {
            self.members.push(Member {
                player,
                asked: false,
                owners: BTreeSet::new(),
                states: BTreeSet::new(),
                told: BTreeSet::new(),
                echoes: BTreeSet::new(),
                master: false,
                cursor: None,
                early: 0,
            });
            self.members.len() - 1
        });
        let m = &mut self.members[at];
        m.asked = true;
        m.owners = self.owners.keys().copied().collect();
        m.states = self.states.keys().copied().collect();
        m.told.clear();
        m.echoes.clear();
        m.master = true;
        true
    }

    /// `player` shares the world no more: what it owned is the master's, who may be another now.
    pub fn leave(&mut self, player: PlayerId) {
        self.alone.remove(&player);
        let Some(at) = self.at(player) else {
            return;
        };
        self.members.remove(at);
        if self.members.is_empty() {
            let alone = std::mem::take(&mut self.alone);
            *self = World {
                alone,
                ..World::default()
            };
            return;
        }
        let mut freed = Vec::new();
        self.owners.retain(|&object, &mut owner| {
            if owner == player {
                freed.push(object);
            }
            owner != player
        });
        for m in self.members.iter_mut().filter(|m| m.asked) {
            m.owners.extend(&freed);
            m.master |= at == 0;
        }
    }

    /// `player`'s seat has another connection now: it keeps its place, and nothing goes either way until it enters again.
    pub fn forget(&mut self, player: PlayerId) {
        if let Some(at) = self.at(player) {
            let m = &mut self.members[at];
            m.asked = false;
            m.owners.clear();
            m.states.clear();
            m.told.clear();
            m.echoes.clear();
            m.master = false;
            m.early = 0;
        }
    }

    /// `from` says that an object is a player's from now on. Where that can't be, `from` is told whose it is.
    pub fn own(&mut self, from: PlayerId, Owner { object, player }: Owner) {
        if !self.speaks(from) {
            return;
        }
        let room = self.owners.len() < MAX_OBJECTS || self.owners.contains_key(&object);
        let done = room && self.at(player).is_some();
        if done {
            self.owners.insert(object, player);
        }
        for m in (self.members.iter_mut()).filter(|m| m.asked && (done || m.player == from)) {
            m.owners.insert(object);
        }
    }

    /// `from` says how a script is. From the object's owner it is kept and news for the others, if there is room; anybody
    /// else is told the owner and the state there is.
    pub fn state(&mut self, from: PlayerId, State { of, bytes }: State) {
        if !self.speaks(from) {
            return;
        }
        if from != self.owner(of.object) {
            let kept = self.states.contains_key(&of);
            for m in self.members.iter_mut().filter(|m| m.player == from) {
                m.owners.insert(of.object);
                if kept {
                    m.states.insert(of);
                }
            }
            return;
        }
        let old = self.states.get(&of);
        if old == Some(&bytes) || (old.is_none() && self.states.len() >= MAX_SCRIPTS) {
            return;
        }
        let used = self.used - old.map_or(0, Vec::len) + bytes.len();
        if used > MAX_BYTES {
            return;
        }
        self.used = used;
        self.states.insert(of, bytes);
        for m in self.members.iter_mut().filter(|m| m.asked) {
            if m.player != from {
                if m.echoes.remove(&of) {
                    // Its own, told it no longer, counts as told: it may still write over another's.
                    m.told.insert(of);
                }
                m.states.insert(of);
            } else if m.told.remove(&of) || m.echoes.contains(&of) {
                // It may have taken the one it was told for the newest: its own comes back to it.
                m.echoes.insert(of);
                m.states.insert(of);
            } else {
                // Its word is the newer one.
                m.states.remove(&of);
            }
        }
    }

    /// Who is to get `from`'s call of a method of `of`.
    pub fn calls(&self, from: PlayerId, of: Script, to: To) -> Vec<PlayerId> {
        if !self.speaks(from) {
            return Vec::new();
        }
        let owner = self.owner(of.object);
        let meant = |m: &&Member| match to {
            To::Others => m.player != from,
            To::Owner => m.player == owner,
        };
        (self.members.iter())
            .filter(|m| m.asked)
            .filter(meant)
            .map(|m| m.player)
            .collect()
    }

    /// What `player` is to be told before a call of `of`, so that the method runs with what its sender had: the owner of
    /// its object and its state, if those are news. States that go this way are up to `bytes` of [`State::cost`] until the
    /// next [`World::take`] of states, at least one unless `bytes` is 0, which gives nothing at all.
    pub fn ahead(&mut self, player: PlayerId, of: Script, bytes: usize) -> News {
        let Some(at) = self.at(player).filter(|&at| self.members[at].asked && bytes > 0) else {
            return News::default();
        };
        let owner = self.owner(of.object);
        let m = &mut self.members[at];
        let mut news = News::default();
        if m.owners.remove(&of.object) {
            news.owners.push(Owner {
                object: of.object,
                player: owner,
            });
        }
        if m.states.contains(&of)
            && let Some(state) = kept(&self.states, of)
            && (m.early == 0 || m.early + state.cost() <= bytes)
        {
            m.early += state.cost();
            m.given(of);
            news.states.push(state);
        }
        news
    }

    /// How `a` may name `b` has changed: what `b` owns, and the master if that is `b`, is news for `a`.
    pub fn named(&mut self, a: PlayerId, b: PlayerId) {
        let master = self.members.first().is_some_and(|m| m.player == b);
        let owned = self.owners.iter().filter(|&(_, &owner)| owner == b);
        let owned: Vec<u32> = owned.map(|(&object, _)| object).collect();
        for m in self.members.iter_mut().filter(|m| m.player == a && m.asked) {
            m.owners.extend(&owned);
            m.master |= master;
        }
    }

    /// Whether anybody has yet to be told something.
    pub fn has_news(&self) -> bool {
        self.members.iter().any(|m| m.asked && m.has_news())
    }

    /// Takes what `player` is to be told: all owners, the master, and states up to `bytes` of [`State::cost`], at least
    /// one unless `bytes` is 0. The rest stays news. What went [`World::ahead`] counts against `bytes`.
    pub fn take(&mut self, player: PlayerId, bytes: usize) -> News {
        let Some(at) = self.at(player).filter(|&at| self.members[at].asked) else {
            return News::default();
        };
        let master = self.members.first().map_or(SOMEBODY, |m| m.player);
        let m = &mut self.members[at];
        let owners = std::mem::take(&mut m.owners).into_iter().map(|object| Owner {
            object,
            player: self.owners.get(&object).copied().unwrap_or(master),
        });
        let mut news = News {
            owners: owners.collect(),
            master: std::mem::take(&mut m.master).then_some(master),
            states: Vec::new(),
        };
        if bytes == 0 {
            return news;
        }
        let mut left = bytes.saturating_sub(std::mem::take(&mut m.early));
        loop {
            let after = m.cursor.and_then(|c| m.states.range((Excluded(c), Unbounded)).next());
            let Some(&of) = after.or_else(|| m.states.first()) else {
                break;
            };
            if let Some(state) = kept(&self.states, of) {
                if state.cost() > left && !news.states.is_empty() {
                    break;
                }
                left = left.saturating_sub(state.cost());
                news.states.push(state);
                m.given(of);
            } else {
                m.states.remove(&of);
            }
            m.cursor = Some(of);
        }
        news
    }

    fn at(&self, player: PlayerId) -> Option<usize> {
        self.members.iter().position(|m| m.player == player)
    }

    /// Whether what `from` asks for counts.
    fn speaks(&self, from: PlayerId) -> bool {
        self.at(from).is_some_and(|at| self.members[at].asked)
    }

    /// Whose an object is.
    fn owner(&self, object: u32) -> PlayerId {
        let master = || self.members.first().map_or(SOMEBODY, |m| m.player);
        self.owners.get(&object).copied().unwrap_or_else(master)
    }
}

/// The state of `of` as it is kept in `states`.
fn kept(states: &BTreeMap<Script, Vec<u8>>, of: Script) -> Option<State> {
    let bytes = states.get(&of)?.clone();
    Some(State { of, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: PlayerId = PlayerId(1);
    const B: PlayerId = PlayerId(2);
    const C: PlayerId = PlayerId(3);
    const M: [u8; 32] = [7; 32];
    const OTHER: [u8; 32] = [8; 32];

    /// A table that `players` share, all told.
    fn table(players: &[PlayerId]) -> World {
        let mut w = World::default();
        for &p in players {
            assert!(w.enter(p, M));
        }
        for &p in players {
            w.take(p, usize::MAX);
        }
        w
    }

    fn script(object: u32) -> Script {
        Script { object, script: 0 }
    }

    #[test]
    fn who_shares_nothing_runs_scripts_and_takes_no_part_in_the_module() {
        let mut w = World::default();
        assert!(!w.enter(B, UNSHARED_MODULE));
        assert!(w.runs());
        assert!(w.enter(A, M));
        assert_eq!(w.take(A, 0).master, Some(A));
        w.forget(B);
        w.leave(A);
        assert!(w.runs());
        assert!(w.enter(A, M));
        w.leave(B);
        assert!(w.runs());
        w.leave(A);
        assert!(!w.runs());
    }

    #[test]
    fn who_is_refused_runs_scripts_too() {
        let mut w = World::default();
        assert!(w.enter(A, M));
        assert!(!w.enter(B, OTHER));
        w.leave(A);
        assert!(w.runs());
        w.leave(B);
        assert!(!w.runs());

        assert!(w.enter(A, M));
        assert!(!w.enter(B, OTHER));
        assert!(w.enter(B, M));
        w.leave(A);
        w.leave(B);
        assert!(!w.runs());
    }

    #[test]
    fn scripts_run_from_the_first_who_says_so_until_the_last_has_left() {
        let mut w = World::default();
        assert!(!w.runs());
        assert!(w.enter(A, M));
        w.forget(A);
        assert!(w.runs());
        w.leave(A);
        assert!(!w.runs());
    }

    #[test]
    fn ones_own_state_comes_back_once_after_another_was_told() {
        let mut w = table(&[A, B]);
        w.state(A, state(3, &[1]));
        assert_eq!(w.take(B, usize::MAX).states, [state(3, &[1])]);
        // B took the object and wrote before it heard that.
        w.own(B, Owner { object: 3, player: B });
        w.state(B, state(3, &[2]));
        w.state(B, state(3, &[3]));
        assert_eq!(w.take(B, usize::MAX).states, [state(3, &[3])]);
        w.state(B, state(3, &[4]));
        assert_eq!(w.take(B, usize::MAX).states, []);
    }

    #[test]
    fn what_was_to_come_back_counts_as_told_when_anothers_replaces_it() {
        let mut w = table(&[A, B]);
        w.state(A, state(3, &[1]));
        assert_eq!(w.take(B, usize::MAX).states, [state(3, &[1])]);
        for (player, byte) in [(B, 2), (A, 3), (B, 4)] {
            w.own(player, owner(3, player));
            w.state(player, state(3, &[byte]));
        }
        assert_eq!(w.take(B, usize::MAX).states, [state(3, &[4])]);
    }

    #[test]
    fn a_call_takes_its_owner_and_state_along() {
        let mut w = table(&[A, B, C]);
        w.own(B, owner(1, B));
        w.state(B, state(1, b"one"));
        w.state(A, state(2, b"two"));
        w.own(B, owner(2, B));
        w.state(B, state(2, b"new"));
        let told = w.ahead(A, script(1), usize::MAX);
        assert_eq!((told.owners, told.states), (vec![owner(1, B)], vec![state(1, b"one")]));
        assert_eq!(w.ahead(A, script(1), usize::MAX), News::default());
        let told = w.take(A, usize::MAX);
        assert_eq!((told.owners, told.states), (vec![owner(2, B)], vec![state(2, b"new")]));
        let told = w.take(C, usize::MAX);
        assert_eq!(told.owners, [owner(1, B), owner(2, B)]);
        assert_eq!(told.states, [state(1, b"one"), state(2, b"new")]);
    }

    #[test]
    fn a_state_given_ahead_counts_as_told() {
        let mut w = table(&[A, B]);
        w.state(A, state(3, &[1]));
        assert_eq!(w.ahead(B, script(3), usize::MAX).states, [state(3, &[1])]);
        w.own(B, owner(3, B));
        w.state(B, state(3, &[2]));
        w.state(B, state(3, &[3]));
        assert_eq!(w.take(B, usize::MAX).states, [state(3, &[3])]);
        w.state(B, state(3, &[4]));
        assert_eq!(w.take(B, usize::MAX).states, []);
    }

    #[test]
    fn what_goes_ahead_has_a_limit_that_ends_with_the_next_take() {
        let mut w = table(&[A, B]);
        let room = state(1, b"1").cost() + 1;
        w.state(A, state(1, b"1"));
        w.state(A, state(2, b"2"));
        assert_eq!(w.ahead(B, script(1), 0), News::default());
        assert_eq!(w.ahead(B, script(1), room).states, [state(1, b"1")]);
        assert_eq!(w.ahead(B, script(2), room).states, []);
        assert_eq!(w.take(B, usize::MAX).states, [state(2, b"2")]);
        w.state(A, state(1, b"3"));
        assert_eq!(w.ahead(B, script(1), room).states, [state(1, b"3")]);
        // All is told, and still a `take` is due.
        assert!(w.has_news());
        assert_eq!(w.take(B, room), News::default());
        assert!(!w.has_news());
        w.state(A, state(2, b"4"));
        assert_eq!(w.ahead(B, script(2), room).states, [state(2, b"4")]);
    }

    fn state(object: u32, bytes: &[u8]) -> State {
        State {
            of: script(object),
            bytes: bytes.to_vec(),
        }
    }

    fn owner(object: u32, player: PlayerId) -> Owner {
        Owner { object, player }
    }

    #[test]
    fn the_first_decides_the_module_until_all_have_left() {
        let mut w = table(&[A]);
        assert!(!w.enter(B, OTHER));
        assert_eq!(w.take(B, usize::MAX), News::default());
        w.state(A, state(1, b"x"));
        w.own(A, owner(2, A));
        w.leave(A);
        assert!(w.enter(B, OTHER));
        assert_eq!(
            w.take(B, usize::MAX),
            News {
                master: Some(B),
                ..News::default()
            }
        );
    }

    #[test]
    fn the_longest_there_is_master() {
        let mut w = table(&[A, B, C]);
        w.leave(B);
        assert!(!w.has_news());
        assert!(w.enter(A, M));
        assert_eq!(w.take(A, 0).master, Some(A));
        w.leave(A);
        assert_eq!(w.take(C, 0).master, Some(C));
    }

    #[test]
    fn who_changes_the_module_leaves_all_to_the_master() {
        let mut w = table(&[A, B, C]);
        w.own(A, owner(5, B));
        w.take(A, 0);
        w.take(C, 0);
        assert!(!w.enter(B, OTHER));
        assert_eq!(w.take(A, 0).owners, [owner(5, A)]);
        assert_eq!(w.take(C, 0).owners, [owner(5, A)]);
    }

    #[test]
    fn only_the_owner_writes() {
        let mut w = table(&[A, B, C]);
        w.state(B, state(1, b"no"));
        let told = w.take(B, usize::MAX);
        assert_eq!((told.owners, told.states), (vec![owner(1, A)], vec![]));
        assert!(!w.has_news());
        w.state(A, state(1, b"yes"));
        w.take(B, usize::MAX);
        w.take(C, usize::MAX);
        w.state(B, state(1, b"no"));
        let told = w.take(B, usize::MAX);
        assert_eq!((told.owners, told.states), (vec![owner(1, A)], vec![state(1, b"yes")]));
        assert!(!w.has_news());
        w.own(C, owner(1, B));
        w.state(B, state(1, b"now"));
        assert_eq!(w.take(A, usize::MAX).states, [state(1, b"now")]);
        // Who doesn't share the world changes nothing.
        w.take(B, usize::MAX);
        w.take(C, usize::MAX);
        w.own(PlayerId(9), owner(1, A));
        w.state(PlayerId(9), state(1, b"?"));
        assert!(w.calls(PlayerId(9), script(1), To::Others).is_empty());
        assert!(!w.has_news());
    }

    #[test]
    fn what_changed_is_told_once_as_it_is_by_then() {
        let mut w = table(&[A, B]);
        w.state(A, state(1, b"1"));
        w.state(A, state(1, b"2"));
        w.own(A, owner(3, B));
        w.own(B, owner(3, A));
        let told = w.take(B, usize::MAX);
        assert_eq!((told.owners, told.states), (vec![owner(3, A)], vec![state(1, b"2")]));
        assert_eq!(w.take(B, usize::MAX), News::default());
        // The same bytes again are nothing, and its own are never told to it.
        w.state(A, state(1, b"2"));
        assert_eq!(w.take(B, usize::MAX), News::default());
        assert_eq!(w.take(A, usize::MAX).states, []);
        // Who is not to be had owns nothing: only who asked is told.
        w.own(A, owner(4, C));
        assert_eq!(w.take(A, 0).owners, [owner(4, A)]);
        assert_eq!(w.take(B, 0), News::default());
    }

    #[test]
    fn an_owner_who_leaves_leaves_all_to_the_master() {
        let mut w = table(&[A, B, C]);
        w.own(A, owner(1, B));
        w.own(A, owner(2, C));
        w.take(A, 0);
        w.take(C, 0);
        w.leave(B);
        assert_eq!(w.take(A, 0).owners, [owner(1, A)]);
        assert_eq!(w.take(C, 0).owners, [owner(1, A)]);
        assert_eq!(w.calls(C, script(1), To::Owner), [A]);
        assert_eq!(w.calls(C, script(2), To::Owner), [C]);
        assert_eq!(w.calls(C, script(2), To::Others), [A]);
    }

    #[test]
    fn what_a_player_owns_is_named_anew() {
        let mut w = table(&[A, B]);
        w.own(A, owner(1, A));
        w.own(A, owner(2, B));
        w.take(B, 0);
        w.named(B, A);
        let told = w.take(B, 0);
        assert_eq!((told.master, told.owners), (Some(A), vec![owner(1, A)]));
        w.named(A, B);
        w.take(A, 0);
        assert!(!w.has_news());
    }

    #[test]
    fn who_came_back_gets_nothing_until_it_says_world() {
        let mut w = table(&[A, B]);
        w.own(A, owner(1, A));
        w.forget(A);
        w.take(B, 0);
        w.own(B, owner(2, B));
        w.take(B, 0);
        assert!(!w.has_news());
        assert_eq!(w.take(A, usize::MAX), News::default());
        assert!(w.calls(B, script(1), To::Owner).is_empty());
        assert!(w.calls(B, script(1), To::Others).is_empty());
        w.own(A, owner(1, B));
        assert!(!w.has_news());
        assert!(w.enter(A, M));
        let told = w.take(A, 0);
        assert_eq!((told.master, told.owners), (Some(A), vec![owner(1, A), owner(2, B)]));
    }

    #[test]
    fn the_limits_hold() {
        let mut w = table(&[A, B]);
        for object in 0..=MAX_OBJECTS as u32 {
            w.own(A, owner(object, A));
        }
        assert_eq!(w.owners.len(), MAX_OBJECTS);
        w.own(A, owner(0, B));
        assert_eq!(w.owners[&0], B);
        for object in 0..=MAX_SCRIPTS as u32 {
            w.state(w.owner(object), state(object, b"a"));
        }
        assert_eq!(w.states.len(), MAX_SCRIPTS);

        let mut w = table(&[A]);
        let whole = [0; 8192];
        let fit = (MAX_BYTES / whole.len()) as u32;
        for object in 0..=fit {
            w.state(A, state(object, &whole));
        }
        assert_eq!((w.states.len() as u32, w.used), (fit, MAX_BYTES));
        // A state that replaces one frees its bytes.
        w.state(A, state(0, &whole[..8000]));
        w.state(A, state(fit, &whole[..192]));
        assert_eq!(w.used, MAX_BYTES);
        w.state(A, state(0, &whole));
        assert_eq!(w.states[&script(0)].len(), 8000);

        let mut w = table(&[A]);
        for object in 0..MAX_SCRIPTS as u32 {
            w.state(A, state(object, b"a"));
        }
        w.state(A, state(0, b"ab"));
        assert_eq!(w.states[&script(0)], b"ab");
    }

    #[test]
    fn a_hot_script_does_not_starve_the_others() {
        let mut w = table(&[A, B]);
        for object in 0..4 {
            w.state(A, state(object, b"first"));
        }
        let mut came = BTreeSet::new();
        for round in 0u8..4 {
            w.state(A, state(0, &[round]));
            let states = w.take(B, 1).states;
            assert_eq!(states.len(), 1);
            came.insert(states[0].of);
        }
        assert_eq!(came.len(), 4);
        // Two fit.
        w.state(A, state(1, b"more"));
        w.state(A, state(2, b"more"));
        assert_eq!(w.take(B, 2 * state(0, b"more").cost()).states.len(), 2);
    }
}
