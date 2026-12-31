//! The scripts' side of the network (ADR 0298): what goes into a frame of them and what waits to be sent.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use civbb_protocol::PlayerId;
use civbb_protocol::script::{SOMEBODY, Script, UNSHARED_MODULE};
use civbb_script_host::{Frame, Synced};

use super::outbox::Outbox;
use super::send::{Outgoing, Turn};
use crate::net::{Network, Status};

/// What lives across frames between the scripts and the node.
pub(super) struct Wire {
    /// The BLAKE3 of the module.
    module: [u8; 32],
    /// Each script's object.
    objects: BTreeMap<u32, u32>,
    /// What the node is to be told of the module, once it is loaded.
    naming: Option<[u8; 32]>,
    outbox: Outbox,
    /// The local player's id at the last join, and the [`Link::numbering`](crate::net::Link::numbering) of then.
    you: Option<PlayerId>,
    numbering: u32,
    /// The frame the scripts have was made under another id.
    stale: bool,
    /// Objects given away while nothing was shared.
    alone: BTreeSet<u32>,
    /// Objects given away without asking the node: its table may not name them.
    unsent: BTreeSet<u32>,
    /// Objects whose owner the scripts haven't been told of yet.
    unknown: BTreeSet<u32>,
}

/// Whether the node shares the scripts with others, or did when the line was lost.
fn shared(net: &Network) -> bool {
    !matches!(net.status, Status::Ended(_)) && net.shared.answer().is_some_and(|a| a.shared)
}

/// The number scripts know `player` by.
fn number(player: PlayerId) -> u32 {
    u32::from(player.0) + 1
}

impl Wire {
    pub(super) fn new(module: [u8; 32]) -> Self {
        Self {
            module,
            objects: BTreeMap::new(),
            naming: None,
            outbox: Outbox::default(),
            you: None,
            numbering: 0,
            stale: false,
            alone: BTreeSet::new(),
            unsent: BTreeSet::new(),
            unknown: BTreeSet::new(),
        }
    }

    /// The module is loaded and has these scripts.
    pub(super) fn ready(&mut self, scripts: &[Synced]) {
        self.objects = scripts.iter().map(|s| (s.script, s.object)).collect();
        self.naming = Some(if self.shares() { self.module } else { UNSHARED_MODULE });
    }

    /// Whether there is anything to share.
    pub(super) fn shares(&self) -> bool {
        !self.objects.is_empty()
    }

    /// Looks at the connection once a frame: names the module, and forgets what waits under an earlier id.
    pub(super) fn look(&mut self, net: &mut Network) {
        // A module that shares nothing is named too, as zeros: the node lets floors that scripts move carry players up
        // (ADR 0309, 0313).
        if let Some(module) = self.naming.take() {
            net.share(module);
        }
        if let Status::Joined(you) = net.status {
            let before = self.you.replace(you);
            // A node that started anew numbers its players anew.
            let numbering = std::mem::replace(&mut self.numbering, net.numbering());
            if before.is_some_and(|before| before != you || numbering != self.numbering) {
                self.outbox.clear();
                self.stale = true;
                net.shared.renumbered();
            }
        }
    }

    /// Puts what the node says into `frame`, which goes out in the turn this returns.
    pub(super) fn arrive(&mut self, net: &mut Network, mut frame: Frame) -> Turn {
        let mut ours = BTreeSet::new();
        self.stale = false;
        let shared = shared(net);
        if shared && net.shared.fresh() {
            // What the node never answered may have been lost with the line.
            for own in net.shared.unheard() {
                if self.you == Some(own.player) || net.players.contains_key(&own.player) {
                    self.outbox.first(own);
                }
            }
            // A new join forgot them, and they will still be sent.
            for own in self.outbox.owners() {
                net.shared.own(own.object, own.player);
            }
        }
        let news = net.shared.take();
        if !shared {
            return Turn {
                frame,
                shared,
                fresh: false,
                ours,
                took: Vec::new(),
            };
        }
        let players = &frame.players;
        let there = |player: PlayerId| players.iter().any(|p| p.number == number(player));
        if news.fresh {
            // What the node was never asked for is the master's again, as what was given away alone is: the table is new,
            // also where the numbers are the old ones.
            self.alone.append(&mut self.unsent);
            for object in std::mem::take(&mut self.alone) {
                if !news.owners.iter().any(|&(named, _)| named == object) {
                    frame.owners.push((object, 0));
                }
            }
        }
        for (object, owner) in news.owners {
            self.unknown.remove(&object);
            let owner = match owner.filter(|&p| p != SOMEBODY) {
                Some(player) if there(player) => number(player),
                Some(_) => {
                    self.unknown.insert(object);
                    0
                }
                None => 0,
            };
            frame.owners.push((object, owner));
        }
        let master = net.shared.answer().map(|a| a.master);
        self.unknown.retain(|&object| {
            let owner = net.shared.owner(object).filter(|&p| p != SOMEBODY && Some(p) != master);
            match owner {
                Some(player) if there(player) => {
                    frame.owners.push((object, number(player)));
                    false
                }
                owner => owner.is_some(),
            }
        });
        let known = |of: Script| self.objects.get(&of.script) == Some(&of.object);
        for state in news.states.into_iter().filter(|s| known(s.of)) {
            if self.you.is_some() && net.shared.owner(state.of.object) == self.you {
                ours.insert(state.of.script);
            }
            frame.states.push((state.of.script, state.bytes));
        }
        let calls = news.calls.into_iter().filter(|(of, _)| known(*of));
        frame.received.extend(calls.map(|(of, name)| (of.script, name)));
        Turn {
            frame,
            shared,
            fresh: news.fresh,
            ours,
            took: Vec::new(),
        }
    }

    /// Takes what a frame of the scripts had for the others.
    pub(super) fn leave(&mut self, out: Outgoing, net: &mut Network) {
        if self.stale {
            return;
        }
        for (object, owner) in out.owners {
            let player = owner.checked_sub(1).and_then(|id| u16::try_from(id).ok()).map(PlayerId);
            self.gave(object, player, out.shared, net);
        }
        for (of, bytes) in out.states {
            self.outbox.state(of, bytes);
        }
        for (of, to, name) in out.calls {
            self.outbox.call(of, to, name);
        }
        if out.dropped > 0 {
            self.outbox.dropped("network events");
        }
    }

    /// A hand has taken `object` in the frame that goes out now: it is the local player's.
    pub(super) fn took(&mut self, object: u32, shared: bool, net: &mut Network) {
        self.gave(object, self.you, shared, net);
    }

    /// Whether the node says that `object` is another's.
    pub(super) fn another_has(&self, object: u32, net: &Network) -> bool {
        // A table that has just come does not have what is about to be said again.
        let owner = net.shared.owner(object);
        shared(net) && !net.shared.fresh() && owner.is_some_and(|owner| Some(owner) != self.you)
    }

    /// `object` is `player`'s by what happened here, in a frame made while the scripts were `shared` or not.
    fn gave(&mut self, object: u32, player: Option<PlayerId>, shared: bool, net: &mut Network) {
        self.unknown.remove(&object);
        if !shared {
            self.alone.insert(object);
            return;
        }
        self.alone.remove(&object);
        // What the node has so already is not asked for again.
        if let Some(player) = player
            && net.shared.owner(object) != Some(player)
            && (self.you == Some(player) || net.players.contains_key(&player))
        {
            self.unsent.remove(&object);
            self.outbox.own(object, player);
            net.shared.own(object, player);
        } else {
            self.unsent.insert(object);
        }
    }

    /// Sends what may go now. Nothing while the line is lost, or before the node's new table has been taken.
    pub(super) fn send(&mut self, net: &Network) {
        if !matches!(net.status, Status::Joined(_)) {
            return;
        }
        if !net.shared.answer().is_some_and(|a| a.shared) || net.shared.fresh() {
            return;
        }
        self.outbox.drain(Instant::now(), |request| net.script(request.clone()));
    }

    /// The scripts are stopped for good.
    pub(super) fn stop(&mut self) {
        self.outbox.clear();
    }
}

#[cfg(test)]
mod tests {
    use civbb_protocol::InstanceId;
    use civbb_protocol::script::{Owner, Request, State};
    use civbb_script_host::Player;

    use super::*;
    use crate::net::shared::Answer;
    use crate::net::{Connect, Link};

    /// A connection to nobody, which this test speaks for.
    fn network(you: u16) -> Network {
        let (certificate, _) = civbb_node::dev::server_config(None).expect("a certificate");
        let link = Link::connect(Connect {
            addr: "127.0.0.1:9".parse().expect("address"),
            certificate: certificate.as_ref().to_vec(),
            place: InstanceId(1).into(),
        });
        let mut net = Network::new(link.expect("network thread"));
        net.status = Status::Joined(PlayerId(you));
        net
    }

    fn given(object: u32, shared: bool) -> Outgoing {
        Outgoing {
            owners: vec![(object, 1)],
            shared,
            ..Outgoing::default()
        }
    }

    #[test]
    fn what_was_given_away_alone_is_the_masters_again_with_the_answer() {
        let (mut wire, mut net) = (Wire::new([0; 32]), network(0));
        wire.look(&mut net);
        wire.leave(given(3, false), &mut net);
        net.shared.world(Answer {
            shared: true,
            master: PlayerId(0),
        });
        let frame = Frame {
            players: vec![Player {
                number: 1,
                local: true,
                ..Player::default()
            }],
            ..Frame::default()
        };
        let turn = wire.arrive(&mut net, frame);
        assert!(turn.shared && turn.fresh);
        assert_eq!(turn.frame.owners, [(3, 0)]);
    }

    #[test]
    fn an_owner_the_node_has_already_is_not_sent() {
        for (master, sent) in [(PlayerId(0), 0), (SOMEBODY, 1)] {
            let (mut wire, mut net) = (Wire::new([0; 32]), network(0));
            wire.look(&mut net);
            net.shared.world(Answer { shared: true, master });
            wire.leave(given(3, true), &mut net);
            assert_eq!(wire.outbox.owners().count(), sent, "{master:?}");
        }
    }

    #[test]
    fn an_owner_that_was_not_sent_is_the_masters_again_when_players_are_numbered_anew() {
        let (mut wire, mut net) = (Wire::new([0; 32]), network(0));
        wire.look(&mut net);
        let answer = |master| Answer {
            shared: true,
            master: PlayerId(master),
        };
        net.shared.world(answer(0));
        wire.leave(given(3, true), &mut net);
        // The node started anew and gave this one the same number.
        wire.numbering += 1;
        wire.look(&mut net);
        net.shared.join();
        net.shared.world(answer(1));
        assert_eq!(wire.arrive(&mut net, Frame::default()).frame.owners, [(3, 0)]);
    }

    #[test]
    fn an_owner_that_was_not_sent_is_the_masters_again_in_a_new_table_under_the_old_number() {
        let (mut wire, mut net) = (Wire::new([0; 32]), network(0));
        wire.look(&mut net);
        let answer = |master| Answer {
            shared: true,
            master: PlayerId(master),
        };
        net.shared.world(answer(0));
        wire.leave(given(3, true), &mut net);
        // The instance was reopened: a new table, and the same number.
        net.shared.join();
        net.shared.world(answer(1));
        wire.look(&mut net);
        assert_eq!(wire.arrive(&mut net, Frame::default()).frame.owners, [(3, 0)]);
    }

    #[test]
    fn an_owner_lost_with_the_line_goes_first_after_the_rejoin() {
        let (mut wire, mut net) = (Wire::new([0; 32]), network(0));
        wire.look(&mut net);
        let answer = Answer {
            shared: true,
            master: SOMEBODY,
        };
        net.shared.world(answer);
        wire.leave(given(3, true), &mut net);
        wire.outbox.drain(Instant::now(), |_| true);
        let of = Script { object: 3, script: 0 };
        wire.outbox.state(of, vec![1]);
        net.shared.join();
        net.shared.world(answer);
        let me = Player {
            number: 1,
            local: true,
            ..Player::default()
        };
        let frame = Frame {
            players: vec![me],
            ..Frame::default()
        };
        assert_eq!(wire.arrive(&mut net, frame).frame.owners, []);
        let mut sent = Vec::new();
        wire.outbox.drain(Instant::now(), |request| {
            sent.push(request.clone());
            true
        });
        let own = Owner {
            object: 3,
            player: PlayerId(0),
        };
        assert_eq!(sent, [Request::Own(own), Request::State(State { of, bytes: vec![1] })]);
    }

    #[test]
    fn another_id_after_a_rejoin_forgets_what_waits() {
        let (mut wire, mut net) = (Wire::new([0; 32]), network(0));
        wire.look(&mut net);
        wire.leave(given(3, true), &mut net);
        assert_eq!(wire.outbox.owners().count(), 1);
        net.status = Status::Joined(PlayerId(5));
        wire.look(&mut net);
        assert_eq!(wire.outbox.owners().count(), 0);
        // Nor does the frame made under the old id count.
        wire.leave(given(4, true), &mut net);
        assert_eq!(wire.outbox.owners().count(), 0);
    }

    #[test]
    fn a_module_that_shares_nothing_is_named_as_zeros() {
        let (mut wire, mut net) = (Wire::new([9; 32]), network(0));
        assert_eq!(wire.naming, None);
        wire.ready(&[]);
        assert_eq!(wire.naming, Some(UNSHARED_MODULE));
        wire.look(&mut net);
        assert_eq!(wire.naming, None);
        let mut wire = Wire::new([9; 32]);
        wire.ready(&[Synced {
            script: 0,
            object: 3,
            mode: None,
        }]);
        assert_eq!(wire.naming, Some([9; 32]));
    }
}
