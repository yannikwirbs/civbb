//! A budget that threads take shares of and give back, waiting while it is spent (ADR 0328).

use std::sync::{Condvar, Mutex};

pub(crate) struct Budget {
    limit: u64,
    used: Mutex<u64>,
    freed: Condvar,
}

/// A share of a [`Budget`], given back when dropped.
pub(crate) struct Taken<'a> {
    budget: &'a Budget,
    amount: u64,
}

impl Budget {
    pub(crate) fn new(limit: u64) -> Self {
        Self {
            limit,
            used: Mutex::new(0),
            freed: Condvar::new(),
        }
    }

    /// Takes `amount`, waiting while others hold so much that it would pass the limit. One larger than the limit is
    /// taken when nothing else is held, so it runs alone.
    pub(crate) fn take(&self, amount: u64) -> Taken<'_> {
        let used = self.used.lock().expect("no holder of the lock panics");
        let mut used = self
            .freed
            .wait_while(used, |used| *used > 0 && used.saturating_add(amount) > self.limit)
            .expect("no holder of the lock panics");
        *used += amount;
        Taken { budget: self, amount }
    }
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        *self.budget.used.lock().expect("no holder of the lock panics") -= self.amount;
        self.budget.freed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::Duration;

    use super::*;

    #[test]
    fn what_is_taken_stays_within_the_limit() {
        let budget = Budget::new(16);
        let (held, highest, finished) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
        std::thread::scope(|s| {
            for thread in 0..8 {
                let (budget, held, highest, finished) = (&budget, &held, &highest, &finished);
                s.spawn(move || {
                    for i in 0..50 {
                        let amount = [1, 4, 7, 16][(thread + i) % 4];
                        let taken = budget.take(amount);
                        highest.fetch_max(held.fetch_add(amount, Ordering::SeqCst) + amount, Ordering::SeqCst);
                        std::thread::yield_now();
                        held.fetch_sub(amount, Ordering::SeqCst);
                        drop(taken);
                    }
                    finished.fetch_add(1, Ordering::SeqCst);
                });
            }
        });
        assert!(highest.into_inner() <= 16);
        assert_eq!(finished.into_inner(), 8);
    }

    #[test]
    fn one_larger_than_the_limit_runs_alone() {
        let budget = Budget::new(16);
        let large = budget.take(64);
        let entered = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let _small = budget.take(1);
                entered.store(true, Ordering::SeqCst);
            });
            std::thread::sleep(Duration::from_millis(100));
            assert!(!entered.load(Ordering::SeqCst), "taken beside a larger one");
            drop(large);
        });
        assert!(entered.into_inner());
        // And it waits for what is held before it.
        let small = budget.take(1);
        let entered = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let _large = budget.take(64);
                entered.store(true, Ordering::SeqCst);
            });
            std::thread::sleep(Duration::from_millis(100));
            assert!(!entered.load(Ordering::SeqCst), "a larger one did not wait");
            drop(small);
        });
        assert!(entered.into_inner());
    }
}
