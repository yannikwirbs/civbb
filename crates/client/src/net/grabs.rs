//! Whose hand holds which bone, as the node tells it (ADR 0266).

use std::collections::BTreeMap;

use civbb_protocol::PlayerId;
use civbb_protocol::grab::Hold;
use civbb_protocol::thing::Hand;

/// How a hold ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End {
    /// What the hand held, `None` if the node refused a hand that held nothing.
    pub hold: Option<Hold>,
    /// The chain stays in the shape it has.
    pub pose: bool,
}

/// The holds of everybody in the instance, this player's own among them. No larger than two hands a player.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Grabs {
    /// What each hand holds now.
    pub held: BTreeMap<(PlayerId, Hand), Hold>,
    /// The last end of each hand's hold since a system took them ([`std::mem::take`]). It came before what the hand holds now.
    pub ended: BTreeMap<(PlayerId, Hand), End>,
}

impl Grabs {
    /// `by` holds that now, and nothing else with this hand.
    pub fn grabbed(&mut self, by: PlayerId, hand: Hand, hold: Hold) {
        if let Some(old) = self.held.insert((by, hand), hold)
            && old != hold
        {
            let end = End {
                hold: Some(old),
                pose: false,
            };
            self.ended.insert((by, hand), end);
        }
    }

    /// `by` holds nothing with this hand any more.
    pub fn let_go(&mut self, by: PlayerId, hand: Hand, pose: bool) {
        let hold = self.held.remove(&(by, hand));
        self.ended.insert((by, hand), End { hold, pose });
    }

    /// `player` is gone, with what it held and what others held of it.
    pub fn leave(&mut self, player: PlayerId) {
        let of = |by: PlayerId, on: Option<PlayerId>| by == player || on == Some(player);
        let gone: Vec<_> = (self.held.iter())
            .filter(|&(&(by, _), hold)| of(by, Some(hold.on)))
            .map(|(&key, _)| key)
            .collect();
        for (by, hand) in gone {
            self.let_go(by, hand, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_hold_is_told_once_and_a_new_one_goes_on() {
        let [a, b] = [PlayerId(1), PlayerId(2)];
        let hold = |chain| Hold { on: b, chain, bone: 1 };
        let mut grabs = Grabs::default();
        grabs.grabbed(a, Hand::Left, hold(0));
        grabs.grabbed(a, Hand::Left, hold(0));
        assert!(grabs.ended.is_empty());
        // Another bone in the same hand ends the first.
        grabs.grabbed(a, Hand::Left, hold(1));
        let end = |hold, pose| BTreeMap::from([((a, Hand::Left), End { hold, pose })]);
        assert_eq!(std::mem::take(&mut grabs.ended), end(Some(hold(0)), false));
        assert_eq!(grabs.held[&(a, Hand::Left)], hold(1));
        grabs.let_go(a, Hand::Left, true);
        assert_eq!(std::mem::take(&mut grabs.ended), end(Some(hold(1)), true));
        // Refused with an empty hand.
        grabs.let_go(a, Hand::Left, false);
        assert_eq!(std::mem::take(&mut grabs.ended), end(None, false));
        // Whose avatar was held leaves.
        grabs.grabbed(a, Hand::Left, hold(2));
        grabs.leave(b);
        assert!(grabs.held.is_empty());
        assert_eq!(grabs.ended, end(Some(hold(2)), false));
    }
}
