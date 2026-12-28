//! Synced fields, network events and new owners between a module and its host (ADRs 0295, 0297).

use std::collections::HashSet;

use wasmtime::{Instance, Store, TypedFunc, WasmParams, WasmResults};

use crate::Error;
use crate::actor::{Actor, Ctx};
use crate::players::Players;

/// Scripts a module may have; more are not looked at.
const SCRIPTS: i32 = 4096;
/// Bytes of one script's state.
pub(crate) const STATE_BYTES: usize = 8192;
/// UTF-16 units of a network event's name.
pub(crate) const EVENT_UNITS: usize = 256;
/// Network events a module may send in one frame.
const SENDS: usize = 256;

/// How a script's synced fields go to the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// All the time.
    Continuous,
    /// When the script asks for it.
    Manual,
}

/// A script on an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Synced {
    /// Its number.
    pub script: u32,
    /// The index of its object.
    pub object: u32,
    /// How its fields are synced; `None` if they are not.
    pub mode: Option<Mode>,
}

/// Whom a network event is for. The numbers are part of the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recipient {
    /// Everybody.
    All = 0,
    /// The owner of the script's object.
    Owner = 1,
    /// Everybody but the sender.
    Others = 2,
    /// The sender.
    Myself = 3,
}

impl Recipient {
    pub(crate) fn from_number(number: i32) -> Option<Self> {
        [Self::All, Self::Owner, Self::Others, Self::Myself]
            .into_iter()
            .find(|&t| t as i32 == number)
    }
}

/// A network event for somebody else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Send {
    /// The number of the script that sent it.
    pub script: u32,
    /// Whom it is for.
    pub target: Recipient,
    /// The method's name.
    pub name: String,
}

/// What the module sent since the last [`Actor::take_sends`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sends {
    /// What goes to somebody else, in order.
    pub list: Vec<Send>,
    /// How many more were over the limit.
    pub dropped: u64,
}

/// Which call of the module runs, with what it may hand over or fetch.
#[derive(Default)]
pub(crate) enum Within {
    #[default]
    Nothing,
    /// The bytes `save` has given.
    Save(Option<Vec<u8>>),
    /// The state's bytes.
    Load(Vec<u8>),
    /// The name as UTF-16 units.
    Receive(Vec<u8>),
}

/// What lives across frames of syncing.
#[derive(Default)]
pub(crate) struct Syncing {
    pub within: Within,
    /// Each script's object, by the script's number.
    scripts: Vec<Option<u32>>,
    listed: bool,
    /// Each object with a script and the owner the module knows, if it wants to hear of new ones.
    told: Vec<(u32, u32)>,
    requests: Vec<u32>,
    requested: HashSet<u32>,
    sends: Sends,
    /// Network events sent this frame.
    sent: usize,
    /// Those that come back in the next one.
    back: Vec<(u32, String)>,
}

impl Syncing {
    pub(crate) fn request(&mut self, script: u32) {
        if (script as usize) < self.scripts.len() && self.requested.insert(script) {
            self.requests.push(script);
        }
    }

    /// A network event of a script; ignored for a number that is no script.
    pub(crate) fn send(&mut self, players: &Players, script: u32, target: Recipient, name: String) {
        let Some(&object) = self.scripts.get(script as usize) else {
            return;
        };
        if self.sent >= SENDS {
            self.sends.dropped += 1;
            return;
        }
        self.sent += 1;
        // Without an object or with nobody there is no owner: it is as if it were ours.
        let owner = object.map_or(0, |o| players.owner(o));
        let ours = owner == 0 || players.get(owner).is_some_and(|p| p.local);
        let comes_back = match target {
            Recipient::All | Recipient::Myself => true,
            Recipient::Owner => ours,
            Recipient::Others => false,
        };
        let goes_out = match target {
            Recipient::All | Recipient::Others => true,
            Recipient::Owner => !ours,
            Recipient::Myself => false,
        };
        if comes_back {
            self.back.push((script, name.clone()));
        }
        if goes_out {
            // Not taken for long, the list stays as long as one frame's.
            if self.sends.list.len() < SENDS {
                self.sends.list.push(Send { script, target, name });
            } else {
                self.sends.dropped += 1;
            }
        }
    }

    /// Starts a frame's count; what was sent to oneself until now.
    pub(crate) fn new_frame(&mut self) -> Vec<(u32, String)> {
        self.sent = 0;
        std::mem::take(&mut self.back)
    }

    /// The objects whose owner is another than the last time, with the owner now. Nobody before or after is no news.
    pub(crate) fn new_owners(&mut self, players: &Players) -> Vec<(u32, u32)> {
        let master = players.master();
        let mut news = Vec::new();
        for (object, told) in &mut self.told {
            let now = players.owner_or(*object, master);
            if now != *told && now != 0 && *told != 0 {
                news.push((*object, now));
            }
            *told = now;
        }
        news
    }
}

/// The module's exports for syncing, each of which may be missing.
pub(crate) struct Exports {
    scripts: Option<TypedFunc<(), i32>>,
    object_of: Option<TypedFunc<i32, i32>>,
    sync: Option<TypedFunc<i32, i32>>,
    save: Option<TypedFunc<i32, ()>>,
    load: Option<TypedFunc<(i32, i32), ()>>,
    receive: Option<TypedFunc<(i32, i32), ()>>,
    owned: Option<TypedFunc<(i32, i32), ()>>,
}

impl Exports {
    pub(crate) fn of(instance: &Instance, store: &mut Store<Ctx>) -> Result<Self, Error> {
        fn get<P: WasmParams, R: WasmResults>(
            instance: &Instance,
            store: &mut Store<Ctx>,
            name: &str,
        ) -> Result<Option<TypedFunc<P, R>>, Error> {
            instance
                .get_func(&mut *store, name)
                .map(|f| f.typed::<P, R>(&*store))
                .transpose()
                .map_err(|e| Error(format!("{e:#}")))
        }
        Ok(Self {
            scripts: get(instance, store, "scripts")?,
            object_of: get(instance, store, "object_of")?,
            sync: get(instance, store, "sync")?,
            save: get(instance, store, "save")?,
            load: get(instance, store, "load")?,
            receive: get(instance, store, "receive")?,
            owned: get(instance, store, "owned")?,
        })
    }
}

impl Actor {
    /// Asks the module for its scripts and their objects, once. False once stopped.
    pub(crate) fn list(&mut self) -> bool {
        if self.stopped.is_none() && !std::mem::replace(&mut self.store.data_mut().sync.listed, true) {
            let list = self.aside(|actor| {
                let count = actor.run(actor.exports.scripts.clone(), ()).unwrap_or(0);
                let mut list = Vec::new();
                for script in 0..count.clamp(0, SCRIPTS) {
                    if actor.stopped.is_some() {
                        break;
                    }
                    let handle = actor.run(actor.exports.object_of.clone(), script).unwrap_or(0);
                    let object = u32::try_from(handle).ok().and_then(|h| h.checked_sub(1));
                    list.push(object.filter(|&o| (o as usize) < actor.scene().len()));
                }
                list
            });
            let wants_owners = self.exports.owned.is_some();
            let sync = &mut self.store.data_mut().sync;
            sync.scripts = list.unwrap_or_default();
            if wants_owners {
                let mut seen = HashSet::new();
                let objects = sync.scripts.iter().flatten().filter(|&&o| seen.insert(o));
                sync.told = objects.map(|&o| (o, 0)).collect();
            }
        }
        self.stopped.is_none()
    }

    /// The scripts that are on an object, with how each is synced. Runs within the limits of an update; empty once
    /// stopped.
    pub fn scripts(&mut self) -> Vec<Synced> {
        if !self.list() {
            return Vec::new();
        }
        let scripts: Vec<(u32, u32)> = (0..)
            .zip(&self.store.data().sync.scripts)
            .filter_map(|(script, object)| Some((script, (*object)?)))
            .collect();
        let synced = self.aside(|actor| {
            let mut synced = Vec::new();
            for (script, object) in scripts {
                let mode = actor.run(actor.exports.sync.clone(), script as i32);
                if actor.stopped.is_some() {
                    break;
                }
                let mode = match mode {
                    Some(1) => Some(Mode::Continuous),
                    Some(2) => Some(Mode::Manual),
                    _ => None,
                };
                synced.push(Synced { script, object, mode });
            }
            synced
        });
        synced.filter(|_| self.stopped.is_none()).unwrap_or_default()
    }

    /// The bytes of a script's synced fields. `None` if the module gave none, for a number that is no script and once
    /// stopped. Runs within the limits of an update.
    pub fn save(&mut self, script: u32) -> Option<Vec<u8>> {
        if !self.list() || script as usize >= self.store.data().sync.scripts.len() {
            return None;
        }
        self.store.data_mut().sync.within = Within::Save(None);
        self.aside(|actor| actor.run(actor.exports.save.clone(), script as i32));
        match std::mem::take(&mut self.store.data_mut().sync.within) {
            Within::Save(bytes) if self.stopped.is_none() => bytes,
            _ => None,
        }
    }

    /// The scripts that asked for their state to be sent since the last call, each once.
    pub fn take_requests(&mut self) -> Vec<u32> {
        let sync = &mut self.store.data_mut().sync;
        sync.requested.clear();
        std::mem::take(&mut sync.requests)
    }

    /// The network events for others since the last call. Those for this player the next `update` delivers itself.
    pub fn take_sends(&mut self) -> Sends {
        std::mem::take(&mut self.store.data_mut().sync.sends)
    }

    /// Runs `owned` for what has a new owner.
    pub(crate) fn tell_owners(&mut self) {
        let ctx = self.store.data_mut();
        for (object, owner) in ctx.sync.new_owners(&ctx.players) {
            if self.stopped.is_none() {
                self.run(self.exports.owned.clone(), (object as i32 + 1, owner as i32));
            }
        }
    }

    /// Runs `load` for each state.
    pub(crate) fn load_states(&mut self, states: Vec<(u32, Vec<u8>)>) {
        for (script, bytes) in states {
            if bytes.len() <= STATE_BYTES {
                let len = bytes.len();
                self.hand(self.exports.load.clone(), script, len, Within::Load(bytes));
            }
        }
    }

    /// Runs `receive` for each network event.
    pub(crate) fn receive(&mut self, events: impl Iterator<Item = (u32, String)>) {
        for (script, name) in events {
            let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let len = units.len() / 2;
            if len <= EVENT_UNITS {
                self.hand(self.exports.receive.clone(), script, len, Within::Receive(units));
            }
        }
    }

    /// Calls `function(script, len)` with `within` for it to fetch.
    fn hand(&mut self, function: Option<TypedFunc<(i32, i32), ()>>, script: u32, len: usize, within: Within) {
        if self.stopped.is_some() || script as usize >= self.store.data().sync.scripts.len() {
            return;
        }
        self.store.data_mut().sync.within = within;
        self.run(function, (script as i32, len as i32));
        self.store.data_mut().sync.within = Within::Nothing;
    }
}
