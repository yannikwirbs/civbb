//! Who is where on the nodes, for their friends (ADR 0228) and those who rule an instance (ADR 0249): from what nodes answer to `tidy` and the tokens that were given since. In
//! memory only, so nothing keeps where somebody has been.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use civbb_protocol::token::LIFE;

/// The instances that each account is in.
pub type There = HashMap<String, Vec<String>>;

/// Where an account is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// In these instances, the likeliest first.
    In(Vec<String>),
    /// In none.
    Nowhere,
    /// Its node does not say.
    Unknown,
}

/// What a node said about its instances.
pub enum Said {
    /// Who is there.
    Who(There),
    /// How many are there: it is from before it told who.
    Numbers,
    /// Nothing.
    Nothing,
}

/// What is known of one node.
#[derive(Default)]
struct Node {
    /// It answered the last time, and said who is there.
    answers: bool,
    /// Who was there when it last answered; `None` if it never said.
    there: Option<There>,
    /// Who got a token since, for which instance and until when that counts.
    coming: HashMap<String, BTreeMap<String, Instant>>,
}

/// What is known of all, by the nodes' names.
pub struct Whereabouts(Mutex<BTreeMap<String, Node>>);

impl Whereabouts {
    /// Nothing is known yet.
    pub fn new<'a>(nodes: impl Iterator<Item = &'a str>) -> Whereabouts {
        Whereabouts(Mutex::new(nodes.map(|n| (n.into(), Node::default())).collect()))
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Node>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `who` has a new token for an instance on `node`.
    pub fn coming(&self, node: &str, who: &str, instance: &str, now: Instant) {
        let mut all = self.lock();
        let coming = &mut all.entry(node.into()).or_default().coming;
        (coming.entry(who.into()).or_default()).insert(instance.into(), now + LIFE);
    }

    /// What `node` said when it was asked at `asked`.
    pub fn heard(&self, node: &str, said: Said, asked: Instant) {
        let mut all = self.lock();
        let node = all.entry(node.into()).or_default();
        node.answers = matches!(said, Said::Who(_));
        node.there = match said {
            Said::Who(there) => Some(there),
            Said::Numbers => None,
            Said::Nothing => return,
        };
        // Who came is there from now on, and who didn't in time won't.
        let there = node.there.as_ref();
        node.coming.retain(|who, instances| {
            let came = there.and_then(|t| t.get(who));
            instances.retain(|i, until| *until > asked && !came.is_some_and(|c| c.contains(i)));
            !instances.is_empty()
        });
    }

    /// `node` has removed `who` from one instance or all.
    pub fn removed(&self, node: &str, who: &str, from: Option<&str>) {
        let mut all = self.lock();
        let Some(node) = all.get_mut(node) else { return };
        let stays = |i: &str| from.is_some_and(|from| from != i);
        if let Some(instances) = node.coming.get_mut(who) {
            instances.retain(|i, _| stays(i));
        }
        if let Some(instances) = node.there.as_mut().and_then(|t| t.get_mut(who)) {
            instances.retain(|i| stays(i));
        }
    }

    /// The accounts in `instance`, each once, by what was last heard: whether its node answers now does not matter.
    pub fn inside(&self, instance: &str) -> Vec<String> {
        let all = self.lock();
        let mut found = BTreeSet::new();
        for node in all.values() {
            let coming = node.coming.iter().filter(|(_, i)| i.contains_key(instance));
            found.extend(coming.map(|(who, _)| who));
            let there = node
                .there
                .iter()
                .flatten()
                .filter(|(_, i)| i.iter().any(|i| i == instance));
            found.extend(there.map(|(who, _)| who));
        }
        found.into_iter().cloned().collect()
    }

    /// Where `who` is.
    pub fn of(&self, who: &str) -> Place {
        let (mut places, mut unknown) = (Vec::new(), false);
        for node in self.lock().values() {
            let coming = node.coming.get(who).into_iter().flat_map(|c| c.keys());
            let there = node.there.iter().filter_map(|t| t.get(who)).flatten();
            let mut here = coming.chain(there).cloned().peekable();
            match node.answers {
                true => places.extend(here),
                // Nobody gets in while a node is away, as that takes a token: who was not there still isn't.
                false => unknown |= here.peek().is_some() || node.there.is_none(),
            }
        }
        match (places.is_empty(), unknown) {
            (false, _) => Place::In(places),
            (true, true) => Place::Unknown,
            (true, false) => Place::Nowhere,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn who(all: &[(&str, &str)]) -> Said {
        let mut there = There::new();
        for (who, instance) in all {
            there.entry((*who).into()).or_default().push((*instance).into());
        }
        Said::Who(there)
    }

    fn within(instances: &[&str]) -> Place {
        Place::In(instances.iter().map(|&i| i.into()).collect())
    }

    #[test]
    fn a_token_counts_until_its_node_was_asked_after_its_time() {
        let (all, start) = (Whereabouts::new(["home"].into_iter()), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        assert_eq!(all.of("ben"), Place::Unknown, "nobody asked yet");
        all.heard("home", who(&[("anna", "i")]), at(0));
        assert_eq!((all.of("anna"), all.of("ben")), (within(&["i"]), Place::Nowhere));

        all.coming("home", "ben", "i", at(1));
        assert_eq!(all.of("ben"), within(&["i"]));
        all.heard("home", who(&[]), at(60));
        assert_eq!((all.of("anna"), all.of("ben")), (Place::Nowhere, within(&["i"])));
        all.heard("home", who(&[]), at(61));
        assert_eq!(all.of("ben"), Place::Nowhere, "he never came");

        // Who came and left is gone with the next answer, whatever time the token had left.
        all.coming("home", "ben", "j", at(62));
        all.heard("home", who(&[("ben", "j")]), at(63));
        assert_eq!(all.of("ben"), within(&["j"]));
        all.heard("home", who(&[]), at(64));
        assert_eq!(all.of("ben"), Place::Nowhere);
    }

    #[test]
    fn of_a_node_that_is_away_only_those_are_unknown_who_may_be_there() {
        let (all, now) = (Whereabouts::new(["a", "b"].into_iter()), Instant::now());
        all.heard("a", who(&[("anna", "i")]), now);
        assert_eq!(all.of("cem"), Place::Unknown, "of b nothing was heard");
        assert_eq!(all.of("anna"), within(&["i"]));
        all.heard("b", who(&[("anna", "j")]), now);
        all.coming("a", "ben", "i", now);
        all.heard("a", Said::Nothing, now + 9 * LIFE);
        assert_eq!(all.of("anna"), within(&["j"]));
        assert_eq!(all.of("ben"), Place::Unknown, "he may have come");
        assert_eq!(all.of("cem"), Place::Nowhere);
        // It started anew, and then is one from before nodes told who is there.
        all.heard("a", who(&[]), now + 9 * LIFE);
        assert_eq!(all.of("ben"), Place::Nowhere);
        all.heard("a", Said::Numbers, now);
        assert_eq!((all.of("anna"), all.of("ben")), (within(&["j"]), Place::Unknown));
    }

    #[test]
    fn who_is_in_an_instance() {
        let (all, now) = (Whereabouts::new(["a", "b"].into_iter()), Instant::now());
        all.heard("a", who(&[("anna", "i"), ("ben", "j")]), now);
        all.heard("b", who(&[("cem", "i")]), now);
        all.coming("a", "anna", "i", now);
        all.coming("b", "dora", "i", now);
        all.coming("b", "emil", "j", now);
        assert_eq!(all.inside("i"), ["anna", "cem", "dora"]);
        assert_eq!(all.inside("k"), [""; 0]);
        // What a node said last counts while it is away.
        all.heard("a", Said::Nothing, now);
        all.removed("a", "anna", Some("i"));
        all.removed("b", "dora", None);
        assert_eq!(all.inside("i"), ["cem"]);
    }

    #[test]
    fn who_was_removed_is_gone_from_there() {
        let (all, now) = (Whereabouts::new(["a"].into_iter()), Instant::now());
        all.heard("a", who(&[("anna", "i"), ("anna", "j")]), now);
        all.coming("a", "anna", "i", now);
        assert_eq!(all.of("anna"), within(&["i", "i", "j"]));
        all.removed("a", "anna", Some("i"));
        all.removed("gone", "anna", None);
        assert_eq!(all.of("anna"), within(&["j"]));
        all.coming("a", "anna", "k", now);
        all.removed("a", "anna", None);
        assert_eq!(all.of("anna"), Place::Nowhere);
    }
}
