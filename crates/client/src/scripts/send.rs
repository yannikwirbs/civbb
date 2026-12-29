//! What the scripts' thread gathers after a frame for the others (ADR 0298): owners, states and network events.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use civbb_protocol::script::{Script, To};
use civbb_script_host::{Actor, Frame, Mode, Recipient, Synced};

/// Seconds of frame time between two saves of the continuous scripts.
const EVERY: f32 = 0.2;
/// The time saving may take in one frame; what is left waits for the next.
const SAVING: Duration = Duration::from_millis(5);

/// What the thread gets for one frame.
pub(super) struct Turn {
    pub(super) frame: Frame,
    /// The node shares the scripts with others.
    pub(super) shared: bool,
    /// The node has answered on a new connection.
    pub(super) fresh: bool,
    /// Scripts with a state in `frame` whose object the node says is the player's.
    pub(super) ours: BTreeSet<u32>,
    /// The owners in `frame` that hands made by taking.
    pub(super) took: Vec<(u32, u32)>,
}

impl Turn {
    /// A frame without a node.
    pub(super) fn alone(frame: Frame) -> Self {
        Self {
            frame,
            shared: false,
            fresh: false,
            ours: BTreeSet::new(),
            took: Vec::new(),
        }
    }
}

/// What one frame of the scripts has for the others.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Outgoing {
    /// Object index and number of its owner now.
    pub(super) owners: Vec<(u32, u32)>,
    /// Whether the frame was made while the scripts were shared.
    pub(super) shared: bool,
    pub(super) states: Vec<(Script, Vec<u8>)>,
    pub(super) calls: Vec<(Script, To, String)>,
    /// Network events over the host's limit.
    pub(super) dropped: u64,
}

/// What the thread keeps from frame to frame to know what to send.
#[derive(Default)]
pub(super) struct Sending {
    /// Each script's object.
    objects: BTreeMap<u32, u32>,
    continuous: Vec<u32>,
    /// Frame time since the continuous scripts were last queued.
    since: f32,
    /// Scripts to save, and the same as a set.
    queue: VecDeque<u32>,
    queued: BTreeSet<u32>,
    /// The bytes last sent of each script whose object is the local player's.
    kept: BTreeMap<u32, Vec<u8>>,
    /// Scripts whose sent bytes were forgotten when the object was another's: the node may yet give back an older state
    /// of ours.
    undone: BTreeSet<u32>,
}

fn local(frame: &Frame) -> u32 {
    frame.players.iter().find(|p| p.local).map_or(0, |p| p.number)
}

impl Sending {
    pub(super) fn new(scripts: &[Synced]) -> Self {
        Self {
            objects: scripts.iter().map(|s| (s.script, s.object)).collect(),
            continuous: (scripts.iter())
                .filter(|s| s.mode == Some(Mode::Continuous))
                .map(|s| s.script)
                .collect(),
            ..Self::default()
        }
    }

    fn of(&self, script: u32) -> Option<Script> {
        self.objects.get(&script).map(|&object| Script { object, script })
    }

    /// Runs the frame of `turn` and gathers what it has for the others.
    pub(super) fn run(&mut self, actor: &mut Actor, turn: Turn) -> Outgoing {
        let Turn {
            mut frame,
            shared,
            fresh,
            ours,
            took,
        } = turn;
        let (own, delta) = (local(&frame), frame.delta);
        let mut out = Outgoing {
            shared,
            ..Outgoing::default()
        };
        self.keep_ours(&mut frame, &ours, &mut out);
        actor.update(frame);
        self.taken(&took);
        self.gather(actor, own, delta, shared, fresh, &mut out);
        out
    }

    /// Takes out of `frame` the states of the player's objects, `ours`, whose script it has sent: it has the newer
    /// word, which is sent again if the node's differs. Any other state is loaded, and forgets what was sent if it differs.
    /// The player's state of a script whose sent bytes were forgotten is loaded and sent, once, so that all have it.
    fn keep_ours(&mut self, frame: &mut Frame, ours: &BTreeSet<u32>, out: &mut Outgoing) {
        frame.states.retain(|(script, bytes)| {
            if !ours.contains(script) {
                // The very bytes sent stay known: a node that refuses them gives them back, and they are not sent again.
                if self.kept.get(script).is_some_and(|kept| kept != bytes) {
                    self.kept.remove(script);
                    self.undone.insert(*script);
                }
                return true;
            }
            let Some(of) = self.of(*script) else { return true };
            let Some(kept) = self.kept.get(script) else {
                if self.undone.remove(script) {
                    self.kept.insert(*script, bytes.clone());
                    out.states.push((of, bytes.clone()));
                }
                return true;
            };
            if kept != bytes {
                out.states.push((of, kept.clone()));
            }
            false
        });
    }

    fn enqueue(&mut self, script: u32, first: bool) {
        if self.queued.insert(script) {
            if first {
                self.queue.push_front(script);
            } else {
                self.queue.push_back(script);
            }
        }
    }

    fn gather(&mut self, actor: &mut Actor, own: u32, delta: f32, shared: bool, fresh: bool, out: &mut Outgoing) {
        for script in actor.take_requests().into_iter().rev() {
            self.enqueue(script, true);
        }
        let objects = &self.objects;
        let ours = |actor: &Actor, script: &u32| objects.get(script).is_some_and(|&o| actor.owner(o) == own);
        let undone = &mut self.undone;
        self.kept.retain(|script, _| {
            let still = ours(actor, script);
            if !still {
                undone.insert(*script);
            }
            still
        });
        if shared {
            if fresh {
                // The node may have started anew.
                for (&script, bytes) in &self.kept {
                    if let Some(&object) = objects.get(&script) {
                        out.states.push((Script { object, script }, bytes.clone()));
                    }
                }
            }
            self.since += delta;
            if self.since >= EVERY {
                self.since = 0.0;
                for i in 0..self.continuous.len() {
                    let script = self.continuous[i];
                    if self.objects.get(&script).is_some_and(|&o| actor.owner(o) == own) {
                        self.enqueue(script, false);
                    }
                }
            }
            self.save(actor, own, out);
        }
        out.owners = actor.take_owners();
        self.taken(&out.owners);
        let sends = actor.take_sends();
        if shared {
            out.dropped = sends.dropped;
            out.calls = (sends.list.into_iter())
                .filter_map(|send| {
                    let to = match send.target {
                        Recipient::All | Recipient::Others => To::Others,
                        Recipient::Owner => To::Owner,
                        Recipient::Myself => return None,
                    };
                    Some((self.of(send.script)?, to, send.name))
                })
                .collect();
        }
    }

    /// The scripts have given these objects new owners. Who takes one anew without saving still gets the last owner's
    /// states that are on their way, which count as the player's by then: sent back, they would overwrite a newer one.
    fn taken(&mut self, owners: &[(u32, u32)]) {
        let objects = &self.objects;
        self.undone.retain(|script| {
            objects
                .get(script)
                .is_none_or(|object| owners.iter().all(|(o, _)| o != object))
        });
    }

    /// Saves what is queued, for [`SAVING`] at most.
    fn save(&mut self, actor: &mut Actor, own: u32, out: &mut Outgoing) {
        if self.queue.is_empty() {
            return;
        }
        let start = Instant::now();
        while let Some(script) = self.queue.pop_front() {
            self.queued.remove(&script);
            let Some(of) = self.of(script) else { continue };
            if actor.owner(of.object) != own {
                continue;
            }
            if let Some(bytes) = actor.save(script)
                && self.kept.get(&script) != Some(&bytes)
            {
                self.kept.insert(script, bytes.clone());
                out.states.push((of, bytes));
            }
            if start.elapsed() >= SAVING {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use civbb_format::math::Transform;
    use civbb_script_host::{Event, Host, Limits, Object, Player, Scene};

    use super::*;

    fn turn(events: &[Event], fresh: bool) -> Turn {
        let me = Player {
            number: 1,
            local: true,
            master: true,
            ..Player::default()
        };
        let frame = Frame {
            players: vec![me],
            events: events.iter().map(|&e| (e, 0)).collect(),
            ..Frame::default()
        };
        Turn {
            frame,
            shared: true,
            fresh,
            ours: BTreeSet::new(),
            took: Vec::new(),
        }
    }

    fn started() -> (Actor, Sending) {
        let limits = Limits {
            start_time: Duration::from_secs(60),
            update_time: Duration::from_secs(60),
            ..Limits::default()
        };
        let host = Host::new(limits).expect("a host");
        let wasm = include_bytes!("../../../script-host/tests/data/shared.wasm");
        let loaded = host.load(wasm, None).expect("a module");
        let object = Object {
            parent: None,
            local: Transform::IDENTITY,
            active: true,
        };
        let scene = Scene::new(vec![object]).expect("a scene");
        let mut actor = Actor::new(&host, &loaded, scene, 0).expect("an actor");
        actor.start(turn(&[], false).frame);
        let sending = Sending::new(&actor.scripts());
        (actor, sending)
    }

    #[test]
    fn equal_bytes_are_not_sent_again_but_are_after_a_new_answer() {
        let (mut actor, mut sending) = started();
        let first = sending.run(&mut actor, turn(&[Event::Interact], false));
        let [(of, bytes)] = &first.states[..] else {
            panic!("{first:?}");
        };
        assert_eq!(*of, Script { object: 0, script: 0 });
        // Asked again with nothing changed.
        sending.enqueue(0, true);
        assert_eq!(sending.run(&mut actor, turn(&[], false)).states, []);
        let again = sending.run(&mut actor, turn(&[], true)).states;
        assert_eq!(again, [(*of, bytes.clone())]);
        // The node's older word is not loaded over it, and it is told the newer one.
        let mut old = turn(&[], false);
        old.frame.states = vec![(0, vec![0; bytes.len()])];
        old.ours = BTreeSet::from([0]);
        assert_eq!(sending.run(&mut actor, old).states, [(*of, bytes.clone())]);

        // The object is another's and its word is loaded; the object comes back, and the node gives the own word back.
        let (older, newer) = two_states(&mut actor, &mut sending);
        let mut lost = turn(&[], false);
        lost.frame.players.push(Player {
            number: 2,
            ..Player::default()
        });
        let mut back = turn(&[], false);
        back.frame.players = lost.frame.players.clone();
        lost.frame.owners = vec![(0, 2)];
        lost.frame.states = vec![(0, older.clone())];
        assert_eq!(sending.run(&mut actor, lost).states, []);
        assert_eq!(actor.save(0), Some(older));
        back.frame.owners = vec![(0, 1)];
        back.frame.states = vec![(0, newer.clone())];
        back.ours = BTreeSet::from([0]);
        sending.run(&mut actor, back);
        assert_eq!(actor.save(0), Some(newer));
    }

    /// Two states one after the other, the second one the script's now.
    fn two_states(actor: &mut Actor, sending: &mut Sending) -> (Vec<u8>, Vec<u8>) {
        let [older, newer] = [(); 2].map(|()| {
            sending.run(actor, turn(&[Event::Interact], false));
            actor.save(0).expect("a state")
        });
        assert_ne!(older, newer);
        (older, newer)
    }

    /// A frame in which the object is another's and one in which it is the player's again, with the node's word `back`.
    fn lost_and_back(theirs: &[u8], back: &[u8], split: bool) -> (Vec<Turn>, Turn) {
        let other = Player {
            number: 2,
            ..Player::default()
        };
        let [mut first, mut second, mut own] = [(); 3].map(|()| {
            let mut turn = turn(&[], false);
            turn.frame.players.push(other.clone());
            turn
        });
        first.frame.owners = vec![(0, 2)];
        let lost = if split {
            second.frame.states = vec![(0, theirs.to_vec())];
            vec![first, second]
        } else {
            first.frame.states = vec![(0, theirs.to_vec())];
            vec![first]
        };
        own.frame.owners = vec![(0, 1)];
        own.frame.states = vec![(0, back.to_vec())];
        own.ours = BTreeSet::from([0]);
        (lost, own)
    }

    #[test]
    fn an_older_state_of_ours_that_comes_back_is_sent_once() {
        for split in [false, true] {
            let (mut actor, mut sending) = started();
            let (older, newer) = two_states(&mut actor, &mut sending);
            let (lost, back) = lost_and_back(&older, &newer, split);
            for turn in lost {
                assert_eq!(sending.run(&mut actor, turn).states, []);
            }
            let sent = sending.run(&mut actor, back).states;
            assert_eq!(
                sent,
                [(Script { object: 0, script: 0 }, newer.clone())],
                "split: {split}"
            );
            let (_, back) = lost_and_back(&older, &newer, split);
            assert_eq!(sending.run(&mut actor, back).states, []);
        }
    }

    #[test]
    fn a_state_in_flight_after_taking_is_only_loaded() {
        let (mut actor, mut sending) = started();
        let (older, newer) = two_states(&mut actor, &mut sending);
        let (lost, back) = lost_and_back(&older, &newer, false);
        for turn in lost {
            sending.run(&mut actor, turn);
        }
        sending.taken(&[(0, 1)]);
        assert_eq!(sending.run(&mut actor, back).states, []);
        assert_eq!(actor.save(0), Some(newer));
    }

    #[test]
    fn a_refused_state_is_not_sent_for_ever() {
        let (mut actor, mut sending) = started();
        let (older, _) = two_states(&mut actor, &mut sending);
        for sent in [1, 0] {
            let mut theirs = turn(&[], false);
            theirs.frame.states = vec![(0, older.clone())];
            assert_eq!(sending.run(&mut actor, theirs).states, []);
            sending.enqueue(0, true);
            assert_eq!(sending.run(&mut actor, turn(&[], false)).states.len(), sent);
            assert_eq!(actor.save(0), Some(older.clone()));
        }
    }

    #[test]
    fn a_master_loads_the_state_of_an_owner_it_is_not_told_of_yet() {
        let (mut actor, mut sending) = started();
        let (older, _) = two_states(&mut actor, &mut sending);
        // The scripts take the object for the master's; the node does not say it is this player's.
        let mut theirs = turn(&[], false);
        theirs.frame.states = vec![(0, older.clone())];
        assert_eq!(sending.run(&mut actor, theirs).states, []);
        assert_eq!(actor.save(0), Some(older));
    }
}
