//! The instances of a node and its capacity (ADR 0157): opening and closing instances, seats for players, and the
//! limits that refuse either.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use civbb_protocol::{AccountId, ClientControl, InstanceId, Refusal};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};

use crate::blocks::{Blocks, List};
use crate::door::Door;
use crate::instance::{self, Event, Guest, PlayerInfo, Rules};
use crate::metrics::Metrics;
use crate::removed::Removed;

/// Events queued for one instance; poses past it are dropped, joins and leaves wait.
const INSTANCE_QUEUE: usize = 1024;

/// What a node takes on at most.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Instances open at once.
    pub instances: usize,
    /// Players in all instances together.
    pub players: usize,
    /// Bytes per second sent, headers included: while more goes out, nobody joins and no instance opens. Those
    /// already in stay, so set it below what the uplink carries.
    pub egress: Option<u64>,
    /// Connections of one address open at once, and new ones at once before they come at a rate (ADR 0251).
    pub connections_per_address: usize,
}

impl Default for Limits {
    /// Eight full instances, about what a Gbit/s of uplink carries (`docs/load-test.md`).
    fn default() -> Self {
        Limits {
            instances: 8,
            players: 8 * crate::MAX_PLAYERS,
            egress: None,
            connections_per_address: 32,
        }
    }
}

/// Why an instance was not opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    /// The id is in use.
    Exists,
    /// The node is at one of its [`Limits`].
    Full,
}

/// An open instance, as the node lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceInfo {
    /// Its id.
    pub instance: InstanceId,
    /// Players in it.
    pub players: usize,
    /// Players it holds at most.
    pub max_players: usize,
}

struct Instance {
    events: mpsc::Sender<Event>,
    players: Arc<AtomicUsize>,
    max_players: usize,
}

/// The players the node still takes, and which it doesn't.
#[derive(Clone)]
pub(crate) struct Seats {
    /// Whom the hub had removed.
    pub removed: Arc<Removed>,
    /// Whom accounts have blocked.
    pub blocks: Arc<Blocks>,
    /// One permit for each.
    free: Arc<Semaphore>,
    egress: Option<u64>,
    metrics: Arc<Metrics>,
}

impl Seats {
    fn egress_left(&self) -> bool {
        self.egress.is_none_or(|most| self.metrics.egress.load(Relaxed) < most)
    }

    /// A player's place on the node until dropped, `None` when the node is full.
    pub fn take(&self) -> Option<OwnedSemaphorePermit> {
        if !self.egress_left() {
            return None;
        }
        self.free.clone().try_acquire_owned().ok()
    }
}

/// The node's instances and what is left of its capacity.
pub struct Manager {
    instances: Mutex<BTreeMap<InstanceId, Instance>>,
    limits: Limits,
    seats: Seats,
    /// Those of every instance, unless one is opened for fewer players.
    pub(crate) rules: Rules,
    /// Checks join tokens, on a node of a hub.
    pub(crate) door: Option<Door>,
    pub(crate) metrics: Arc<Metrics>,
}

impl Manager {
    pub(crate) fn new(mut limits: Limits, rules: Rules, door: Option<Door>) -> Manager {
        limits.players = limits.players.min(Semaphore::MAX_PERMITS);
        let metrics = Arc::<Metrics>::default();
        Manager {
            instances: Mutex::default(),
            seats: Seats {
                removed: Arc::default(),
                blocks: Arc::default(),
                free: Arc::new(Semaphore::new(limits.players)),
                egress: limits.egress,
                metrics: metrics.clone(),
            },
            limits,
            rules,
            door,
            metrics,
        }
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<InstanceId, Instance>> {
        self.instances.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens an instance for `max_players`, or the node's own maximum if that is less or none is given. Must run on
    /// the node's Tokio runtime.
    pub fn open(&self, id: InstanceId, max_players: Option<usize>) -> Result<InstanceInfo, OpenError> {
        let mut instances = self.lock();
        if instances.contains_key(&id) {
            return Err(OpenError::Exists);
        }
        if instances.len() >= self.limits.instances
            || self.seats.free.available_permits() == 0
            || !self.seats.egress_left()
        {
            return Err(OpenError::Full);
        }
        let max_players = max_players.unwrap_or(usize::MAX).min(self.rules.max_players);
        let (events, queue) = mpsc::channel(INSTANCE_QUEUE);
        let players = Arc::new(AtomicUsize::new(0));
        let metrics = self.metrics.clone();
        tokio::spawn(instance::run(
            id,
            Rules {
                max_players,
                ..self.rules.clone()
            },
            queue,
            metrics,
            players.clone(),
            self.seats.clone(),
        ));
        instances.insert(
            id,
            Instance {
                events,
                players,
                max_players,
            },
        );
        Ok(InstanceInfo {
            instance: id,
            players: 0,
            max_players,
        })
    }

    /// Closes an instance: its players are told so and disconnected. `false` if there is none.
    pub async fn close(&self, id: InstanceId) -> bool {
        let removed = self.lock().remove(&id);
        match removed {
            Some(i) => i.events.send(Event::Close).await.is_ok(),
            None => false,
        }
    }

    /// Has `account` leave one instance or all, at once and whether or not its line works. Its seat is gone, and a token that the hub
    /// signed until now lets it in no more, but a new one does (ADR 0223). On a node without a hub nobody has an account.
    pub async fn remove(&self, account: AccountId, from: Option<InstanceId>) {
        let Some(door) = &self.door else { return };
        // First: who is admitted meanwhile either finds this or is there already when the instance hears of it.
        self.seats.removed.add(account, from, door.clock.now());
        let there: Vec<_> = (self.lock().iter())
            .filter(|(id, _)| from.is_none_or(|from| from == **id))
            .map(|(_, i)| i.events.clone())
            .collect();
        for events in there {
            let _ = events.send(Event::Remove { account }).await;
        }
    }

    /// `account` has blocked `accounts` and nobody else, unless a later state is known: `changes` is the hub's count of its changes.
    /// From now on its player and theirs get nothing of each other, in any instance, nor when they come later (ADR 0245). On a
    /// node without a hub nobody has an account.
    pub async fn block(&self, account: AccountId, changes: u64, accounts: BTreeSet<AccountId>) {
        let Some(door) = &self.door else { return };
        // First: who joins meanwhile either finds this or is there already when its instance hears of it.
        let list = List { changes, accounts };
        let list = self.seats.blocks.tell(account, list, door.clock.now());
        let all: Vec<_> = self.lock().values().map(|i| i.events.clone()).collect();
        for events in all {
            let list = list.clone();
            let _ = events.send(Event::Blocks { account, list }).await;
        }
    }

    /// In the instance `id` nobody hears `accounts` from now on, nor when they come later, and everybody else again (ADR 0233), unless
    /// the instance knows a later state: `changes` is the hub's count of its changes, from 1 on.
    pub async fn mute(&self, id: InstanceId, changes: u64, accounts: BTreeSet<AccountId>) {
        if let Some(events) = self.events(id) {
            let _ = events.send(Event::Mute { changes, accounts }).await;
        }
    }

    /// The open instances by id.
    pub fn instances(&self) -> Vec<InstanceInfo> {
        (self.lock().iter())
            .map(|(&instance, i)| InstanceInfo {
                instance,
                players: i.players.load(Relaxed),
                max_players: i.max_players,
            })
            .collect()
    }

    /// The players in an instance, `None` if there is no such instance.
    pub async fn players(&self, id: InstanceId) -> Option<Vec<PlayerInfo>> {
        let (reply, answer) = oneshot::channel();
        self.events(id)?.send(Event::List { reply }).await.ok()?;
        answer.await.ok()
    }

    /// The metrics in Prometheus' text format.
    pub fn metrics(&self) -> String {
        self.metrics.text(
            self.lock().len(),
            self.limits.players - self.seats.free.available_permits(),
        )
    }

    /// Which instance a client may join that asks with `asked`, and as whom.
    pub(crate) fn admit(&self, asked: &ClientControl) -> Result<(InstanceId, Guest), Refusal> {
        match (asked, &self.door) {
            (&ClientControl::Join { instance, key }, door) => {
                let guest = Guest {
                    key,
                    account: None,
                    expires: 0,
                    new: door.is_none(),
                };
                Ok((instance, guest))
            }
            (&ClientControl::Enter { ref token, key }, Some(door)) => {
                let claims = door.admit(token).ok_or(Refusal::Token)?;
                let guest = Guest {
                    key,
                    account: Some(claims.account),
                    expires: claims.expires,
                    new: true,
                };
                Ok((claims.instance, guest))
            }
            _ => Err(Refusal::Denied),
        }
    }

    /// The queue of an instance's actor.
    pub(crate) fn events(&self, id: InstanceId) -> Option<mpsc::Sender<Event>> {
        self.lock().get(&id).map(|i| i.events.clone())
    }

    /// Connections the node accepts: its players and some more, to be told that it is full.
    pub(crate) fn connections(&self) -> usize {
        const SPARE: usize = 64;
        self.limits.players.saturating_add(SPARE)
    }
}

/// Keeps [`Metrics::egress`] up to date from the bytes the connections count once a second.
pub(crate) async fn watch_egress(metrics: Arc<Metrics>) {
    const WINDOW: u64 = 3;
    let mut before = 0;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(WINDOW)).await;
        let sent = metrics.sent.load(Relaxed);
        metrics.egress.store((sent - before) / WINDOW, Relaxed);
        before = sent;
    }
}
