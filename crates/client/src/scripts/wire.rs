//! The scripts' side of the network (ADR 0298): what goes into a frame of them and what waits to be sent.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use civbb_protocol::PlayerId;
use civbb_protocol::script::{SOMEBODY, Script};
use civbb_script_host::{Frame, Synced};

use super::outbox::Outbox;
use super::send::Outgoing;
use crate::net::{Network, Status};

/// What lives across frames between the scripts and the node.
pub(super) struct Wire {
    /// The BLAKE3 of the module.
    module: [u8; 32],
    /// Each script's object.
    objects: BTreeMap<u32, u32>,
    named: bool,
    outbox: Outbox,
    /// The local player's id at the last join.
    you: Option<PlayerId>,
    /// The frame the scripts have was made under another id.
    stale: bool,
    /// Objects given away while nothing was shared.
    alone: BTreeSet<u32>,
    /// Objects whose owner the scripts haven't been told of yet.
    unknown: BTreeSet<u32>,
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
            named: false,
            outbox: Outbox::default(),
            you: None,
            stale: false,
            alone: BTreeSet::new(),
            unknown: BTreeSet::new(),
        }
    }

    /// The module is loaded and has these scripts.
    pub(super) fn ready(&mut self, scripts: &[Synced]) {
        self.objects = scripts.iter().map(|s| (s.script, s.object)).collect();
    }

    /// Whether there is anything to share.
    pub(super) fn shares(&self) -> bool {
        !self.objects.is_empty()
    }

    /// Looks at the connection once a frame: names the module, and forgets what waits under an earlier id.
    pub(super) fn look(&mut self, net: &Network) {
        if self.shares() && !std::mem::replace(&mut self.named, true) {
            net.share(self.module);
        }
        if let Status::Joined(you) = net.status
            && self.you.replace(you).is_some_and(|before| before != you)
        {
            self.outbox.clear();
            self.stale = true;
        }
    }

    /// Puts what the node says into `frame`, which goes out; whether the scripts are shared and the node has answered
    /// anew.
    pub(super) fn arrive(&mut self, net: &mut Network, frame: &mut Frame) -> (bool, bool) {
        self.stale = false;
        let shared = !matches!(net.status, Status::Ended(_)) && net.shared.answer().is_some_and(|a| a.shared);
        if shared && net.shared.fresh() {
            // A new join forgot them, and they will still be sent.
            for own in self.outbox.owners() {
                net.shared.own(own.object, own.player);
            }
        }
        let news = net.shared.take();
        if !shared {
            return (false, false);
        }
        let there = |player: PlayerId| frame.players.iter().any(|p| p.number == number(player));
        if news.fresh {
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
        let ours = |of: Script| self.objects.get(&of.script) == Some(&of.object);
        let states = news.states.into_iter().filter(|s| ours(s.of));
        frame.states.extend(states.map(|s| (s.of.script, s.bytes)));
        let calls = news.calls.into_iter().filter(|(of, _)| ours(*of));
        frame.received.extend(calls.map(|(of, name)| (of.script, name)));
        (true, news.fresh)
    }

    /// Takes what a frame of the scripts had for the others.
    pub(super) fn leave(&mut self, out: Outgoing, net: &mut Network) {
        if self.stale {
            return;
        }
        for (object, owner) in out.owners {
            self.unknown.remove(&object);
            if !out.shared {
                self.alone.insert(object);
                continue;
            }
            self.alone.remove(&object);
            let player = owner.checked_sub(1).and_then(|id| u16::try_from(id).ok()).map(PlayerId);
            if let Some(player) = player
                && (self.you == Some(player) || net.players.contains_key(&player))
            {
                self.outbox.own(object, player);
                net.shared.own(object, player);
            }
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

    /// Sends what may go now. Nothing while the line is lost, or before the node's new table has been taken.
    pub(super) fn send(&mut self, net: &Network) {
        let Status::Joined(you) = net.status else { return };
        if !net.shared.answer().is_some_and(|a| a.shared) || net.shared.fresh() {
            return;
        }
        self.outbox.drain(
            Instant::now(),
            |object| net.shared.owner(object) == Some(you),
            |request| net.script(request.clone()),
        );
    }

    /// The scripts are stopped for good.
    pub(super) fn stop(&mut self) {
        self.outbox.clear();
    }
}
