//! What a world's scripts have for the others, waiting for the client's half of the node's limits (ADR 0298).

use std::collections::VecDeque;
use std::time::Instant;

use civbb_protocol::PlayerId;
use civbb_protocol::script::{MAX_NAME, MAX_STATE, Owner, Request, Script, State, To};

/// Calls that wait; more are dropped.
const CALLS: usize = 256;
/// Bytes of states, by [`State::cost`]: at once and a second. Half of what the node takes.
const BYTES: (f64, f64) = (64.0 * 1024.0, 16.0 * 1024.0);
/// Owners and calls: at once and a second. Half of what the node takes.
const REQUESTS: (f64, f64) = (50.0, 25.0);

/// What is left of a limit.
struct Budget {
    left: f64,
    most: f64,
    rate: f64,
    at: Option<Instant>,
}

impl Budget {
    fn new((most, rate): (f64, f64)) -> Self {
        Self {
            left: most,
            most,
            rate,
            at: None,
        }
    }

    /// Whether `cost` can be spent at `now`.
    fn has(&mut self, cost: f64, now: Instant) -> bool {
        let since = self.at.replace(now).map_or(0.0, |at| (now - at).as_secs_f64());
        self.left = (self.left + since * self.rate).min(self.most);
        self.left >= cost
    }
}

/// One queue, as the order counts: an owner goes before the states that need it.
pub(super) struct Outbox {
    queue: VecDeque<Request>,
    calls: usize,
    bytes: Budget,
    requests: Budget,
    /// It was said that something was dropped.
    said: bool,
}

impl Default for Outbox {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            calls: 0,
            bytes: Budget::new(BYTES),
            requests: Budget::new(REQUESTS),
            said: false,
        }
    }
}

fn is_own(request: &Request, of: u32) -> bool {
    matches!(request, Request::Own(own) if own.object == of)
}

impl Outbox {
    /// `object` is `player`'s now.
    pub(super) fn own(&mut self, object: u32, player: PlayerId) {
        self.queue.push_back(Request::Own(Owner { object, player }));
        self.prune(object);
    }

    /// Takes out the owners of `object` that nothing is sent under before the next one, so that few wait however often
    /// it changes hands.
    fn prune(&mut self, object: u32) {
        let mut later_own = false;
        for i in (0..self.queue.len()).rev() {
            match &self.queue[i] {
                Request::Own(own) if own.object == object => {
                    if std::mem::replace(&mut later_own, true) {
                        self.queue.remove(i);
                    }
                }
                Request::State(State { of, .. }) | Request::Call { of, to: To::Owner, .. } if of.object == object => {
                    later_own = false;
                }
                _ => {}
            }
        }
    }

    /// The newest state of a script, instead of one that still waits.
    pub(super) fn state(&mut self, of: Script, bytes: Vec<u8>) {
        if bytes.len() > MAX_STATE {
            return self.dropped("a state that is too long");
        }
        let new = Request::State(State { of, bytes });
        let old = (self.queue.iter()).position(|r| matches!(r, Request::State(s) if s.of == of));
        if let Some(i) = old {
            // Behind a change of its owner it belongs to the new one.
            if !self.queue.iter().skip(i).any(|r| is_own(r, of.object)) {
                self.queue[i] = new;
                return;
            }
            self.queue.remove(i);
        }
        self.queue.push_back(new);
        self.prune(of.object);
    }

    /// Calls a script's method at others.
    pub(super) fn call(&mut self, of: Script, to: To, name: String) {
        if name.len() > MAX_NAME {
            return self.dropped("a network event whose name is too long");
        }
        if self.calls == CALLS {
            return self.dropped("network events, as too many wait");
        }
        self.calls += 1;
        self.queue.push_back(Request::Call { of, to, name });
    }

    /// Says once that `what` was dropped.
    pub(super) fn dropped(&mut self, what: &str) {
        if !std::mem::replace(&mut self.said, true) {
            eprintln!("civbb-client: the world's scripts lost {what}");
        }
    }

    /// The objects with an owner that waits, and whose they will be, in order.
    pub(super) fn owners(&self) -> impl Iterator<Item = Owner> {
        self.queue.iter().filter_map(|r| match r {
            Request::Own(own) => Some(*own),
            _ => None,
        })
    }

    /// Forgets everything that waits.
    pub(super) fn clear(&mut self) {
        self.queue.clear();
        self.calls = 0;
    }

    /// Gives `send` what may go at `now`, in order, until it takes one no more. `mine` says whether an object is the
    /// local player's: the state of another's is dropped, unless it waits before the change of owner.
    pub(super) fn drain(&mut self, now: Instant, mine: impl Fn(u32) -> bool, mut send: impl FnMut(&Request) -> bool) {
        while let Some(front) = self.queue.front() {
            let (budget, cost) = match front {
                Request::State(state) => {
                    let object = state.of.object;
                    if !mine(object) && !self.queue.iter().any(|r| is_own(r, object)) {
                        self.queue.pop_front();
                        continue;
                    }
                    (&mut self.bytes, state.cost() as f64)
                }
                Request::Own(_) | Request::Call { .. } => (&mut self.requests, 1.0),
            };
            if !budget.has(cost, now) || !send(front) {
                return;
            }
            budget.left -= cost;
            if let Some(Request::Call { .. }) = self.queue.pop_front() {
                self.calls -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const ME: PlayerId = PlayerId(1);
    const BEN: PlayerId = PlayerId(2);

    fn script(object: u32) -> Script {
        Script { object, script: 0 }
    }

    fn state(object: u32, bytes: &[u8]) -> Request {
        let (of, bytes) = (script(object), bytes.to_vec());
        Request::State(State { of, bytes })
    }

    fn own(object: u32, player: PlayerId) -> Request {
        Request::Own(Owner { object, player })
    }

    /// Everything that goes at `now`, if all objects are this player's or none is.
    fn drained(outbox: &mut Outbox, now: Instant, mine: bool) -> Vec<Request> {
        let mut sent = Vec::new();
        outbox.drain(
            now,
            |_| mine,
            |r| {
                sent.push(r.clone());
                true
            },
        );
        sent
    }

    #[test]
    fn a_newer_state_replaces_the_waiting_one() {
        let (mut outbox, now) = (Outbox::default(), Instant::now());
        outbox.state(script(3), vec![1]);
        outbox.state(script(4), vec![2]);
        outbox.state(script(3), vec![3]);
        assert_eq!(drained(&mut outbox, now, true), [state(3, &[3]), state(4, &[2])]);
        assert_eq!(drained(&mut outbox, now, true), []);
    }

    #[test]
    fn an_owner_goes_before_the_state_that_follows_it() {
        let (mut outbox, now) = (Outbox::default(), Instant::now());
        // Taken, written, given away, taken back and written again.
        outbox.own(3, ME);
        outbox.state(script(3), vec![1]);
        outbox.own(3, BEN);
        outbox.own(3, ME);
        outbox.state(script(3), vec![2]);
        assert_eq!(drained(&mut outbox, now, true), [own(3, ME), state(3, &[2])]);
        // A call for the owner goes to who it was then.
        outbox.own(3, BEN);
        outbox.call(script(3), To::Owner, "Ding".into());
        outbox.own(3, ME);
        let sent = drained(&mut outbox, now, true);
        assert_eq!((sent.len(), &sent[0], &sent[2]), (3, &own(3, BEN), &own(3, ME)));
        // However often it changes hands while nothing can be sent.
        for i in 0..100 {
            outbox.own(3, BEN);
            outbox.own(3, ME);
            outbox.state(script(3), vec![i]);
        }
        assert_eq!(drained(&mut outbox, now, true), [own(3, ME), state(3, &[99])]);
    }

    #[test]
    fn a_state_of_somebody_elses_object_is_not_sent() {
        let (mut outbox, now) = (Outbox::default(), Instant::now());
        outbox.state(script(3), vec![1]);
        assert_eq!(drained(&mut outbox, now, false), []);
        // Written before it was given away: that is still this player's word.
        outbox.state(script(3), vec![1]);
        outbox.own(3, BEN);
        assert_eq!(drained(&mut outbox, now, false), [state(3, &[1]), own(3, BEN)]);
    }

    #[test]
    fn half_the_nodes_budget_is_kept() {
        let (mut outbox, now) = (Outbox::default(), Instant::now());
        let long = vec![0; MAX_STATE];
        for object in 0..20 {
            outbox.state(script(object), long.clone());
        }
        // 64 KiB at once, each state counted with 12 bytes more; then 16 KiB a second.
        assert_eq!(drained(&mut outbox, now, true).len(), 7);
        assert_eq!(drained(&mut outbox, now, true).len(), 0);
        let later = now + Duration::from_secs(2);
        assert_eq!(drained(&mut outbox, later, true).len(), 4);
        outbox.clear();
        for _ in 0..100 {
            outbox.call(script(3), To::Others, "Ding".into());
        }
        // What waits longer than it takes to fill gives no more.
        let later = now + Duration::from_secs(1000);
        assert_eq!(drained(&mut outbox, later, true).len(), 50);
        let later = later + Duration::from_secs(1);
        assert_eq!(drained(&mut outbox, later, true).len(), 25);
    }

    #[test]
    fn calls_past_the_limit_are_dropped_and_said_once() {
        let (mut outbox, mut now) = (Outbox::default(), Instant::now());
        for i in 0..300 {
            outbox.call(script(3), To::Owner, format!("Ding{i}"));
        }
        outbox.call(script(3), To::Owner, "x".repeat(MAX_NAME + 1));
        assert!(outbox.said);
        let mut sent = Vec::new();
        for _ in 0..20 {
            sent.extend(drained(&mut outbox, now, true));
            now += Duration::from_secs(1);
        }
        assert_eq!(sent.len(), CALLS);
        let call = |name: &str| Request::Call {
            of: script(3),
            to: To::Owner,
            name: name.into(),
        };
        assert_eq!((&sent[0], &sent[255]), (&call("Ding0"), &call("Ding255")));
        // There is room again.
        outbox.call(script(3), To::Owner, "Dong".into());
        assert_eq!(drained(&mut outbox, now, true), [call("Dong")]);
    }

    #[test]
    fn what_cannot_go_stays_in_front_and_costs_nothing() {
        let (mut outbox, now) = (Outbox::default(), Instant::now());
        outbox.own(3, ME);
        outbox.state(script(3), vec![1]);
        for _ in 0..100 {
            outbox.drain(now, |_| true, |_| false);
        }
        assert_eq!(outbox.owners().count(), 1);
        assert_eq!(drained(&mut outbox, now, true), [own(3, ME), state(3, &[1])]);
        outbox.own(3, ME);
        outbox.clear();
        assert_eq!(drained(&mut outbox, now, true), []);
    }
}
