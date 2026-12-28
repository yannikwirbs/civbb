//! Who becomes apart or meets again when an account's blocks change (ADR 0245).

use std::collections::BTreeMap;
use std::sync::Arc;

use civbb_protocol::{AccountId, PlayerId, ServerControl};

use super::{Player, Shared, tell_ended};
use crate::blocks::{self, List};

/// `account` has blocked those in `list` and nobody else: its player, if it is here, and each player that it is apart from
/// now leave each other, and who no longer is joins (ADR 0245). A list that is not newer than the player's does nothing.
pub(super) fn block(
    players: &mut BTreeMap<PlayerId, Player>,
    shared: &mut Shared,
    account: AccountId,
    list: Arc<List>,
) {
    let Some((&me, p)) = players.iter_mut().find(|(_, p)| p.account == Some(account)) else {
        return;
    };
    if p.blocks.as_ref().is_some_and(|b| b.changes >= list.changes) {
        return;
    }
    p.blocks = Some(list);
    // What is yet to be told goes first, so that nobody misses a change or hears an old one afterwards.
    let news = shared.table.news();
    players.values().for_each(|p| p.tell_change(&news));
    let mine = players[&me].party();
    let turned: Vec<_> = (players.iter())
        .filter(|&(&id, _)| id != me)
        .filter_map(|(&id, p)| {
            let apart = blocks::apart(mine, p.party());
            (apart != p.apart.contains(&me)).then_some((id, apart))
        })
        .collect();
    for (other, apart) in turned {
        if apart {
            shared.table.part(me, other);
            shared.leaves.part(me, other);
            // Before `turn` says that they left: who sees them still does.
            tell_ended(players, shared.grabs.part(me, other));
        }
        turn(players, shared, me, other, apart);
        turn(players, shared, other, me, apart);
    }
}

/// Player `me` and `other` are apart from now on, or no longer: what that means for `me`.
fn turn(players: &mut BTreeMap<PlayerId, Player>, shared: &mut Shared, me: PlayerId, other: PlayerId, apart: bool) {
    let Some(mut p) = players.remove(&me) else {
        return;
    };
    let Shared {
        table, grabs, world, ..
    } = shared;
    if apart {
        // First, so that no thing is ever in the hand of nobody.
        p.tell_change(&table.all().gone_with(other));
        p.tell(ServerControl::PlayerLeft { player: other });
        p.relays.remove(&other);
        p.hears.retain(|&heard| heard != other);
        p.apart.insert(other);
        world.named(me, other);
    } else if let Some(o) = players.get(&other) {
        p.apart.remove(&other);
        world.named(me, other);
        p.meet(other, o);
        p.tell_change(&table.all().of(other));
        p.tell_holds(grabs.all().filter(|&(by, _, hold)| by == other || hold.on == other));
    }
    players.insert(me, p);
}
