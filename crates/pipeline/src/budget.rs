//! A budget that threads take shares of and give back, waiting while it is spent (ADR 0328).

use std::sync::{Condvar, Mutex, MutexGuard};

pub(crate) struct Budget {
    limit: u64,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    used: u64,
    /// The ticket the next [`Budget::take`] draws.
    next: u64,
    /// The ticket served now.
    serving: u64,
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
            state: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    /// Takes `amount`, waiting while others hold so much that it would pass the limit. One larger than the limit is
    /// taken when nothing else is held, so it runs alone. First come, first served: a small one does not overtake a
    /// large one that waits.
    pub(crate) fn take(&self, amount: u64) -> Taken<'_> {
        let mut state = self.state();
        let ticket = state.next;
        state.next += 1;
        let mut state = self
            .changed
            .wait_while(state, |s| {
                s.serving != ticket || (s.used > 0 && s.used.saturating_add(amount) > self.limit)
            })
            .expect("no holder of the lock panics");
        state.used += amount;
        state.serving += 1;
        // The next ticket may fit beside this one.
        self.changed.notify_all();
        Taken { budget: self, amount }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("no holder of the lock panics")
    }
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        self.budget.state().used -= self.amount;
        self.budget.changed.notify_all();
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
    fn served_in_the_order_of_asking() {
        let budget = Budget::new(16);
        let order = Mutex::new(Vec::new());
        let queued = |tickets| {
            while budget.state().next < tickets {
                std::thread::yield_now();
            }
        };
        let held = budget.take(1);
        std::thread::scope(|s| {
            s.spawn(|| {
                let _large = budget.take(16);
                order.lock().unwrap().push("large");
            });
            queued(2);
            // Would fit beside what is held, but the large one asked first.
            s.spawn(|| {
                let _small = budget.take(1);
                order.lock().unwrap().push("small");
            });
            queued(3);
            std::thread::sleep(Duration::from_millis(100));
            assert!(order.lock().unwrap().is_empty(), "the small one overtook");
            drop(held);
        });
        assert_eq!(order.into_inner().unwrap(), ["large", "small"]);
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
