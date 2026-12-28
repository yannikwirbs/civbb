//! What a world's scripts want of the others' in an instance, and telling each player what its [`World`] has for it
//! (ADR 0298).

use std::collections::BTreeMap;

use civbb_protocol::script::{MAX_OWNERS, MAX_STATES, MAX_STATES_BYTES, Owner, Request, SOMEBODY, State};
use civbb_protocol::{PlayerId, ServerControl};

use super::Player;
use crate::world::{News, World};

/// Bytes of states a player is told each time, unless one alone is longer.
pub(super) const TELL_STATES: usize = 8 * 1024;

impl Player {
    /// The name `player` goes by to it: nobody is named to who is apart from them (ADR 0245).
    fn name_of(&self, player: PlayerId) -> PlayerId {
        if self.apart.contains(&player) { SOMEBODY } else { player }
    }

    /// Tells player `me`, who is this one, what `world` has for it: owners, a new master and states up to `bytes`. States
    /// wait while half of its queue does.
    pub(super) fn tell_world(&self, world: &mut World, me: PlayerId, bytes: usize) {
        if bytes > 0 && self.out.capacity() * 2 < self.out.max_capacity() {
            return;
        }
        self.tell_news(world.take(me, bytes));
    }

    /// Tells it `news`, naming each player as it may.
    fn tell_news(&self, news: News) {
        for owners in news.owners.chunks(MAX_OWNERS) {
            let owners = owners.iter().map(|&Owner { object, player }| Owner {
                object,
                player: self.name_of(player),
            });
            self.tell(ServerControl::Owners {
                owners: owners.collect(),
            });
        }
        if let Some(master) = news.master {
            let master = self.name_of(master);
            self.tell(ServerControl::World { shared: true, master });
        }
        let mut states = Vec::<State>::new();
        let mut cost = 0;
        for state in news.states {
            if states.len() == MAX_STATES || cost + state.cost() > MAX_STATES_BYTES {
                let states = std::mem::take(&mut states);
                self.tell(ServerControl::States { states });
                cost = 0;
            }
            cost += state.cost();
            states.push(state);
        }
        if !states.is_empty() {
            self.tell(ServerControl::States { states });
        }
    }
}

/// Player `me`, who is here, has the script module `module`: it is answered at once, and states follow by ticks.
pub(super) fn enter(players: &BTreeMap<PlayerId, Player>, world: &mut World, me: PlayerId, module: [u8; 32]) {
    if world.enter(me, module) {
        players[&me].tell_world(world, me, 0);
    } else {
        let (shared, master) = (false, SOMEBODY);
        players[&me].tell(ServerControl::World { shared, master });
    }
}

/// What player `me`, who is here, asks for of the others' scripts. Calls go at once, behind their script's owner and state
/// (ADR 0310), of which none goes early while half of the receiver's queue waits.
pub(super) fn script(players: &BTreeMap<PlayerId, Player>, world: &mut World, me: PlayerId, request: Request) {
    match request {
        Request::State(state) => world.state(me, state),
        Request::Own(owner) => world.own(me, owner),
        Request::Call { of, to, name } => {
            let called = ServerControl::Called { of, name };
            for to in world.calls(me, of, to) {
                if let Some(p) = players.get(&to) {
                    let busy = p.out.capacity() * 2 < p.out.max_capacity();
                    p.tell_news(world.ahead(to, of, if busy { 0 } else { TELL_STATES }));
                    p.tell(called.clone());
                }
            }
        }
    }
}
