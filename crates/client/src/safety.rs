//! What a player does alone against others (ADR 0246): hiding one avatar, "Friends only", and who may touch the contacts of
//! the own avatar. Neither the node nor the hub has to agree; the hub only says who the friends are.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy_ecs::prelude::*;
use civbb_hub_client::{Hub, State};
use civbb_protocol::{AccountId, Identity, PlayerId};
use serde::{Deserialize, Serialize};

use crate::net::{Network, Remote, names};

/// How long an answer about the friends holds.
const AGAIN: Duration = Duration::from_secs(60);
/// After a question that failed, the next one comes this much later.
const REST: Duration = Duration::from_secs(30);

/// Whose senders may affect the own avatar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    /// Everybody in the instance.
    #[default]
    Everyone,
    /// The friends only.
    Friends,
    /// Only the player itself.
    Nobody,
}

/// Asks for the friends; blocks.
pub type Ask = Arc<dyn Fn() -> Result<Vec<Identity>, String> + Send + Sync>;

/// Blocks an account at the hub; blocks.
pub type Block = Arc<dyn Fn(Identity) -> Result<(), String> + Send + Sync>;

/// What an instance's hub says about the other players, and does to them.
pub struct People {
    /// Their names.
    pub names: names::Ask,
    /// Who of them is a friend.
    pub friends: Ask,
    /// Blocking one of them (ADR 0245).
    pub block: Block,
}

/// Blocks at `hub`.
pub fn blocker(hub: Arc<Hub>) -> Block {
    Arc::new(move |who| hub.block(AccountId(who.0)).map_err(|e| e.to_string()))
}

/// Asks `hub` for the friends.
pub fn from_hub(hub: Arc<Hub>) -> Ask {
    Arc::new(move || {
        let all = hub.friends().map_err(|e| e.to_string())?;
        let friends = all.into_iter().filter(|f| f.state == State::Friends);
        Ok(friends.map(|f| Identity(f.account.id.0)).collect())
    })
}

/// What the player set against others, and who of those there is a friend.
#[derive(Resource, Default)]
pub struct Safety {
    /// "Friends only": who is not a friend is neither seen nor heard.
    pub friends_only: bool,
    /// Whose senders may affect the own avatar.
    pub contacts: Who,
    hidden: HashSet<Identity>,
    /// Nobody until an answer is here.
    friends: HashSet<Identity>,
    /// The players there who are not friends.
    strangers: HashSet<PlayerId>,
    ask: Option<Ask>,
    /// The one question that is out.
    asked: Option<JoinHandle<Result<Vec<Identity>, String>>>,
    /// When the next one is due; `None`: now.
    next: Option<Instant>,
    block: Option<Block>,
    /// The blocks that are out.
    blocking: Vec<(Identity, JoinHandle<Result<(), String>>)>,
    /// Whose block failed.
    refused: HashSet<Identity>,
}

impl Safety {
    /// Learns the friends from `ask` from now on.
    pub fn ask(&mut self, ask: Ask) {
        (self.ask, self.next) = (Some(ask), None);
    }

    /// Blocks with `block` from now on.
    pub fn blocks_with(&mut self, block: Block) {
        self.block = Some(block);
    }

    /// Whether there is a way to block.
    pub fn can_block(&self) -> bool {
        self.block.is_some()
    }

    /// Blocks `who`, unless that is being done. The node parts the two (ADR 0245); nothing is hidden here.
    pub fn block(&mut self, who: Identity) {
        if let Some(block) = &self.block
            && !self.blocking(who)
        {
            let block = Arc::clone(block);
            self.refused.remove(&who);
            self.blocking.push((who, std::thread::spawn(move || block(who))));
        }
    }

    /// Whether the block of `who` is out.
    pub fn blocking(&self, who: Identity) -> bool {
        self.blocking.iter().any(|(w, _)| *w == who)
    }

    /// Whether the last block of `who` failed.
    pub fn refused(&self, who: Identity) -> bool {
        self.refused.contains(&who)
    }

    /// Hides the avatar of `who`, or shows it again.
    pub fn hide(&mut self, who: Identity, hidden: bool) {
        if hidden {
            self.hidden.insert(who);
        } else {
            self.hidden.remove(&who);
        }
    }

    /// Whether the avatar of `who` is hidden.
    pub fn hides(&self, who: Identity) -> bool {
        self.hidden.contains(&who)
    }

    /// Whether `player` is neither seen nor heard.
    pub fn unseen(&self, player: PlayerId) -> bool {
        self.friends_only && self.strangers.contains(&player)
    }

    /// Whether the senders of `player` may affect the own avatar.
    pub fn touches(&self, player: PlayerId) -> bool {
        match self.contacts {
            Who::Everyone => true,
            Who::Friends => !self.strangers.contains(&player),
            Who::Nobody => false,
        }
    }

    /// Takes in the answer that has come, asks again when it is time, and notes who of `players` is a stranger. Never waits.
    fn look_at(&mut self, players: &BTreeMap<PlayerId, Remote>, now: Instant) {
        if let Some(thread) = self.asked.take_if(|thread| thread.is_finished()) {
            match thread.join().unwrap_or_else(|_| Err("the question broke off".into())) {
                Ok(found) => {
                    self.friends = found.into_iter().collect();
                    self.next = Some(now + AGAIN);
                }
                Err(e) => {
                    eprintln!("civbb-client: friends: {e}");
                    self.next = Some(now + REST);
                }
            }
        }
        while let Some(done) = self.blocking.iter().position(|(_, thread)| thread.is_finished()) {
            let (who, thread) = self.blocking.swap_remove(done);
            match thread.join().unwrap_or_else(|_| Err("it broke off".into())) {
                Ok(()) => _ = self.friends.remove(&who),
                Err(e) => {
                    eprintln!("civbb-client: block: {e}");
                    self.refused.insert(who);
                }
            }
        }
        if let Some(ask) = &self.ask
            && self.asked.is_none()
            && self.next.is_none_or(|at| now >= at)
        {
            let ask = Arc::clone(ask);
            self.asked = Some(std::thread::spawn(move || ask()));
        }
        // In place, so that a frame allocates nothing.
        self.strangers.clear();
        let strangers = players.iter().filter(|(_, r)| !self.friends.contains(&r.who));
        self.strangers.extend(strangers.map(|(&p, _)| p));
    }
}

/// The system of `NetworkApply` after the network's.
pub(crate) fn safety_system(net: Res<Network>, mut safety: ResMut<Safety>) {
    safety.look_at(&net.players, Instant::now());
}

/// Flips "Friends only", where there are others.
pub(crate) fn panic_button(world: &mut World) {
    if let Some(mut safety) = world.get_resource_mut::<Safety>() {
        safety.friends_only = !safety.friends_only;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use civbb_core::math::Pose;
    use civbb_format::dynamics::{ContactShape, ReceiverKind};
    use civbb_format::state::{Entry, EntryKind};

    use super::*;
    use crate::frame::Runtime;
    use crate::package::Package;
    use crate::player::Player;

    fn who(n: u8) -> Identity {
        Identity([n; 16])
    }

    /// Looks until the answer to the question that is out is in.
    fn answered(safety: &mut Safety, players: &BTreeMap<PlayerId, Remote>, now: Instant) {
        while safety.asked.as_ref().is_some_and(|t| !t.is_finished()) {
            std::thread::yield_now();
        }
        safety.look_at(players, now);
    }

    #[test]
    fn a_block_is_sent_once_and_a_failed_one_again() {
        let (answer, answers) = std::sync::mpsc::channel::<Result<(), String>>();
        let (answers, sent) = (Mutex::new(answers), Arc::new(Mutex::new(Vec::new())));
        let log = Arc::clone(&sent);
        let mut safety = Safety::default();
        safety.block(who(2));
        assert!(!safety.can_block() && !safety.blocking(who(2)));
        safety.blocks_with(Arc::new(move |who| {
            log.lock().expect("log").push(who);
            answers.lock().expect("one at a time").recv().expect("an answer")
        }));
        safety.friends = HashSet::from([who(2), who(3)]);
        let done = |safety: &mut Safety, result| {
            answer.send(result).expect("asked");
            while !safety.blocking.iter().all(|(_, t)| t.is_finished()) {
                std::thread::yield_now();
            }
            safety.look_at(&BTreeMap::new(), Instant::now());
        };
        safety.block(who(2));
        safety.block(who(2));
        safety.look_at(&BTreeMap::new(), Instant::now());
        assert!(safety.blocking(who(2)) && !safety.refused(who(2)));
        done(&mut safety, Err("gone".into()));
        assert!(!safety.blocking(who(2)) && safety.refused(who(2)) && safety.friends.contains(&who(2)));
        safety.block(who(2));
        assert!(safety.blocking(who(2)) && !safety.refused(who(2)));
        done(&mut safety, Ok(()));
        assert!(!safety.blocking(who(2)) && !safety.refused(who(2)));
        assert_eq!(safety.friends, HashSet::from([who(3)]));
        assert_eq!(*sent.lock().expect("log"), [who(2), who(2)]);
    }

    #[test]
    fn the_friends_are_asked_again_and_a_failure_keeps_the_last_answer() {
        type Answers = Mutex<Vec<Result<Vec<Identity>, String>>>;
        let answers: Arc<Answers> = Arc::new(Mutex::new(vec![Ok(vec![who(2)]), Err("gone".into()), Ok(vec![who(1)])]));
        let left = Arc::clone(&answers);
        let mut safety = Safety {
            friends_only: true,
            ..Safety::default()
        };
        safety.ask(Arc::new(move || {
            answers.lock().expect("one at a time").pop().expect("an answer")
        }));
        let remote = |n: u8| {
            (
                PlayerId(n.into()),
                Remote {
                    who: who(n),
                    ..Remote::default()
                },
            )
        };
        let players = BTreeMap::from([remote(1), remote(2)]);
        let unseen = |s: &Safety| [1, 2].map(|p| s.unseen(PlayerId(p)));
        let (start, s) = (Instant::now(), Duration::from_secs);
        safety.look_at(&players, start);
        assert_eq!(unseen(&safety), [true, true], "nobody is a friend before the answer");
        answered(&mut safety, &players, start);
        assert_eq!(unseen(&safety), [false, true]);
        safety.look_at(&players, start + s(59));
        assert!(safety.asked.is_none());
        safety.look_at(&players, start + s(60));
        assert!(safety.asked.is_some());
        answered(&mut safety, &players, start + s(60));
        assert_eq!(unseen(&safety), [false, true], "the last answer stays");
        safety.look_at(&players, start + s(89));
        assert!(safety.asked.is_none());
        safety.look_at(&players, start + s(90));
        answered(&mut safety, &players, start + s(90));
        assert_eq!(unseen(&safety), [true, false]);
        assert!(left.lock().expect("free").is_empty());
    }

    #[test]
    fn only_whom_i_let_touch_my_contacts() {
        let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
        let entry = avatar.state.entries.len() as u32;
        avatar.state.entries.push(Entry::new("touched", EntryKind::Float, 0.0));
        // A receiver for itself and others, and a sender in the middle of it.
        let receiver = &mut avatar.contacts.receivers[0];
        (receiver.allow_self, receiver.allow_others, receiver.kind) = (false, true, ReceiverKind::Proximity);
        receiver.parameter = Some(entry);
        receiver.volume.shape = ContactShape::Sphere { radius: 0.1 };
        let sender = &mut avatar.contacts.senders[0].volume;
        *sender = receiver.volume.clone();
        sender.shape = ContactShape::Sphere { radius: 0.0 };
        let package = Package::new(avatar, Vec::new());

        let remote = |p: u64| (1 << 32) | p;
        // Who sends, to whose avatar: whether it is felt.
        let felt = |contacts: Who, receiver: u64, sender: u64| {
            let mut runtime = Runtime::default();
            runtime.add_player();
            let a = runtime.spawn_package(&package, receiver, true, Pose::IDENTITY);
            runtime.spawn_package(&package, sender, false, Pose::IDENTITY);
            let own = if receiver == 0 { a } else { Entity::PLACEHOLDER };
            runtime.world.resource_mut::<Player>().island = Some(own);
            let strangers = HashSet::from([PlayerId(7)]);
            runtime.world.insert_resource(Safety {
                contacts,
                strangers,
                ..Safety::default()
            });
            for _ in 0..3 {
                runtime.step(1.0 / 90.0);
            }
            runtime.islands()[0].contact_values()[0] > 0.0
        };
        let (friend, stranger) = (remote(5), remote(7));
        // A thing's island is none of a player.
        let thing = 2 << 32;
        for (contacts, friends, strangers) in [
            (Who::Everyone, true, true),
            (Who::Friends, true, false),
            (Who::Nobody, false, false),
        ] {
            let both = [felt(contacts, 0, friend), felt(contacts, 0, stranger)];
            assert_eq!(both, [friends, strangers], "{contacts:?}");
            assert!(felt(contacts, 0, thing), "{contacts:?}");
            assert!(felt(contacts, friend, stranger), "others' receivers, {contacts:?}");
        }
    }
}
