//! The names of the players in an instance (ADR 0242): a node announces accounts' ids only, so the hub is asked, on a thread of its own.

use std::collections::HashMap;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy_ecs::prelude::*;
use civbb_hub_client::{Hub, NAMES};
use civbb_protocol::{AccountId, Identity, InstanceId};

use super::Network;

/// After a question that failed, nothing is asked for this long.
const REST: Duration = Duration::from_secs(30);

/// What a question brings.
type Answer = Result<Vec<(Identity, String)>, String>;

/// Asks for the names of these, [`NAMES`] at most; blocks. Who has none is left out.
pub type Ask = Arc<dyn Fn(&[Identity]) -> Answer + Send + Sync>;

/// Asks `hub`, for those in `instance`.
pub fn from_hub(hub: Arc<Hub>, instance: InstanceId) -> Ask {
    Arc::new(move |who| {
        let ids: Vec<_> = who.iter().map(|w| AccountId(w.0)).collect();
        let found = hub.names(instance, &ids).map_err(|e| e.to_string())?;
        Ok(found.into_iter().map(|a| (Identity(a.id.0), a.name)).collect())
    })
}

/// The names learnt in one instance. Nothing goes to disk.
#[derive(Resource)]
pub struct Names {
    ask: Ask,
    /// `None`: the hub knows no name, and is not asked again.
    known: HashMap<Identity, Option<String>>,
    /// The one question that is out: for whom, and its thread.
    asked: Option<(Vec<Identity>, JoinHandle<Answer>)>,
    /// Until when nothing is asked.
    rest: Option<Instant>,
    /// The local player's own name, where the account is known.
    pub(crate) me: Option<String>,
}

impl Names {
    /// Nothing is known yet.
    pub fn new(ask: Ask) -> Names {
        Names {
            ask,
            known: HashMap::new(),
            asked: None,
            rest: None,
            me: None,
        }
    }

    /// The name of `who`, once it is known.
    pub fn of(&self, who: Identity) -> Option<&str> {
        self.known.get(&who)?.as_deref()
    }

    /// Whether the hub has said what it knows of `who`: a name, or none.
    pub(crate) fn settled(&self, who: Identity) -> bool {
        self.known.contains_key(&who)
    }

    /// Takes in the answer that has come, and asks for those of `there` that are new. Never waits.
    pub fn look(&mut self, there: impl Iterator<Item = Identity>) {
        self.look_at(there, Instant::now());
    }

    fn look_at(&mut self, there: impl Iterator<Item = Identity>, now: Instant) {
        if let Some((who, thread)) = self.asked.take_if(|(_, thread)| thread.is_finished()) {
            match thread.join().unwrap_or_else(|_| Err("the question broke off".into())) {
                Ok(found) => {
                    self.known.extend(who.into_iter().map(|w| (w, None)));
                    self.known.extend(found.into_iter().map(|(w, name)| (w, Some(name))));
                }
                Err(e) => {
                    eprintln!("civbb-client: names: {e}");
                    self.rest = Some(now + REST);
                }
            }
        }
        if self.asked.is_some() || self.rest.is_some_and(|until| now < until) {
            return;
        }
        // Runs every frame: nothing is allocated while nobody is new.
        let mut new = there.filter(|w| !self.known.contains_key(w));
        let Some(first) = new.next() else {
            return;
        };
        let who: Vec<_> = std::iter::once(first).chain(new).take(NAMES).collect();
        let (ask, theirs) = (Arc::clone(&self.ask), who.clone());
        self.asked = Some((who, std::thread::spawn(move || ask(&theirs))));
    }
}

pub(crate) fn names_system(net: Res<Network>, mut names: ResMut<Names>) {
    names.look(net.players.values().map(|r| r.who));
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    fn who(n: u8) -> Identity {
        Identity([n; 16])
    }

    /// The questions that were put, and names that answer them: none for an odd id, and a failure while `down`.
    fn hub(down: Arc<Mutex<bool>>) -> (Names, Arc<Mutex<Vec<Vec<Identity>>>>) {
        let put = Arc::new(Mutex::new(Vec::new()));
        let questions = Arc::clone(&put);
        let ask: Ask = Arc::new(move |who| {
            questions.lock().unwrap().push(who.to_vec());
            if *down.lock().unwrap() {
                return Err("down".into());
            }
            let even = who.iter().filter(|w| w.0[0] % 2 == 0);
            Ok(even.map(|w| (*w, format!("n{}", w.0[0]))).collect())
        });
        (Names::new(ask), put)
    }

    /// Looks until no question is out.
    fn settle(names: &mut Names, there: &[Identity], now: Instant) {
        names.look_at(there.iter().copied(), now);
        while names.asked.is_some() {
            std::thread::sleep(Duration::from_millis(1));
            names.look_at(there.iter().copied(), now);
        }
    }

    #[test]
    fn every_id_is_asked_once_in_questions_of_a_hundred() {
        let (mut names, put) = hub(Arc::default());
        let there: Vec<_> = (0..150).map(who).collect();
        let now = Instant::now();
        settle(&mut names, &there, now);
        settle(&mut names, &there, now);
        assert_eq!(*put.lock().unwrap(), [there[..100].to_vec(), there[100..].to_vec()]);
        assert_eq!((names.of(who(2)), names.of(who(120))), (Some("n2"), Some("n120")));
        // Left out of the answer: not asked again.
        assert_eq!(names.of(who(3)), None);
        settle(&mut names, &there[3..4], now);
        assert_eq!(put.lock().unwrap().len(), 2);
    }

    #[test]
    fn after_a_failure_nothing_is_asked_until_the_wait_is_over() {
        let down = Arc::new(Mutex::new(true));
        let (mut names, put) = hub(Arc::clone(&down));
        let now = Instant::now();
        settle(&mut names, &[who(2)], now);
        *down.lock().unwrap() = false;
        settle(&mut names, &[who(2)], now + REST - Duration::from_secs(1));
        assert_eq!((put.lock().unwrap().len(), names.of(who(2))), (1, None));
        settle(&mut names, &[who(2)], now + REST);
        assert_eq!((put.lock().unwrap().len(), names.of(who(2))), (2, Some("n2")));
    }
}
