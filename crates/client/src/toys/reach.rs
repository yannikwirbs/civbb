//! What this player's hands do with things (ADR 0222): which one each would take, taking it, letting go of it onto the ground or to who
//! waits for it, and what the menu asks for. Things change only when the node says so; what it didn't do is asked for again.

use bevy_ecs::prelude::*;
use civbb_core::math::{Pose, add, dot, length, rotate, scale, sub, unit};
use civbb_core::schedule::Dt;
use civbb_format::math::Vec3;
use civbb_protocol::PlayerId;
use civbb_protocol::thing::{Hand, Part, Place, Request, Spot, Thing, ThingId};

use super::shape::{self, Shape, TALL};
use super::{Shown, Toys, table, wear};
use crate::controller::WorldMesh;
use crate::extract::Camera;
use crate::grabs::{Among, Grabs, Islands};
use crate::net::Network;
use crate::net::things::Things;
use crate::pickups::InHands;
use crate::player::{EYE_MAX, Input, Player, View};
use crate::safety::Safety;
use crate::vr::{Haptics, HeadsetPoses, from_play_space};

/// How far a hand reaches in metres, from a controller or the eyes, for who is up to [`TALL`]; taller ones further by as much. The
/// node allows 6 m from the feet.
const REACH: f32 = 3.0;
/// Without looking at it, on the desktop, a thing is taken from this near to the body's middle.
const BESIDE: f32 = 2.0;
/// How far behind the body's middle something may then be: what a hand let go of is at its side.
const BEHIND: f32 = 0.4;
/// What only being near adds to a thing's [`Look::cost`].
const ONLY_NEAR: f32 = 10.0;
/// Things this near to a palm are taken before those pointed at.
const TOUCHED: f32 = 0.12;
/// How far off the middle of a thing one may point, in radians.
const OFF: f32 = 0.2;
/// Seconds after which what a hand let go of and still has is let go of again.
const AGAIN: f32 = 1.0;
/// Seconds after which a hand that got nothing gives up.
const PATIENCE: f32 = 2.0;
/// How far below something is dropped at most, in metres; the node allows 1,000 below the feet.
const DROP: f32 = 900.0;
/// How far in front of the player new things appear, and how far apart, in metres.
const AHEAD: f32 = 1.0;
const APART: f32 = 0.3;
/// The pulse in a hand that gets something, and in one whose thing somebody begins to wait for.
pub(crate) const GOT: civbb_xr::Pulse = civbb_xr::Pulse {
    seconds: 0.03,
    frequency: 0.0,
    amplitude: 0.5,
};

pub(super) const HANDS: [Hand; 2] = [Hand::Left, Hand::Right];

/// What a hand is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Grasp {
    /// What it is to hold, or to wait for.
    wants: Option<ThingId>,
    /// Seconds since it last asked for something.
    since: f32,
    /// What it would take now.
    pub(super) target: Option<ThingId>,
    /// It was closed in the last frame, in VR.
    closed: bool,
    /// What it held in the last frame, and whether somebody waited for that.
    had: (Option<ThingId>, bool),
}

impl Grasp {
    /// It wants nothing any more, whatever it still has.
    pub(super) fn lets_go(&mut self) {
        (self.wants, self.since) = (None, 0.0);
    }

    /// It has a thing or wants one.
    pub(super) fn busy(&self) -> bool {
        self.wants.is_some() || self.had.0.is_some()
    }
}

/// The system of `PosesIn` after the player's and the headset's.
pub(crate) fn reach_system(
    (dt, world, camera): (Res<Dt>, Res<WorldMesh>, Res<Camera>),
    (mut input, player): (ResMut<Input>, Res<Player>),
    mut toys: ResMut<Toys>,
    (net, headset): (Option<Res<Network>>, Option<Res<HeadsetPoses>>),
    mut haptics: Option<ResMut<Haptics>>,
    (grabs, safety): (Option<Res<Grabs>>, Option<Res<Safety>>),
    (in_hands, islands): (InHands, Islands),
) {
    // A press that no thing had a use for is left for the bones (`crate::grabs`).
    let taken = input.take;
    let Toys {
        alone,
        shown,
        wishes,
        hands,
        dresser,
        requests,
        remembered,
        ..
    } = &mut *toys;
    let wishes = std::mem::take(wishes);
    let net = net.as_deref();
    let own = player.island.and_then(|e| islands.get(e).ok());
    let (Some(things), Some((_, island, shows))) = (table(alone.as_ref(), net), own) else {
        return;
    };
    let Some(me) = things.you else {
        return;
    };
    let eyes = shows.0.avatar.avatar().map_or(TALL, |a| a.viewpoint[1]) * player.scale;
    let body = Body {
        player: &player,
        eyes,
        size: (eyes / TALL).min(EYE_MAX / TALL),
    };
    let palms = [0, 1].map(|h| shape::palm(&island.wrist(h), body.size));
    for h in 0..2 {
        let (hand, other) = (HANDS[h], 1 - h);
        let had = things.held(me, hand);
        let waited = had.is_some_and(|t| matches!(things.all[&t].spot, Spot::Held { waits: Some(_), .. }));
        let g = &mut hands[h];
        if let Some(haptics) = &mut haptics
            && ((had.is_some() && had != g.had.0) || (waited && !g.had.1))
        {
            haptics.pulse(h, GOT);
        }
        g.had = (had, waited);
        g.since += dt.0;
        // A bone or a world's pickup.
        let full = grabs.as_ref().is_some_and(|g| g.holds(h)) || in_hands.holds(h);
        let wanted = g.wants.is_some();
        if things.settled && g.wants.is_some_and(|t| !things.all.contains_key(&t)) {
            g.wants = None;
        }

        let (takes, opens) = match input.grips {
            Some(closed) => {
                let was = std::mem::replace(&mut g.closed, closed[h]);
                (closed[h] && !was, !closed[h] && was)
            }
            None => (taken[h] && g.wants.is_none(), taken[h] && g.wants.is_some()),
        };
        if opens && let Some(t) = g.wants.take() {
            // The same whether or not it came meanwhile.
            requests.push(body.puts_down(t, shown, &world));
            g.since = 0.0;
        }
        g.target = None;
        if had.is_none() && g.wants.is_none() && !full {
            let look = match &headset {
                Some(poses) => Look {
                    palm: Some(palms[h]),
                    ray: camera.stage.zip(poses.0.aims[h]).map(|(stage, aim)| {
                        let aim = from_play_space(&stage, &aim);
                        (aim.pos, rotate(aim.rot, [0.0, 0.0, -1.0]))
                    }),
                    beside: None,
                },
                None => body.looks(),
            };
            let found = target(things, shown, me, &look, REACH * body.size.max(1.0));
            // Hair that is looked at, and a pickup, come before a thing that is only near (ADRs 0268, 0306).
            let hair = || {
                let among = Among {
                    net,
                    safety: safety.as_deref(),
                    player: &player,
                    islands: &islands,
                };
                in_hands.means(h) || headset.is_none() && grabs.as_ref().is_some_and(|g| g.looked_at(h, &among))
            };
            g.target = found.filter(|(cost, _)| *cost < ONLY_NEAR || !hair()).map(|(_, id)| id);
        }
        if takes
            && let Some(t) = g.target.take()
            && let Some(grip) = grip(shown, t, hand, body.size)
        {
            (g.wants, g.since) = (Some(t), 0.0);
            if hands[other].wants == Some(t) {
                hands[other].lets_go();
            }
            requests.push(Request::Take { thing: t, grip });
        }
        input.take[h] = taken[h] && had.is_none() && !wanted && hands[h].wants.is_none();
    }
    let ready = things.settled && net.is_none_or(|n| matches!(n.status, crate::net::Status::Joined(_)));
    if ready {
        for h in 0..2 {
            let (wants, since) = (hands[h].wants, hands[h].since);
            if since < AGAIN {
                continue;
            }
            let wanted = |t: &ThingId| hands.iter().any(|g| g.wants == Some(*t));
            let request = match wants {
                Some(t) => match things.all[&t].spot {
                    Spot::Held { by, grip: now, .. } if by == me && now.hand == HANDS[h] => {
                        // As the player's size changes, so does where its palm is.
                        grip(shown, t, HANDS[h], body.size)
                            .filter(|g| length(sub(g.offset.pos.metres(), now.offset.pos.metres())) > 0.01)
                            .map(|grip| Request::Take { thing: t, grip })
                    }
                    Spot::Held { waits, .. } if waits == Some(me) => None,
                    _ => {
                        if since >= PATIENCE {
                            hands[h].wants = None;
                        }
                        None
                    }
                },
                None => {
                    let waits = |t: &&Thing| matches!(t.spot, Spot::Held { waits, .. } if waits == Some(me));
                    let left = things.all.values().filter(waits).map(|t| t.id);
                    let left = things.held(me, HANDS[h]).into_iter().chain(left);
                    left.into_iter()
                        .find(|t| !wanted(t))
                        .map(|t| body.puts_down(t, shown, &world))
                }
            };
            if let Some(request) = request {
                requests.push(request);
                hands[h].since = 0.0;
            }
        }
        if let Some(item) = wishes.make {
            let place = body.before(things, None, &world);
            requests.push(Request::Spawn { item, place });
        }
        let off = |t: ThingId| {
            let shape = shown.get(&t).and_then(|s| s.island).map(|(_, shape)| shape);
            body.before(things, shape, &world)
        };
        if wishes.put_on {
            wear::put_on(things, shown, me, hands, off, remembered, requests);
        }
        if let Some(thing) = wishes.take_off.and_then(|part| things.worn(me, part)) {
            let place = off(thing);
            requests.push(Request::PutDown { thing, place });
        }
        if let Some(who) = wishes.dress {
            wear::dress(things, shown, me, who, hands, requests);
        }
        if let Some(who) = wishes.ask {
            requests.push(Request::AskToDress { who });
        }
        if let Some((who, identity, may)) = wishes.lets {
            dresser.decide(who, identity, may);
        }
        dresser.ask(things, net.map(|n| &n.players), me, dt.0, requests);
        if wishes.put_away {
            for (g, hand) in hands.iter_mut().zip(HANDS) {
                if let Some(thing) = things.held(me, hand) {
                    g.lets_go();
                    requests.push(Request::PutAway { thing });
                }
            }
        }
        if wishes.clear {
            requests.push(Request::Clear);
        }
    }
    for request in requests.drain(..) {
        match (net, &mut *alone) {
            (Some(net), _) => _ = net.ask(request),
            (None, Some(alone)) => alone.ask(request),
            (None, None) => {}
        }
    }
}

/// How `hand` would hold a thing that is shown.
fn grip(
    shown: &std::collections::BTreeMap<ThingId, Shown>,
    t: ThingId,
    hand: Hand,
    size: f32,
) -> Option<civbb_protocol::thing::Grip> {
    let (_, shape) = shown.get(&t)?.island.as_ref()?;
    Some(shape.grip(hand, size))
}

/// Where a hand looks for things.
struct Look {
    /// The palm, in VR.
    palm: Option<Vec3>,
    /// A ray: from where, and the unit vector along it.
    ray: Option<(Vec3, Vec3)>,
    /// The middle of the body, how far around it, and which way is in front if only that counts.
    beside: Option<(Vec3, f32, Option<Vec3>)>,
}

impl Look {
    /// How little a thing at `middle` with this `radius` suggests itself, within `reach`; `None` if it doesn't. What is touched comes
    /// before what is pointed at, and that before what is only near.
    fn cost(&self, middle: Vec3, radius: f32, reach: f32) -> Option<f32> {
        if let Some(palm) = self.palm {
            let away = length(sub(middle, palm)) - radius;
            if away < TOUCHED {
                return Some(away - 10.0);
            }
        }
        if let Some((from, along)) = self.ray {
            let to = sub(middle, from);
            let away = length(to);
            if away - radius <= reach {
                let off = unit(to).map_or(0.0, |to| dot(to, along).clamp(-1.0, 1.0).acos());
                let off = off - (radius / away.max(radius)).asin();
                if off < OFF {
                    return Some(off.max(0.0) + 0.02 * away);
                }
            }
        }
        let (body, around, front) = self.beside?;
        let to = sub(middle, body);
        let near = length(to) - radius <= around && front.is_none_or(|f| dot(f, to) > -BEHIND);
        near.then(|| ONLY_NEAR + length(to))
    }
}

/// What a hand of `me` that looks so would take, after its [`Look::cost`]: what lies, or what another holds and nobody waits for yet. From one hand to the
/// other, and off one's own head, only by touch. What one wears elsewhere, a hand at rest would touch all the time: that is for the
/// menu.
fn target(
    things: &Things,
    shown: &std::collections::BTreeMap<ThingId, Shown>,
    me: PlayerId,
    look: &Look,
    reach: f32,
) -> Option<(f32, ThingId)> {
    let costs = shown.iter().filter_map(|(id, s)| {
        let (at, (_, shape)) = (s.at?, s.island.as_ref()?);
        let cost = look.cost(at.point(shape.middle), at.scale * shape.radius, reach)?;
        let may = match things.all.get(id)?.spot {
            Spot::Lying(_) => true,
            Spot::Held { by, .. } if by == me => cost < 0.0,
            Spot::Held { waits, .. } => waits.is_none(),
            Spot::Worn { by, part, .. } => by == me && cost < 0.0 && matches!(part, Part::Head | Part::Face),
        };
        may.then_some((cost, *id))
    });
    costs.min_by(|a, b| a.0.total_cmp(&b.0))
}

/// The player as things meet it.
struct Body<'a> {
    player: &'a Player,
    /// The height of its eyes in metres.
    eyes: f32,
    /// How many times as large it is as those whom grips are made for.
    size: f32,
}

impl Body<'_> {
    /// How the desktop's player looks for things: along the view, and in front of it; in orbit view, which is not its own, all
    /// around.
    fn looks(&self) -> Look {
        let p = self.player;
        let at = |height: f32| add(p.pos, [0.0, height * self.eyes, 0.0]);
        let large = self.size.max(1.0);
        let (x, z) = p.heading().sin_cos();
        match p.view {
            View::Orbit => Look {
                palm: None,
                ray: None,
                beside: Some((at(0.5), REACH * large, None)),
            },
            View::First | View::Third => Look {
                palm: None,
                ray: Some((p.aims_from(self.eyes), sight(p))),
                beside: Some((at(0.5), BESIDE * large, Some([x, 0.0, z]))),
            },
        }
    }

    /// The request that lets go of `thing`: onto the ground below it, upright; at the feet where there is none.
    fn puts_down(
        &self,
        thing: ThingId,
        shown: &std::collections::BTreeMap<ThingId, Shown>,
        world: &WorldMesh,
    ) -> Request {
        let feet = self.player.pos;
        let shown = shown.get(&thing);
        let shape = shown.and_then(|s| s.island).map(|(_, shape)| shape);
        let place = match shown.and_then(|s| s.at) {
            Some(at) => {
                let middle = shape.map_or(at.pos, |s| at.point(s.middle));
                // A hand may be in the floor.
                let above = [
                    at.pos[0],
                    at.pos[1].max(middle[1]).max(feet[1] + 0.1 * self.size),
                    at.pos[2],
                ];
                let ground = world.ray(above, [0.0, -1.0, 0.0], DROP);
                let pos = ground.map_or(feet, |d| [above[0], above[1] - d, above[2]]);
                standing(pos, turned(&at).unwrap_or(self.player.yaw), shape)
            }
            None => standing(feet, self.player.yaw, shape),
        };
        Request::PutDown { thing, place }
    }

    /// Where something new, or of that `shape`, comes to lie: on the ground in front of the player and facing it, beside what lies there already; at the feet if a
    /// wall or a drop is there.
    fn before(&self, things: &Things, shape: Option<Shape>, world: &WorldMesh) -> Place {
        let p = self.player;
        let large = self.size.max(1.0);
        let waist = add(p.pos, [0.0, 0.5 * self.eyes, 0.0]);
        let ground = |turn: f32| {
            let (s, c) = (p.yaw + turn).sin_cos();
            let (along, far) = ([s, 0.0, c], AHEAD * large);
            if world.ray(waist, along, far + 0.1).is_some() {
                return None;
            }
            let over = add(waist, scale(along, far));
            let down = world.ray(over, [0.0, -1.0, 0.0], self.eyes)?;
            Some(add(over, [0.0, -down, 0.0]))
        };
        let free = |pos: &Vec3| {
            let lies = |t: &Thing| match &t.spot {
                Spot::Lying(place) => length(sub(shape::lying(place).pos, *pos)) < APART,
                Spot::Held { .. } | Spot::Worn { .. } => false,
            };
            !things.all.values().any(lies)
        };
        let turns = [0.0, 0.35, -0.35, 0.7, -0.7, 1.05, -1.05, 1.4, -1.4];
        let first = turns.iter().filter_map(|t| ground(*t)).find(free);
        let pos = first.or_else(|| ground(0.0)).unwrap_or(p.pos);
        standing(pos, p.yaw + std::f32::consts::PI, shape)
    }
}

/// The unit vector along which the desktop's player looks.
pub(crate) fn sight(player: &Player) -> Vec3 {
    player.sight()
}

/// The place where a thing of that shape stands on the ground at `pos`.
fn standing([x, y, z]: Vec3, yaw: f32, shape: Option<Shape>) -> Place {
    shape::place([x, y - shape.map_or(0.0, |s| s.low), z], yaw)
}

/// Which way something at `at` faces, unless that is up or down.
fn turned(at: &Pose) -> Option<f32> {
    let [x, _, z] = rotate(at.rot, [0.0, 0.0, 1.0]);
    (x.hypot(z) > 0.2).then(|| x.atan2(z))
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    #[test]
    fn what_is_near_is_taken_on_the_side_one_looks_to() {
        let player = Player {
            view: View::First,
            aside: FRAC_PI_2,
            ..Player::default()
        };
        let body = Body {
            player: &player,
            eyes: 1.6,
            size: 1.0,
        };
        let look = body.looks();
        // Without the ray's reach, only for being near.
        let near = |x, z| look.cost([x, 0.8, z], 0.05, 0.0).is_some();
        assert!(near(0.5, -0.6), "in view, behind the body");
        assert!(!near(-0.6, 0.5), "before the knees, behind the view");
    }
}
