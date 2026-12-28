//! What a hand on a bone asks of an instance, and who is told of holds (ADR 0266).

use std::collections::BTreeMap;

use civbb_protocol::grab;
use civbb_protocol::{PlayerId, ServerControl};

use super::{Player, stand};
use crate::grabs::{Grabs, Held};

/// Tells a message about `by`'s hold on `on`'s avatar to every player that is apart from neither.
fn tell_hold(players: &BTreeMap<PlayerId, Player>, by: PlayerId, on: PlayerId, m: &ServerControl) {
    for p in players.values().filter(|p| p.sees(by, on)) {
        p.tell(m.clone());
    }
}

/// Tells that holds have ended.
pub(super) fn tell_ended(players: &BTreeMap<PlayerId, Player>, ended: Vec<Held>) {
    for (by, hand, hold) in ended {
        let pose = false;
        tell_hold(players, by, hold.on, &ServerControl::LetGo { by, hand, pose });
    }
}

/// What player `me`, who is here, asks for with a hand on a bone, told at once (ADR 0266).
pub(super) fn grab(players: &BTreeMap<PlayerId, Player>, grabs: &mut Grabs, me: PlayerId, request: grab::Request) {
    match request {
        grab::Request::Grab { hand, hold } => {
            // One's own avatar is where one is; another is in reach, as with things.
            let near = !players[&me].apart.contains(&hold.on)
                && stand(players, me)
                    .is_some_and(|s| hold.on == me || stand(players, hold.on).is_some_and(|o| s.meets(&o)));
            let before = grabs.all().find(|&(by, h, _)| (by, h) == (me, hand));
            let before = before.map(|(_, _, hold)| hold.on);
            let pose = false;
            let let_go = ServerControl::LetGo { by: me, hand, pose };
            if near && grabs.grab(me, hand, hold) {
                tell_hold(players, me, hold.on, &ServerControl::Grabbed { by: me, hand, hold });
                // Who saw the old hold and may not see the new one would take it to go on.
                if let Some(before) = before {
                    for p in players.values() {
                        if p.sees(me, before) && !p.sees(me, hold.on) {
                            p.tell(let_go.clone());
                        }
                    }
                }
            } else {
                // The client opened that hand to grab anew: what it held ends too.
                grabs.let_go(me, hand);
                match before {
                    Some(on) => tell_hold(players, me, on, &let_go),
                    None => players[&me].tell(let_go),
                }
            }
        }
        grab::Request::LetGo { hand, pose } => {
            if let Some(hold) = grabs.let_go(me, hand) {
                tell_hold(players, me, hold.on, &ServerControl::LetGo { by: me, hand, pose });
            }
        }
        grab::Request::ShakeOff { by, hand } => {
            if grabs.shake_off(me, by, hand) {
                let pose = false;
                tell_hold(players, by, me, &ServerControl::LetGo { by, hand, pose });
            }
        }
    }
}
