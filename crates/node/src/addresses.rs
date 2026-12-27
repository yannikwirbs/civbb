//! What each address may have of the node (ADR 0251): so many connections at once, and new ones at a rate.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use crate::validate::Bucket;

/// New connections per second from one address, after as many at once as it may hold.
const PER_SECOND: f64 = 1.0;

/// What one address has and has had.
struct Entry {
    open: usize,
    new: Bucket,
}

#[derive(Default)]
struct Table {
    entries: HashMap<IpAddr, Entry>,
    /// The size at which those that say nothing are swept out: twice what the last sweep left, so that it costs a constant
    /// time per entry.
    sweep_at: usize,
}

type Shared = Arc<Mutex<Table>>;

/// The connections of each address. Only for addresses the sender has proved to receive at: forged ones would use up others'
/// shares and fill the table.
pub(crate) struct Addresses {
    most: usize,
    table: Shared,
}

/// A connection's place among those of its address, until dropped.
pub(crate) struct Held {
    table: Shared,
    address: IpAddr,
}

/// What counts as one address: an IPv4 address, or an IPv6 /64, which is what one home or one server is given.
fn one(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => Ipv6Addr::from_bits(v6.to_bits() & (u128::MAX << 64)).into(),
        v4 => v4,
    }
}

fn lock(table: &Shared) -> MutexGuard<'_, Table> {
    table.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Addresses {
    /// `most` connections at once for each address, and as many new ones at once.
    pub fn new(most: usize) -> Addresses {
        Addresses {
            most,
            table: Shared::default(),
        }
    }

    /// A place for a new connection from `address`, `None` when it has had its share.
    pub fn admit(&self, address: IpAddr, now: Instant) -> Option<Held> {
        let address = one(address);
        let mut table = lock(&self.table);
        if !table.entries.contains_key(&address) && table.entries.len() >= table.sweep_at {
            // Nothing open and a full bucket is what a new entry holds.
            table.entries.retain(|_, e| e.open > 0 || !e.new.full_at(now));
            table.sweep_at = (2 * table.entries.len()).max(1);
        }
        let most = self.most;
        let entry = table.entries.entry(address).or_insert_with(|| Entry {
            open: 0,
            new: Bucket::new(most as f64, PER_SECOND),
        });
        if entry.open >= most || !entry.new.take_at(1.0, now) {
            return None;
        }
        entry.open += 1;
        Some(Held {
            table: self.table.clone(),
            address,
        })
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // The entry is there: none with a connection open is swept out.
        if let Some(entry) = lock(&self.table).entries.get_mut(&self.address) {
            entry.open -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("address")
    }

    #[test]
    fn one_address_holds_only_so_many_at_once() {
        let (a, now) = (Addresses::new(3), Instant::now());
        let mut held: Vec<_> = (0..3).map(|_| a.admit(ip("10.0.0.1"), now).expect("a place")).collect();
        // Long after, when the bucket is full again: the count alone refuses.
        let later = now + Duration::from_secs(60);
        assert!(a.admit(ip("10.0.0.1"), later).is_none());
        assert!(a.admit(ip("10.0.0.2"), later).is_some());
        held.pop();
        held.push(a.admit(ip("10.0.0.1"), later).expect("the place given back"));
        assert!(a.admit(ip("10.0.0.1"), later).is_none());
    }

    #[test]
    fn new_ones_come_at_a_rate() {
        let (a, now) = (Addresses::new(3), Instant::now());
        let address = ip("10.0.0.1");
        for _ in 0..3 {
            assert!(a.admit(address, now).is_some());
        }
        assert!(a.admit(address, now).is_none());
        let later = now + Duration::from_secs_f64(1.0 / PER_SECOND);
        assert!(a.admit(address, later).is_some());
        assert!(a.admit(address, later).is_none());
    }

    #[test]
    fn an_ipv6_network_is_one_address() {
        let (a, now) = (Addresses::new(1), Instant::now());
        let _first = a.admit(ip("2001:db8:0:1::1"), now).expect("a place");
        assert!(a.admit(ip("2001:db8:0:1:ffff::2"), now).is_none());
        assert!(a.admit(ip("2001:db8:0:2::1"), now).is_some());
        let _mapped = a.admit(ip("::ffff:1.2.3.4"), now).expect("a place");
        assert!(a.admit(ip("1.2.3.4"), now).is_none());
        assert!(a.admit(ip("1.2.3.5"), now).is_some());
    }

    #[test]
    fn who_is_gone_is_forgotten() {
        let (a, now) = (Addresses::new(3), Instant::now());
        let held: Vec<_> = (1..=2).map(|i| a.admit(IpAddr::from([10, 0, 0, i]), now)).collect();
        drop(held);
        let later = now + Duration::from_secs(60);
        let _other = a.admit(ip("10.0.0.3"), later);
        let left: Vec<_> = lock(&a.table).entries.keys().copied().collect();
        assert_eq!(left, [ip("10.0.0.3")]);
    }
}
