//! Whom the hub had removed (ADR 0223): what it signed for them before that lets them in no more. After [`LIFE`] no such token counts
//! any more, so nothing has to be kept for longer.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use civbb_protocol::token::LIFE;
use civbb_protocol::{AccountId, InstanceId};

/// Removals remembered one by one. Past it, everybody's tokens from before count no more: clients get new ones.
const MOST: usize = 10_000;

#[derive(Default)]
struct Before {
    /// From which instance, or from all, and up to which expiry a token is from before.
    each: BTreeMap<(AccountId, Option<InstanceId>), u64>,
    /// The same for everybody.
    all: u64,
}

/// The removals of the last minute.
#[derive(Default)]
pub struct Removed(Mutex<Before>);

impl Removed {
    fn lock(&self) -> MutexGuard<'_, Before> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whoever comes with a token for `account` that was signed until `now`, on the node's clock, stays out of `instance`, or of all.
    pub fn add(&self, account: AccountId, instance: Option<InstanceId>, now: u64) {
        let mut before = self.lock();
        before.each.retain(|_, expires| *expires > now);
        // The hub gives each token `LIFE` from when it asked for the clock.
        let expires = now.saturating_add(LIFE.as_micros() as u64);
        if before.each.len() < MOST {
            before.each.insert((account, instance), expires);
        } else {
            before.all = expires;
        }
    }

    /// Whether a token with this expiry is from before `account` was removed from `instance`.
    pub fn has(&self, account: AccountId, instance: InstanceId, expires: u64) -> bool {
        let before = self.lock();
        let one = [None, Some(instance)].map(|i| before.each.get(&(account, i)).copied().unwrap_or(0));
        one.into_iter().any(|e| expires <= e) || expires <= before.all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_from_before_a_removal_count_no_more_and_later_ones_do() {
        const SECOND: u64 = 1_000_000;
        let (removed, life) = (Removed::default(), LIFE.as_micros() as u64);
        let who = |n: usize| AccountId((n as u128).to_le_bytes());
        let [here, there] = [InstanceId(1), InstanceId(2)];
        let now = 100 * SECOND;
        let signed = |at: u64| at + life;
        assert!(!removed.has(who(0), here, signed(now)));
        removed.add(who(0), Some(here), now);
        removed.add(who(1), None, now);
        for at in [now - life + 1, now - SECOND, now] {
            assert!(removed.has(who(0), here, signed(at)) && !removed.has(who(0), there, signed(at)));
            assert!(removed.has(who(1), here, signed(at)) && removed.has(who(1), there, signed(at)));
            assert!(!removed.has(who(2), here, signed(at)));
        }
        assert!(!removed.has(who(0), here, signed(now + 1)) && !removed.has(who(1), here, signed(now + 1)));

        // Its memory ends: with time, and at a number, from which on nobody slips through for it.
        removed.add(who(2), None, now + life);
        assert_eq!(removed.lock().each.len(), 1);
        let now = now + life;
        for n in 3..MOST + 3 {
            removed.add(who(n), None, now + 1);
        }
        assert_eq!(removed.lock().each.len(), MOST);
        for n in [2, 3, MOST + 2, MOST + 3] {
            assert!(removed.has(who(n), here, signed(now)) && !removed.has(who(n), here, signed(now + 2)));
        }
    }
}
