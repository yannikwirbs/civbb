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
        } = turn;
        let (own, delta) = (local(&frame), frame.delta);
        let mut out = Outgoing {
            shared,
            ..Outgoing::default()
        };
        self.keep_ours(actor, &mut frame, own, &mut out);
        actor.update(frame);
        self.gather(actor, own, delta, shared, fresh, &mut out);
        out
    }

    /// Takes out of `frame` the states of objects that stay the player's and whose script it has sent: it has the newer
    /// word, which is sent again if the node's differs.
    fn keep_ours(&mut self, actor: &Actor, frame: &mut Frame, own: u32, out: &mut Outgoing) {
        if frame.states.is_empty() {
            return;
        }
        let master = frame.players.iter().find(|p| p.master).map_or(0, |p| p.number);
        let owners = &frame.owners;
        frame.states.retain(|(script, bytes)| {
            let (Some(of), Some(kept)) = (self.of(*script), self.kept.get(script)) else {
                return true;
            };
            let owner = match owners.iter().rfind(|(object, _)| *object == of.object) {
                Some(&(_, 0)) => master,
                Some(&(_, number)) => number,
                None => actor.owner(of.object),
            };
            if owner != own {
                return true;
            }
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
        self.kept.retain(|script, _| ours(actor, script));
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
        }
    }

    #[test]
    fn equal_bytes_are_not_sent_again_but_are_after_a_new_answer() {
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
        let mut sending = Sending::new(&actor.scripts());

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
        assert_eq!(sending.run(&mut actor, old).states, [(*of, bytes.clone())]);
    }
}
