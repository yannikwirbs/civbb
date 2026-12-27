//! Whom accounts have blocked, as the hub told it, and what of the things players who are apart may see (ADR 0245).

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use civbb_protocol::thing::{Request, Spot, Thing, ThingId};
use civbb_protocol::token::LIFE;
use civbb_protocol::{AccountId, PlayerId};

use crate::things::Change;

/// Whom one account has blocked.
pub struct List {
    /// The hub's count of its changes.
    pub changes: u64,
    /// All of them.
    pub accounts: BTreeSet<AccountId>,
}

/// A player's account, on a node of a hub, and whom that has blocked, if the node was told.
pub type Party<'a> = (Option<AccountId>, Option<&'a List>);

/// Whether two players are apart: either has blocked the other.
pub fn apart(a: Party, b: Party) -> bool {
    let (Some(x), Some(y)) = (a.0, b.0) else {
        return false;
    };
    a.1.is_some_and(|l| l.accounts.contains(&y)) || b.1.is_some_and(|l| l.accounts.contains(&x))
}

/// The lists told of late, for who joins. The hub tells an account's list before it signs a token for it, and a token counts
/// for [`LIFE`], so nothing has to be kept for much longer: who is inside has its own copy. There is no cap on how many: only
/// the hub tells them, and it has rates.
#[derive(Default)]
pub struct Blocks(Mutex<HashMap<AccountId, (Arc<List>, u64)>>);

impl Blocks {
    /// Keeps `list` of `account` unless the one it has is as new, and returns which counts now. `now` is the node's clock.
    pub fn tell(&self, account: AccountId, list: List, now: u64) -> Arc<List> {
        let mut told = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let list = match told.get(&account) {
            Some((old, _)) if old.changes >= list.changes => old.clone(),
            _ => Arc::new(list),
        };
        told.insert(account, (list.clone(), now));
        let keep = 2 * LIFE.as_micros() as u64;
        told.retain(|_, &mut (_, at)| now.saturating_sub(at) <= keep);
        list
    }

    /// The list of `account`, if it was told of late.
    pub fn of(&self, account: AccountId) -> Option<Arc<List>> {
        let told = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        told.get(&account).map(|(list, _)| list.clone())
    }
}

/// The thing a request names.
pub fn named(request: &Request) -> Option<ThingId> {
    match *request {
        Request::Take { thing, .. }
        | Request::PutDown { thing, .. }
        | Request::PutAway { thing }
        | Request::Wear { thing, .. }
        | Request::Dress { thing, .. } => Some(thing),
        Request::Spawn { .. } | Request::Clear | Request::AskToDress { .. } | Request::MayDress { .. } => None,
    }
}

/// Whose a thing is to somebody who is apart: who holds or wears it, else who brought it.
fn player(thing: &Thing) -> PlayerId {
    match thing.spot {
        Spot::Lying(_) => thing.owner,
        Spot::Held { by, .. } | Spot::Worn { by, .. } => by,
    }
}

impl Change {
    /// As somebody sees it who is apart from `apart`: what is theirs is gone, and none of them waits for anything.
    pub fn seen_by(&self, apart: &BTreeSet<PlayerId>) -> Cow<'_, Change> {
        if apart.is_empty() {
            return Cow::Borrowed(self);
        }
        let mut seen = Change {
            things: Vec::new(),
            gone: self.gone.clone(),
        };
        for &(mut thing) in &self.things {
            if apart.contains(&player(&thing)) {
                seen.gone.push(thing.id);
                continue;
            }
            if let Spot::Held { waits, .. } = &mut thing.spot
                && waits.is_some_and(|w| apart.contains(&w))
            {
                *waits = None;
            }
            seen.things.push(thing);
        }
        Cow::Owned(seen)
    }

    /// Whether one of its things is not there for somebody who is apart from `apart`.
    pub fn hidden(&self, apart: &BTreeSet<PlayerId>) -> bool {
        self.things.iter().any(|t| apart.contains(&player(t)))
    }

    /// Those of its things that are `who`'s.
    pub fn of(mut self, who: PlayerId) -> Change {
        self.things.retain(|t| player(t) == who);
        self.gone.clear();
        self
    }

    /// That those of its things that are `who`'s are gone.
    pub fn gone_with(self, who: PlayerId) -> Change {
        let gone = self.of(who).things.iter().map(|t| t.id).collect();
        Change {
            things: Vec::new(),
            gone,
        }
    }
}

#[cfg(test)]
mod tests {
    use civbb_protocol::pose::{Goal, Point, Pose};
    use civbb_protocol::thing::{Grip, Hand, Place};

    use super::*;
    use crate::things::{Stand, Table};

    const A: PlayerId = PlayerId(1);
    const B: PlayerId = PlayerId(2);
    const C: PlayerId = PlayerId(3);

    fn who(n: u8) -> AccountId {
        AccountId([n; 16])
    }

    fn list(changes: u64, accounts: &[u8]) -> List {
        List {
            changes,
            accounts: accounts.iter().map(|&n| who(n)).collect(),
        }
    }

    #[test]
    fn either_list_keeps_two_apart_and_only_accounts() {
        let names = list(1, &[2]);
        let [a, b, c] = [1, 2, 3].map(|n| Some(who(n)));
        assert!(apart((a, Some(&names)), (b, None)) && apart((b, None), (a, Some(&names))));
        assert!(!apart((a, Some(&names)), (c, None)) && !apart((a, None), (b, None)));
        assert!(!apart((a, Some(&names)), (None, None)));
    }

    #[test]
    fn the_newer_list_counts_and_an_old_one_is_forgotten() {
        let (blocks, life) = (Blocks::default(), LIFE.as_micros() as u64);
        assert!(blocks.of(who(1)).is_none());
        assert_eq!(blocks.tell(who(1), list(3, &[2]), 0).changes, 3);
        for changes in [2, 3] {
            let counts = blocks.tell(who(1), list(changes, &[]), 1);
            assert_eq!((counts.changes, counts.accounts.len()), (3, 1));
        }
        assert!(blocks.tell(who(1), list(4, &[]), 2).accounts.is_empty());
        blocks.tell(who(2), list(1, &[1]), 2 + 2 * life);
        assert_eq!(blocks.of(who(1)).map(|l| l.changes), Some(4), "not yet");
        blocks.tell(who(2), list(1, &[1]), 3 + 2 * life);
        assert!(blocks.of(who(1)).is_none());
        assert_eq!(blocks.of(who(2)).map(|l| l.changes), Some(1), "told again since");
    }

    #[test]
    fn what_is_theirs_is_gone_and_they_wait_for_nothing() {
        let stand = |_| Some(Stand::of(&Pose::default()));
        let place = Place {
            pos: Pose::default().root,
            rot: 0,
        };
        let grip = Grip {
            hand: Hand::Right,
            offset: Goal {
                pos: Point([0; 3]),
                rot: 0,
            },
        };
        let mut table = Table::new(1);
        let ask = |table: &mut Table, who, request| table.ask(who, false, &request, stand).expect("done");
        for owner in [A, B, A] {
            ask(&mut table, owner, Request::Spawn { item: 0, place });
        }
        let [lying, theirs, held] = [0, 1, 2].map(ThingId);
        // A holds its own, B waits for it.
        for by in [A, B] {
            ask(&mut table, by, Request::Take { thing: held, grip });
        }
        let waits = |change: &Change| match change.things.iter().find(|t| t.id == held).map(|t| t.spot) {
            Some(Spot::Held { waits, .. }) => waits,
            other => panic!("{other:?}"),
        };
        let apart = |who| BTreeSet::from([who]);
        let all = table.all();
        assert_eq!(*all.seen_by(&BTreeSet::new()), all);
        // To C, who is apart from B, nobody waits and B's thing is not there.
        let seen = all.seen_by(&apart(B));
        assert_eq!((seen.gone.as_slice(), waits(&seen)), ([theirs].as_slice(), None));
        assert_eq!(waits(&all), Some(B));
        assert_eq!(all.seen_by(&apart(A)).gone, [lying, held]);
        assert!(table.about([theirs]).hidden(&apart(B)) && !table.about([lying]).hidden(&apart(B)));
        assert_eq!(table.all().gone_with(B).gone, [theirs]);

        table.news();
        table.part(A, C);
        assert!(!table.has_news());
        table.part(B, A);
        assert_eq!(waits(&table.news()), None);
    }
}
