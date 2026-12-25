//! How often an address or an account may ask, and for how much at once: token buckets and seats in memory, and whose address a
//! request counts for.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::HeaderMap;

use crate::error::Error;

/// Buckets kept at once, about 15 MB. Past it newcomers wait until others have refilled.
const BUCKETS: usize = 100_000;

/// What is counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Limit {
    /// Any request, per address.
    Request,
    /// Making an account or signing in, per address: each costs a signature check and may guess a code.
    Enter,
    /// Any request with a session, per account.
    Account,
    /// A new session, per account: each is a row for an hour.
    SignIn,
    /// Trying a device's code, per account.
    AddDevice,
    /// Asking somebody to be friends, per account.
    Ask,
    /// Uploading a package, per account: each is checked, which takes a core for seconds.
    Upload,
    /// Downloading a package, per account. A full instance shows up to 80 different ones at once.
    Download,
}

impl Limit {
    /// How many at once, and how many per second after that.
    fn rule(self) -> (f64, f64) {
        match self {
            Limit::Request => (100.0, 10.0),
            Limit::Enter => (10.0, 1.0 / 6.0),
            Limit::Account => (60.0, 5.0),
            Limit::SignIn => (10.0, 1.0 / 10.0),
            Limit::AddDevice => (10.0, 1.0 / 60.0),
            Limit::Ask => (20.0, 1.0 / 60.0),
            Limit::Upload => (10.0, 1.0 / 60.0),
            Limit::Download => (200.0, 1.0),
        }
    }
}

struct Bucket {
    tokens: f64,
    at: Instant,
}

impl Bucket {
    fn refilled(&self, (burst, rate): (f64, f64), now: Instant) -> f64 {
        (self.tokens + now.saturating_duration_since(self.at).as_secs_f64() * rate).min(burst)
    }
}

/// All buckets.
#[derive(Default)]
pub struct Rates(Mutex<Buckets>);

#[derive(Default)]
struct Buckets {
    all: HashMap<(Limit, String), Bucket>,
    /// When full ones were last dropped.
    pruned: Option<Instant>,
}

impl Rates {
    /// Takes one token of `who`, or says when there is one.
    pub fn take(&self, limit: Limit, who: &str, now: Instant) -> Result<(), Error> {
        let mut buckets = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Buckets { all, pruned } = &mut *buckets;
        let key = (limit, who.to_owned());
        if all.len() >= BUCKETS && !all.contains_key(&key) {
            // At most once a second: it walks all of them.
            if pruned.is_none_or(|p| now.saturating_duration_since(p) >= Duration::from_secs(1)) {
                *pruned = Some(now);
                all.retain(|(l, _), b| b.refilled(l.rule(), now) < l.rule().0);
            }
            if all.len() >= BUCKETS {
                return Err(Error::Rate(1));
            }
        }
        let (burst, rate) = limit.rule();
        let bucket = all.entry(key).or_insert(Bucket { tokens: burst, at: now });
        bucket.tokens = bucket.refilled((burst, rate), now);
        bucket.at = now;
        if bucket.tokens < 1.0 {
            return Err(Error::Rate(((1.0 - bucket.tokens) / rate).ceil() as u64));
        }
        bucket.tokens -= 1.0;
        Ok(())
    }
}

/// How many of something each account does at the moment.
type Taken = Arc<Mutex<HashMap<(Limit, String), usize>>>;

/// What an account may do several of at once, up to a number.
#[derive(Default)]
pub struct Seats(Taken);

/// One of them; dropped when it is done.
pub struct Seat {
    all: Taken,
    key: (Limit, String),
}

impl Seats {
    /// A seat for `who`, unless `most` are taken.
    pub fn take(&self, what: Limit, who: &str, most: usize) -> Result<Seat, Error> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (what, who.to_owned());
        let taken = all.entry(key.clone()).or_default();
        if *taken >= most {
            // Nobody knows when the others are done.
            return Err(Error::Rate(5));
        }
        *taken += 1;
        let all = self.0.clone();
        Ok(Seat { all, key })
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut all = self.all.lock().unwrap_or_else(PoisonError::into_inner);
        match all.get_mut(&self.key) {
            Some(taken) if *taken > 1 => *taken -= 1,
            _ => drop(all.remove(&self.key)),
        }
    }
}

/// The address a request comes from: the connection's, unless that is a trusted proxy. Then it is the last entry of
/// `X-Forwarded-For`, the one the proxy itself wrote; what stands before it is only what the client claimed.
pub fn client(peer: IpAddr, headers: &HeaderMap, trusted: &[IpAddr]) -> IpAddr {
    let peer = peer.to_canonical();
    if !trusted.contains(&peer) {
        return peer;
    }
    (headers.get_all("x-forwarded-for").iter().next_back())
        .and_then(|v| v.to_str().ok()?.rsplit(',').next()?.trim().parse::<IpAddr>().ok())
        .map_or(peer, |ip| ip.to_canonical())
}

/// Whom rates count an address as: IPv6 by its /64, of which every customer has at least one to choose addresses from.
pub fn who(address: IpAddr) -> String {
    match address {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let [a, b, c, d, ..] = v6.segments();
            format!("{a:x}:{b:x}:{c:x}:{d:x}/64")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bucket_empties_and_refills_for_one_address_only() {
        let (rates, start) = (Rates::default(), Instant::now());
        let take = |who, after| rates.take(Limit::Enter, who, start + Duration::from_secs(after));
        for _ in 0..10 {
            take("a", 0).unwrap();
        }
        assert!(matches!(take("a", 0), Err(Error::Rate(6))));
        take("b", 0).unwrap();
        take("a", 7).unwrap();
        assert!(take("a", 7).is_err());
    }

    #[test]
    fn the_number_of_buckets_is_bounded() {
        let (rates, start) = (Rates::default(), Instant::now());
        let take = |i: usize, now| rates.take(Limit::Request, &i.to_string(), now);
        for i in 0..BUCKETS {
            take(i, start).unwrap();
        }
        assert!(take(BUCKETS, start).is_err(), "full");
        take(0, start).unwrap();
        take(BUCKETS, start + Duration::from_secs(2)).unwrap();
        assert_eq!(rates.0.lock().unwrap().all.len(), 1, "refilled ones are dropped");
    }

    #[test]
    fn only_a_trusted_proxy_names_the_client() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let mut headers = HeaderMap::new();
        let proxy = [ip("127.0.0.1")];
        assert_eq!(client(ip("127.0.0.1"), &headers, &proxy), ip("127.0.0.1"));
        headers.append("x-forwarded-for", "9.9.9.9".parse().unwrap());
        headers.append("x-forwarded-for", "8.8.8.8, 1.2.3.4".parse().unwrap());
        assert_eq!(client(ip("127.0.0.1"), &headers, &proxy), ip("1.2.3.4"));
        assert_eq!(client(ip("::ffff:127.0.0.1"), &headers, &proxy), ip("1.2.3.4"));
        assert_eq!(client(ip("5.6.7.8"), &headers, &proxy), ip("5.6.7.8"), "a claim");
        headers.append("x-forwarded-for", "nonsense".parse().unwrap());
        assert_eq!(client(ip("127.0.0.1"), &headers, &proxy), ip("127.0.0.1"));
        assert_eq!(who(ip("2001:db8:1:2:3:4:5:6")), "2001:db8:1:2/64");
    }
}
