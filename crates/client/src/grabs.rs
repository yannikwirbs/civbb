//! What hands do with bones (ADR 0266): which bone each own hand takes, holds and lets go of, and pulling every held bone to the
//! palm of its holder as this client shows it. The node says who holds what; the own hold is shown before it answers.

use std::sync::Arc;

use bevy_ecs::prelude::*;
use civbb_core::math::{add, length, scale, sub};
use civbb_core::schedule::Dt;
use civbb_format::math::Vec3;
use civbb_protocol::PlayerId;
use civbb_protocol::grab::{Hold, Request};
use civbb_protocol::thing::Hand;

use crate::frame::{Permits, Shows};
use crate::island::Island;
use crate::net::remote::player_of;
use crate::net::{Network, Status};
use crate::package::Handle;
use crate::pickups::InHands;
use crate::player::{EYE_MAX, Input, Player, View};
use crate::safety::Safety;
use crate::toys::reach::{GOT, sight};
use crate::toys::shape::{self, TALL};
use crate::toys::{Toy, Toys};
use crate::vr::Haptics;

const HANDS: [Hand; 2] = [Hand::Left, Hand::Right];
/// A hand grabs a bone this near to its palm, in metres, plus the bone's radius; times the player's size.
const TOUCH: f32 = 0.08;
/// At a desktop: the bone looked at, at most this far beside the look, in metres, and this far from the eyes (times the size).
const BESIDE: f32 = 0.1;
const AWAY: f32 = 1.5;
/// A hold ends this much further from the chain's root than the chain is long, in metres, times the size.
const SLACK: f32 = 1.0;
/// Seconds before the palm's distance counts: at a desktop the hand has to rise first.
const RISING: f32 = 0.5;
/// Seconds the node has to answer, and between asking again for what it didn't do.
const AGAIN: f32 = 1.0;

/// What one own hand does.
#[derive(Default)]
struct Own {
    /// What it holds, and the package of the avatar it is on.
    hold: Option<(Hold, Handle)>,
    /// Seconds since it asked for that.
    since: f32,
    /// The node told of it.
    confirmed: bool,
    /// Its last hold ended posed.
    pose: bool,
    /// Seconds the node has had it holding while it holds nothing.
    stale: f32,
    /// It was closed in the last frame, in VR.
    closed: bool,
}

impl Own {
    fn ends(&mut self, pose: bool) {
        (self.hold, self.pose, self.stale) = (None, pose, 0.0);
    }
}

/// The holds of the own hands, and what of everybody's holds is pulled now.
#[derive(Resource, Default)]
pub struct Grabs {
    own: [Own; 2],
    /// The holds the chains are pulled by, one a chain.
    applied: Vec<((PlayerId, Hand), Hold)>,
    /// Buffers kept from frame to frame: the holds there are, those to apply, and the refused.
    wanted: Vec<((PlayerId, Hand), Hold)>,
    next: Vec<((PlayerId, Hand), Hold)>,
    refused: Vec<(PlayerId, Hand)>,
    /// Whose hold was to be shaken off, and the seconds since.
    shaken: Vec<((PlayerId, Hand), f32)>,
    /// What this frame asks of the node.
    asked: Vec<Request>,
}

impl Grabs {
    /// Whether the own hand (0 left, 1 right) holds a bone.
    pub fn holds(&self, hand: usize) -> bool {
        self.own[hand].hold.is_some()
    }

    /// What the own left and right hand hold.
    pub fn own(&self) -> [Option<Hold>; 2] {
        [0, 1].map(|h| self.own[h].hold.as_ref().map(|(hold, _)| *hold))
    }

    /// What the last frame asked of the node, with or without one.
    pub fn asked(&self) -> &[Request] {
        &self.asked
    }

    /// Whether the desktop's player looks at somebody else's bone that the own hand `h` could grab. One's own hair hangs before the
    /// eyes wherever one looks, so it doesn't count.
    pub(crate) fn looked_at(&self, h: usize, among: &Among) -> bool {
        let found = among.sight().zip(among.me()).and_then(|(look, me)| {
            let (_, hold, _) = among.nearest(h, me, &self.own, look)?;
            Some(hold.on != me)
        });
        found == Some(true)
    }

    /// Whether the own hand `h`, closing with its palm at `palm`, would grab a bone.
    pub(crate) fn within_grasp(&self, h: usize, among: &Among, palm: Vec3, size: f32) -> bool {
        let joined = among.net.is_none_or(|n| matches!(n.status, Status::Joined(_)));
        let look = (palm, palm, TOUCH * size, false);
        joined
            && among
                .me()
                .is_some_and(|me| among.nearest(h, me, &self.own, look).is_some())
    }
}

/// From where to where a hand looks for a bone, how near to that it has to be, and whether others' bones come before one's own.
type Look = (Vec3, Vec3, f32, bool);

/// The islands of players, without the things.
pub(crate) type Islands<'w, 's> = Query<'w, 's, (Entity, &'static Island, &'static Shows), Without<Toy>>;

/// All that has bones to grab, as this client's player sees it.
pub(crate) struct Among<'a, 'w, 's> {
    pub(crate) net: Option<&'a Network>,
    pub(crate) safety: Option<&'a Safety>,
    pub(crate) player: &'a Player,
    pub(crate) islands: &'a Islands<'w, 's>,
}

impl<'a> Among<'a, '_, '_> {
    fn me(&self) -> Option<PlayerId> {
        me(self.net)
    }

    /// How the desktop's player looks for bones; not in orbit view, which is not its own.
    fn sight(&self) -> Option<Look> {
        let player = self.player;
        let (_, island, shows) = self.islands.get(player.island?).ok()?;
        if player.view == View::Orbit {
            return None;
        }
        let eyes = shows.0.avatar.avatar().map_or(TALL, |a| a.viewpoint[1]) * player.scale;
        let from = add(player.pos, [0.0, eyes, 0.0]);
        let to = add(from, scale(sight(player), AWAY * size_of(island, shows)));
        Some((from, to, BESIDE, true))
    }

    /// The bone the own hand `h` would grab, whose it is and what that one wears, and how near it is.
    fn nearest(
        &self,
        h: usize,
        me: PlayerId,
        own: &[Own; 2],
        (from, to, most, others): Look,
    ) -> Option<(f32, Hold, &'a Handle)> {
        let mut best: Option<(f32, Hold, &Handle)> = None;
        for (entity, target, shows) in self.islands {
            let on = if Some(entity) == self.player.island {
                me
            } else {
                let unseen = |p| self.safety.is_some_and(|s| s.unseen(p));
                match player_of(target.id) {
                    Some(p) if p != me && !unseen(p) => p,
                    _ => continue,
                }
            };
            for c in 0..target.chain_count() {
                let Ok(chain) = u16::try_from(c) else { break };
                let same = |x: &Hold| (x.on, x.chain) == (on, chain);
                let other = own[1 - h].hold.as_ref().is_some_and(|(x, _)| same(x));
                let mine = (me, HANDS[h]);
                let theirs = self
                    .net
                    .is_some_and(|n| n.grabs.held.iter().any(|(&k, x)| k != mine && same(x)));
                if other || theirs || !target.lets(c, on == me).0 || (on == me && target.hangs_from(h, c)) {
                    continue;
                }
                let Some(near) = target.bone_near(c, from, to).filter(|n| n.gap <= most) else {
                    continue;
                };
                let Ok(bone) = u16::try_from(near.particle) else {
                    continue;
                };
                // The nearest; of equally near ones the same whatever order the islands come in.
                let first = best.as_ref().is_none_or(|(gap, x, _)| {
                    let last = |on| others && on == me;
                    let order = last(on).cmp(&last(x.on)).then(near.gap.total_cmp(gap));
                    order.then((on, chain).cmp(&(x.on, x.chain))).is_lt()
                });
                if first {
                    best = Some((near.gap, Hold { on, chain, bone }, &shows.0));
                }
            }
        }
        best
    }
}

/// This client's player: without a node the only one there is; `None` until a node has said.
fn me(net: Option<&Network>) -> Option<PlayerId> {
    net.map_or(Some(PlayerId(0)), |n| n.things.you)
}

/// How many times as large as grips are made for the one on `island` is.
pub(crate) fn size_of(island: &Island, shows: &Shows) -> f32 {
    let eyes = shows.0.avatar.avatar().map_or(TALL, |a| a.viewpoint[1]) * island.origin.scale;
    (eyes / TALL).min(EYE_MAX / TALL)
}

/// Whether the island at `entity` with id `id` is `player`'s, as `me` sees it.
fn is_of(player: PlayerId, me: PlayerId, own: Option<Entity>, entity: Entity, id: u64) -> bool {
    if player == me {
        Some(entity) == own
    } else {
        player_of(id) == Some(player)
    }
}

/// The system of `PosesIn` after [`crate::toys::reach::reach_system`]: what the own hands do.
pub(crate) fn grab_system(
    dt: Res<Dt>,
    (mut input, player): (ResMut<Input>, Res<Player>),
    (toys, hands): (Res<Toys>, InHands),
    mut grabs: ResMut<Grabs>,
    (net, safety): (Option<Res<Network>>, Option<Res<Safety>>),
    mut haptics: Option<ResMut<Haptics>>,
    islands: Islands,
) {
    let taken = std::mem::take(&mut input.take);
    let Grabs { own, asked, .. } = &mut *grabs;
    asked.clear();
    let net = net.as_deref();
    let mine = player.island.and_then(|e| islands.get(e).ok());
    let joined = net.is_none_or(|n| matches!(n.status, Status::Joined(_)));
    for h in 0..2 {
        let hand = HANDS[h];
        let (takes, opens) = match input.grips {
            Some(closed) => {
                let was = std::mem::replace(&mut own[h].closed, closed[h]);
                (closed[h] && !was, !closed[h] && was)
            }
            None => (taken[h] && own[h].hold.is_none(), taken[h] && own[h].hold.is_some()),
        };
        let (Some(me), Some((_, island, shows))) = (me(net), mine) else {
            own[h].ends(false);
            continue;
        };
        let size = size_of(island, shows);
        let palm = shape::palm(&island.wrist(h), size);
        let held = |key| net.and_then(|n| n.grabs.held.get(&key));
        if let Some(&(hold, _)) = own[h].hold.as_ref() {
            own[h].since += dt.0;
            if let Some(net) = net {
                let there = held((me, hand)) == Some(&hold);
                own[h].confirmed |= there;
                let ended = net.grabs.ended.get(&(me, hand));
                let ended = ended.filter(|e| e.hold.is_none_or(|x| x == hold));
                if !there && (ended.is_some() || own[h].confirmed || own[h].since >= AGAIN) {
                    own[h].ends(ended.is_some_and(|e| e.pose));
                }
            }
        }
        if own[h].hold.is_none() && held((me, hand)).is_some() {
            own[h].stale += dt.0;
            if own[h].stale >= AGAIN {
                own[h].stale = 0.0;
                let pose = own[h].pose;
                asked.push(Request::LetGo { hand, pose });
            }
        } else {
            own[h].stale = 0.0;
        }

        // The target is gone or wears something else, or the hand is too far from where the chain starts.
        if let Some((hold, package)) = &own[h].hold {
            let on = |&(e, i, _): &(Entity, &Island, &Shows)| is_of(hold.on, me, player.island, e, i.id);
            let keeps = islands.iter().find(on).is_some_and(|(_, target, shows)| {
                let span = target.chain_span(usize::from(hold.chain));
                let near = |(root, long): (Vec3, f32)| length(sub(palm, root)) <= long + SLACK * size;
                Arc::ptr_eq(&shows.0, package) && (own[h].since < RISING || span.is_none_or(near))
            });
            if !keeps {
                own[h].ends(false);
                asked.push(Request::LetGo { hand, pose: false });
            }
        }
        if opens && own[h].hold.is_some() {
            let pose = match input.grips {
                Some(_) => input.weights.is_some_and(|w| w[h] > 0.5),
                None => input.run,
            };
            own[h].ends(pose);
            asked.push(Request::LetGo { hand, pose });
        }
        if !takes || !joined || own[h].hold.is_some() || toys.busy(h) || hands.holds(h) {
            continue;
        }

        let among = Among {
            net,
            safety: safety.as_deref(),
            player: &player,
            islands: &islands,
        };
        let look = match input.grips {
            Some(_) => Some((palm, palm, TOUCH * size, false)),
            None => among.sight(),
        };
        let best = look.and_then(|look| among.nearest(h, me, own, look));
        if let Some((_, hold, package)) = best {
            (own[h].hold, own[h].since, own[h].confirmed) = (Some((hold, Arc::clone(package))), 0.0, false);
            asked.push(Request::Grab { hand, hold });
            if let Some(haptics) = &mut haptics {
                haptics.pulse(h, GOT);
            }
        }
    }
    if let Some(net) = net {
        asked.iter().for_each(|&r| _ = net.grab(r));
    }
}

/// The system of `CrossAvatar` after the contact pass: every held bone is pulled to its holder's palm in the next step, and
/// what no hand holds any more is let go of.
pub(crate) fn hold_system(
    dt: Res<Dt>,
    mut grabs: ResMut<Grabs>,
    mut net: Option<ResMut<Network>>,
    (permits, safety, player): (Res<Permits>, Option<Res<Safety>>, Option<Res<Player>>),
    mut islands: Query<(Entity, &mut Island, &Shows), Without<Toy>>,
) {
    let Grabs {
        own,
        applied,
        wanted,
        next,
        refused,
        shaken,
        asked,
    } = &mut *grabs;
    let me = me(net.as_deref());
    let own_island = player.and_then(|p| p.island);
    wanted.clear();
    next.clear();
    refused.clear();
    for (mine, hand) in own.iter().zip(HANDS) {
        if let (Some(me), Some((hold, _))) = (me, &mine.hold) {
            wanted.push(((me, hand), *hold));
        }
    }
    if let Some(net) = &net {
        let others = net.grabs.held.iter().filter(|((by, _), _)| Some(*by) != me);
        wanted.extend(others.map(|(&key, &hold)| (key, hold)));
    }
    // Of two hands on one chain the lower one has it, whatever order the islands come in.
    wanted.sort_unstable_by_key(|w| w.0);
    let same = |a: &Hold, b: &Hold| (a.on, a.chain) == (b.on, b.chain);
    // Without a player of its own nobody is held: who is who is not known.
    for &(key, hold) in wanted.iter() {
        let Some(me) = me else { break };
        let (by, hand) = key;
        let holder = islands.iter().find(|(e, i, _)| is_of(by, me, own_island, *e, i.id));
        let holder = holder.map(|(_, island, shows)| {
            let wrist = island.wrist(usize::from(hand == Hand::Right));
            (island.id, shape::palm(&wrist, size_of(island, shows)))
        });
        let target = islands
            .iter()
            .find(|(e, i, _)| is_of(hold.on, me, own_island, *e, i.id));
        let (Some((from, palm)), Some((entity, to))) = (holder, target.map(|(e, i, _)| (e, i.id))) else {
            continue;
        };
        if by != me && hold.on == me && safety.as_ref().is_some_and(|s| !s.touches(by) || s.unseen(by)) {
            refused.push(key);
            continue;
        }
        let taken = next.iter().any(|(_, x)| same(x, &hold));
        if taken || !(permits.0)(to, from) || !palm.iter().all(|x| x.is_finite()) {
            continue;
        }
        if let Ok((_, mut island, _)) = islands.get_mut(entity)
            && island.lets(usize::from(hold.chain), by == hold.on).0
            && island.hold(usize::from(hold.chain), u32::from(hold.bone), palm)
        {
            next.push((key, hold));
        }
    }
    for &(key, hold) in applied.iter() {
        let Some(me) = me else { break };
        if next.iter().any(|(_, x)| same(x, &hold)) {
            continue;
        }
        let (by, hand) = key;
        let pose = if by == me {
            own[usize::from(hand == Hand::Right)].pose
        } else {
            let end = net.as_ref().and_then(|n| n.grabs.ended.get(&key));
            end.is_some_and(|e| e.pose && e.hold == Some(hold))
        };
        let on = islands
            .iter()
            .find(|(e, i, _)| is_of(hold.on, me, own_island, *e, i.id));
        if let Some(entity) = on.map(|(e, ..)| e)
            && let Ok((_, mut island, _)) = islands.get_mut(entity)
        {
            let chain = usize::from(hold.chain);
            let pose = pose && island.lets(chain, by == hold.on).1;
            island.let_go(chain, pose);
        }
    }
    std::mem::swap(applied, next);

    shaken.retain(|(key, _)| refused.contains(key));
    for &(by, hand) in refused.iter() {
        let request = Request::ShakeOff { by, hand };
        match shaken.iter_mut().find(|(key, _)| *key == (by, hand)) {
            Some((_, since)) => {
                *since += dt.0;
                if *since < AGAIN {
                    continue;
                }
                *since = 0.0;
            }
            None => shaken.push(((by, hand), 0.0)),
        }
        asked.push(request);
        if let Some(net) = &net {
            net.grab(request);
        }
    }
    // Nobody looks at the ends after this.
    if let Some(net) = &mut net
        && !net.grabs.ended.is_empty()
    {
        net.grabs.ended.clear();
    }
}
