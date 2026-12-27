//! Who may put things on whom in one instance (ADR 0244): one asks, the other allows or refuses and can withdraw at any time. No
//! network and no clock.

use std::collections::BTreeMap;

use civbb_protocol::{PlayerId, ServerControl};

/// Where one player stands with being let to dress another.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Leave {
    Asks,
    /// Refused or withdrawn: not asked again for as long as both stay.
    Refused,
    May,
}

/// What players let each other do, by who dresses and who wears.
#[derive(Default)]
pub struct Leaves(BTreeMap<(PlayerId, PlayerId), Leave>);

impl Leaves {
    /// `dresser` asks `wearer`; whether that changed anything, which only a first question does.
    pub fn ask(&mut self, dresser: PlayerId, wearer: PlayerId) -> bool {
        let new = !self.0.contains_key(&(dresser, wearer));
        if new {
            self.0.insert((dresser, wearer), Leave::Asks);
        }
        new
    }

    /// `wearer` lets `dresser` or not, asked or not; whether that changed anything.
    pub fn let_(&mut self, dresser: PlayerId, wearer: PlayerId, may: bool) -> bool {
        let leave = if may { Leave::May } else { Leave::Refused };
        self.0.insert((dresser, wearer), leave) != Some(leave)
    }

    /// Whether `dresser` may put things on `wearer`.
    pub fn may(&self, dresser: PlayerId, wearer: PlayerId) -> bool {
        self.0.get(&(dresser, wearer)) == Some(&Leave::May)
    }

    /// `player` is gone for good.
    pub fn leave(&mut self, player: PlayerId) {
        self.0.retain(|&(a, b), _| a != player && b != player);
    }

    /// `a` and `b` are apart from now on: what they let each other do ends.
    pub fn part(&mut self, a: PlayerId, b: PlayerId) {
        self.0.remove(&(a, b));
        self.0.remove(&(b, a));
    }

    /// All there is between `me` and `who`, as `me` is told it.
    pub fn state(&self, me: PlayerId, who: PlayerId) -> ServerControl {
        ServerControl::Dressing {
            who,
            asks: self.0.get(&(who, me)) == Some(&Leave::Asks),
            lets: self.may(me, who),
            may: self.may(who, me),
        }
    }

    /// [`Leaves::state`], `None` if there is nothing to say: for who joins.
    pub fn between(&self, me: PlayerId, who: PlayerId) -> Option<ServerControl> {
        let state = self.state(me, who);
        let nothing = ServerControl::Dressing {
            who,
            asks: false,
            lets: false,
            may: false,
        };
        (state != nothing).then_some(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: PlayerId = PlayerId(1);
    const B: PlayerId = PlayerId(2);
    const C: PlayerId = PlayerId(3);

    fn told(who: PlayerId, asks: bool, lets: bool, may: bool) -> Option<ServerControl> {
        Some(ServerControl::Dressing { who, asks, lets, may })
    }

    #[test]
    fn a_question_counts_once_and_never_again_after_a_refusal() {
        let mut leaves = Leaves::default();
        assert!(leaves.ask(A, B));
        assert!(!leaves.ask(A, B));
        assert_eq!(leaves.between(B, A), told(A, true, false, false));
        assert_eq!(leaves.between(A, B), None, "one's own question is not news");
        assert!(leaves.let_(A, B, false));
        assert!(!leaves.ask(A, B) && !leaves.may(A, B));
        assert_eq!((leaves.between(A, B), leaves.between(B, A)), (None, None));
        // The other way round is another question.
        assert!(leaves.ask(B, A));
    }

    #[test]
    fn the_wearer_allows_without_a_question_and_withdraws() {
        let mut leaves = Leaves::default();
        assert!(leaves.let_(A, B, true));
        assert!(!leaves.let_(A, B, true));
        assert!(leaves.may(A, B) && !leaves.may(B, A));
        assert_eq!(leaves.between(A, B), told(B, false, true, false));
        assert_eq!(leaves.between(B, A), told(A, false, false, true));
        assert!(leaves.let_(A, B, false));
        assert!(!leaves.may(A, B) && !leaves.ask(A, B));
        assert!(leaves.let_(A, B, true), "it may change its mind");
    }

    #[test]
    fn leaving_ends_it_both_ways_and_frees_nothing_else() {
        let mut leaves = Leaves::default();
        for (a, b) in [(A, B), (B, A), (A, C)] {
            leaves.let_(a, b, true);
        }
        leaves.let_(C, A, false);
        leaves.leave(B);
        assert!(!leaves.may(A, B) && !leaves.may(B, A));
        assert!(leaves.may(A, C) && !leaves.ask(C, A));
        assert!(leaves.ask(A, B), "who has the number next is somebody new");
    }
}
