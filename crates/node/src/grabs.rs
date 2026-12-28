//! Whose hand holds which bone in one instance (ADR 0266): one hand holds one, and a chain is held by one hand, first come first
//! served. No network and no clock.

use std::collections::BTreeMap;

use civbb_protocol::PlayerId;
use civbb_protocol::grab::Hold;
use civbb_protocol::thing::Hand;

/// Whose hand, which, and what it holds.
pub type Held = (PlayerId, Hand, Hold);

/// What is held, by holder and hand.
#[derive(Default)]
pub struct Grabs(BTreeMap<(PlayerId, Hand), Hold>);

impl Grabs {
    /// `by`'s hand holds `hold`, in place of what it held; false, and nothing changes, if another hand has that chain.
    pub fn grab(&mut self, by: PlayerId, hand: Hand, hold: Hold) -> bool {
        let taken = |(&at, h): (&(PlayerId, Hand), &Hold)| at != (by, hand) && (h.on, h.chain) == (hold.on, hold.chain);
        if self.0.iter().any(taken) {
            return false;
        }
        self.0.insert((by, hand), hold);
        true
    }

    /// `by`'s hand holds nothing from now on: what it held.
    pub fn let_go(&mut self, by: PlayerId, hand: Hand) -> Option<Hold> {
        self.0.remove(&(by, hand))
    }

    /// `me` ends the hold of `by`'s hand if that is on `me`'s own avatar; whether it did.
    pub fn shake_off(&mut self, me: PlayerId, by: PlayerId, hand: Hand) -> bool {
        let mine = self.0.get(&(by, hand)).is_some_and(|h| h.on == me);
        if mine {
            self.0.remove(&(by, hand));
        }
        mine
    }

    /// Ends the holds on `who`'s avatar: what they were.
    pub fn on(&mut self, who: PlayerId) -> Vec<Held> {
        self.take(|_, on| on == who)
    }

    /// Ends what `a` holds of `b` and `b` of `a`: they are apart from now on.
    pub fn part(&mut self, a: PlayerId, b: PlayerId) -> Vec<Held> {
        self.take(|by, on| (by, on) == (a, b) || (by, on) == (b, a))
    }

    /// `player` is gone for good.
    pub fn leave(&mut self, player: PlayerId) {
        self.take(|by, on| by == player || on == player);
    }

    /// Everything held.
    pub fn all(&self) -> impl Iterator<Item = Held> + '_ {
        self.0.iter().map(|(&(by, hand), &hold)| (by, hand, hold))
    }

    /// Ends the holds for which `ends` says so, by holder and whose avatar.
    fn take(&mut self, ends: impl Fn(PlayerId, PlayerId) -> bool) -> Vec<Held> {
        let ended: Vec<_> = self.all().filter(|&(by, _, hold)| ends(by, hold.on)).collect();
        for &(by, hand, _) in &ended {
            self.0.remove(&(by, hand));
        }
        ended
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: PlayerId = PlayerId(1);
    const B: PlayerId = PlayerId(2);
    const C: PlayerId = PlayerId(3);
    const L: Hand = Hand::Left;
    const R: Hand = Hand::Right;

    fn bone(on: PlayerId, chain: u16, bone: u16) -> Hold {
        Hold { on, chain, bone }
    }

    fn all(grabs: &Grabs) -> Vec<Held> {
        grabs.all().collect()
    }

    #[test]
    fn one_hand_holds_one_bone() {
        let mut grabs = Grabs::default();
        assert!(grabs.grab(A, L, bone(B, 0, 1)));
        assert!(grabs.grab(A, L, bone(B, 1, 1)));
        assert_eq!(all(&grabs), [(A, L, bone(B, 1, 1))]);
        assert!(grabs.grab(C, L, bone(B, 0, 1)), "the first chain is free");
        assert_eq!(grabs.let_go(A, L), Some(bone(B, 1, 1)));
        assert_eq!(grabs.let_go(A, L), None);
    }

    #[test]
    fn a_chain_is_held_by_one_hand() {
        let mut grabs = Grabs::default();
        assert!(grabs.grab(A, L, bone(B, 0, 1)));
        assert!(!grabs.grab(C, R, bone(B, 0, 2)));
        assert!(!grabs.grab(A, R, bone(B, 0, 2)), "the same player's other hand");
        assert_eq!(all(&grabs), [(A, L, bone(B, 0, 1))]);
        assert!(grabs.grab(A, L, bone(B, 0, 3)), "the same hand, another bone");
        // The same number on another avatar is another chain.
        assert!(grabs.grab(C, R, bone(C, 0, 1)));
    }

    #[test]
    fn only_who_is_held_shakes_off() {
        let mut grabs = Grabs::default();
        assert!(grabs.grab(A, L, bone(B, 0, 1)));
        assert!(!grabs.shake_off(C, A, L) && !grabs.shake_off(A, A, L) && !grabs.shake_off(B, A, R));
        assert_eq!(all(&grabs).len(), 1);
        assert!(grabs.shake_off(B, A, L));
        assert_eq!(all(&grabs), []);
    }

    #[test]
    fn leaving_and_parting_end_the_holds_between_and_no_others() {
        let mut grabs = Grabs::default();
        let held = [
            (A, L, bone(B, 0, 1)),
            (A, R, bone(A, 0, 1)),
            (B, L, bone(A, 1, 1)),
            (B, R, bone(C, 0, 1)),
            (C, L, bone(A, 2, 1)),
        ];
        for (by, hand, hold) in held {
            assert!(grabs.grab(by, hand, hold));
        }
        assert_eq!(grabs.part(A, B), [held[0], held[2]]);
        assert_eq!(all(&grabs), [held[1], held[3], held[4]]);
        assert_eq!(grabs.on(C), [held[3]]);
        grabs.leave(A);
        assert_eq!(all(&grabs), []);
        assert!(grabs.grab(B, L, bone(C, 0, 1)));
        grabs.leave(C);
        assert_eq!(all(&grabs), [], "on who left");
    }
}
