//! Wearing things (ADR 0225): where one is on the part of a body that wears it, and what the menu asks for: putting on what a hand
//! holds, taking it off, and moving it a little. As with the hands, the node decides, and what it didn't do is asked for again.

use std::collections::{BTreeMap, HashMap};

use civbb_core::math::{Pose, add, conj, length, mul, qnormalize, rotate, scale, sub};
use civbb_format::item;
use civbb_format::math::Vec3;
use civbb_protocol::thing::{Adjust, Hand, Part, Place, Request, Spot, ThingId};
use civbb_protocol::{AvatarId, Identity, PlayerId};

use super::Shown;
use super::reach::{Grasp, HANDS};
use super::shape::Shape;
use crate::net::Remote;
use crate::net::things::Things;

/// Seconds from one message about how a thing sits to the next: the node takes four requests a second.
const PAUSE: f32 = 0.3;
/// A worn thing's scale, whatever its item and the avatar say.
const SCALES: [f32; 2] = [0.001, 100.0];

/// How many numbers an [`Adjust`] has.
pub(crate) const DIALS: usize = 7;

/// The numbers of `adjust`: shift, turn, size.
pub(crate) fn numbers(adjust: &mut Adjust) -> [&mut i8; DIALS] {
    let Adjust { shift, turn, size } = adjust;
    let ([a, b, c], [d, e, f]) = (shift.each_mut(), turn.each_mut());
    [a, b, c, d, e, f, size]
}

/// What the menu shows of `adjust`: each number from 0 to 1, a little over the middle for as it is made.
pub(crate) fn dials(mut adjust: Adjust) -> [f32; DIALS] {
    numbers(&mut adjust).map(|n| (f32::from(*n) + 128.0) / 255.0)
}

/// What the wearer does with what is worn.
#[derive(Debug, Default)]
pub(super) struct Dresser {
    /// What the player decided about each other player who is here, and who that is: told to the node until it says the same.
    lets: BTreeMap<PlayerId, (Identity, bool)>,
    /// How each part's thing is to sit, until the node says that it does.
    wants: [Option<Adjust>; 6],
    /// Seconds since that was last asked for.
    since: f32,
}

impl Dresser {
    /// Notes that the player lets `who`, known as `identity`, dress it, or not.
    pub fn decide(&mut self, who: PlayerId, identity: Identity, may: bool) {
        self.lets.insert(who, (identity, may));
    }

    /// What the player decided about `who`.
    pub fn decided(&self, who: PlayerId, identity: Identity) -> Option<bool> {
        let &(known, may) = self.lets.get(&who)?;
        (known == identity).then_some(may)
    }

    /// How the thing on `part` sits, or will.
    pub fn sits(&self, things: &Things, part: Part) -> Adjust {
        let now = || match things.all[&things.worn(things.you?, part)?].spot {
            Spot::Worn { adjust, .. } => Some(adjust),
            _ => None,
        };
        self.wants[part as usize].or_else(now).unwrap_or_default()
    }

    /// Sets number `k` of how the thing on `part` is to sit to what a dial says.
    pub fn dial(&mut self, things: &Things, part: Part, k: usize, value: f32) {
        let mut adjust = self.sits(things, part);
        if let Some(n) = numbers(&mut adjust).into_iter().nth(k) {
            *n = (value * 255.0 - 128.0).round() as i8;
        }
        self.wants[part as usize] = Some(adjust);
    }

    /// Asks for what is not yet as wanted, once in a while.
    pub fn ask(
        &mut self,
        things: &Things,
        players: Option<&BTreeMap<PlayerId, Remote>>,
        me: PlayerId,
        dt: f32,
        requests: &mut Vec<Request>,
    ) {
        self.since += dt;
        if let Some(players) = players {
            self.lets
                .retain(|who, (identity, _)| players.get(who).is_some_and(|r| r.who == *identity));
            // Compared for as long as that player is here: the node drops what comes too fast, and a "no" behind a "yes" that is
            // still on its way would look done.
            for (&who, &(_, may)) in &self.lets {
                let told = things.dressing.get(&who).copied().unwrap_or_default();
                if (told.may != may || told.asks) && self.since >= PAUSE {
                    self.since = 0.0;
                    requests.push(Request::MayDress { who, may });
                }
            }
        }
        for (part, wants) in Part::ALL.into_iter().zip(&mut self.wants) {
            let Some(adjust) = *wants else { continue };
            let worn = things.worn(me, part);
            let now = worn.map(|t| things.all[&t].spot);
            match worn.filter(|_| now != Some(Spot::Worn { by: me, part, adjust })) {
                Some(thing) if self.since >= PAUSE => {
                    self.since = 0.0;
                    requests.push(Request::Wear { thing, part, adjust });
                }
                Some(_) => {}
                None => *wants = None,
            }
        }
    }
}

/// The content id of the item that `thing` is one of.
pub(super) fn item_of(things: &Things, thing: ThingId) -> Option<AvatarId> {
    let item = things.items.get(usize::from(things.all.get(&thing)?.item))?;
    Some(AvatarId(item.package))
}

/// Puts on what the hands hold, as far as it is made for that. What is there already comes off, to where `off` says.
pub(super) fn put_on(
    things: &Things,
    shown: &std::collections::BTreeMap<ThingId, Shown>,
    me: PlayerId,
    hands: &mut [Grasp; 2],
    off: impl Fn(ThingId) -> Place,
    remembered: &HashMap<(AvatarId, u8), Adjust>,
    requests: &mut Vec<Request>,
) {
    let mut done = None;
    for (g, hand) in hands.iter_mut().zip(HANDS) {
        let Some((thing, part)) = wearable(things, shown, me, hand).filter(|(_, part)| done != Some(*part)) else {
            continue;
        };
        done = Some(part);
        if let Some(worn) = things.worn(me, part) {
            let place = off(worn);
            requests.push(Request::PutDown { thing: worn, place });
        }
        // If the node refuses, the hand puts it down after a while, like all that it has without wanting it.
        g.lets_go();
        let kept = item_of(things, thing).and_then(|item| remembered.get(&(item, part as u8)));
        let adjust = kept.copied().unwrap_or_default();
        requests.push(Request::Wear { thing, part, adjust });
    }
}

/// Puts what a hand holds onto `who`, who has to let this player: the first that is made to be worn, on a part that is free there.
pub(super) fn dress(
    things: &Things,
    shown: &std::collections::BTreeMap<ThingId, Shown>,
    me: PlayerId,
    who: PlayerId,
    hands: &mut [Grasp; 2],
    requests: &mut Vec<Request>,
) {
    if !things.dressing.get(&who).is_some_and(|d| d.lets) {
        return;
    }
    let held = (hands.iter_mut().zip(HANDS)).find_map(|(g, hand)| Some((g, wearable(things, shown, me, hand)?)));
    let Some((g, (thing, part))) = held else {
        return;
    };
    if matches!(things.all[&thing].spot, Spot::Held { waits: Some(_), .. }) {
        return;
    }
    // What is made for a hand may go on either.
    let other = match part {
        Part::LeftHand => Some(Part::RightHand),
        Part::RightHand => Some(Part::LeftHand),
        _ => None,
    };
    let free = [Some(part), other]
        .into_iter()
        .flatten()
        .find(|&p| things.worn(who, p).is_none());
    if let Some(part) = free {
        g.lets_go();
        requests.push(Request::Dress { thing, who, part });
    }
}

/// What `hand` holds and where it would be worn, if it is made for that.
pub(super) fn wearable(
    things: &Things,
    shown: &std::collections::BTreeMap<ThingId, Shown>,
    me: PlayerId,
    hand: Hand,
) -> Option<(ThingId, Part)> {
    let thing = things.held(me, hand)?;
    let (_, shape) = shown.get(&thing)?.island?;
    let part = match shape.wear?.part {
        item::Part::Head => Part::Head,
        item::Part::Face => Part::Face,
        item::Part::Back => Part::Back,
        item::Part::Hips => Part::Hips,
        // One hand puts it on the other.
        item::Part::Hand if hand == Hand::Left => Part::RightHand,
        item::Part::Hand => Part::LeftHand,
    };
    Some((thing, part))
}

/// Where a thing of that shape is while it is worn on `part`, which is at `body` ([`crate::Island::part`]). One that isn't made for that
/// part stands on its point.
pub fn worn(shape: &Shape, part: Part, adjust: &Adjust, body: &Pose) -> Pose {
    let made_for = |wear: &item::Wear| match wear.part {
        item::Part::Head => part == Part::Head,
        item::Part::Face => part == Part::Face,
        item::Part::Back => part == Part::Back,
        item::Part::Hand => matches!(part, Part::LeftHand | Part::RightHand),
        item::Part::Hips => part == Part::Hips,
    };
    let wear = match shape.wear.filter(made_for) {
        Some(wear) if part == Part::LeftHand => wear.left(),
        Some(wear) => wear,
        None => item::Wear {
            part: item::Part::Head,
            position: [shape.middle[0], shape.low, shape.middle[2]],
            rotation: Pose::IDENTITY.rot,
            width: 0.2,
        },
    };
    let share = |v: [i8; 3], most: f32| v.map(|n| f32::from(n) / 128.0 * most);
    let size = (body.scale / wear.width * (f32::from(adjust.size) / 128.0).exp2()).clamp(SCALES[0], SCALES[1]);
    let turned = mul(body.rot, turn(share(adjust.turn, Adjust::TURN)));
    let rot = qnormalize(mul(turned, conj(wear.rotation)));
    let shifted = scale(share(adjust.shift, Adjust::SHIFT), body.scale);
    let point = add(body.pos, rotate(body.rot, shifted));
    Pose {
        pos: sub(point, rotate(rot, scale(wear.position, size))),
        rot,
        scale: size,
    }
}

/// The turn about `v` by as many radians as it is long.
fn turn(v: Vec3) -> [f32; 4] {
    let angle = length(v);
    // sin(x / 2) / x, which is a half at 0.
    let s = if angle > 1e-4 { (angle / 2.0).sin() / angle } else { 0.5 };
    let [x, y, z] = scale(v, s);
    [x, y, z, (angle / 2.0).cos()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::Package;

    const MADE: Adjust = Adjust {
        shift: [0; 3],
        turn: [0; 3],
        size: 0,
    };

    /// The plain box, made for `part`, which is at `position` in it and as wide as the box.
    fn shape(part: item::Part, position: Vec3) -> Shape {
        let mut shape = Shape::of(&Package::new(civbb_corpus::items::unknown(), Vec::new()));
        shape.wear = Some(item::Wear {
            part,
            position,
            rotation: Pose::IDENTITY.rot,
            width: 0.1,
        });
        shape
    }

    fn body(rot: [f32; 4]) -> Pose {
        Pose {
            pos: [1.0, 2.0, 3.0],
            rot,
            scale: 0.4,
        }
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        length(sub(a, b)) < 1e-4
    }

    #[test]
    fn it_moves_as_the_dials_say_and_no_further() {
        let shape = shape(item::Part::Head, [0.0, 0.05, 0.0]);
        // Whichever way the head looks: the axes are its own.
        for rot in [
            Pose::IDENTITY.rot,
            civbb_core::math::euler_to_quat([10.0, 100.0, -20.0]),
        ] {
            let body = body(rot);
            let at = |adjust: Adjust| {
                let p = worn(&shape, Part::Head, &adjust, &body);
                let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
                let inside = |v| rotate(conj(rot), v);
                let point = inside(sub(p.point([0.0, 0.05, 0.0]), body.pos));
                (point, p.scale, axes.map(|a| inside(rotate(p.rot, a))))
            };
            let (point, size, [left, up, front]) = at(MADE);
            assert!(near(point, [0.0; 3]) && (size - 4.0).abs() < 1e-4);
            assert!(near(left, [1.0, 0.0, 0.0]) && near(up, [0.0, 1.0, 0.0]) && near(front, [0.0, 0.0, 1.0]));

            let (point, size, _) = at(Adjust {
                shift: [64, -128, 32],
                size: -128,
                ..MADE
            });
            // In halves of the head's 0.4 m.
            assert!(near(point, [0.1, -0.2, 0.05]), "{point:?}");
            assert!((size - 2.0).abs() < 1e-4);

            // Tilting takes the top to the front, turning the front to the left, leaning the left upwards; the point stays.
            let far = std::f32::consts::FRAC_1_SQRT_2;
            for (k, want) in [[0.0, far, far], [far, 0.0, far], [far, far, 0.0]]
                .into_iter()
                .enumerate()
            {
                let mut turn = [0; 3];
                turn[k] = -128;
                let (point, _, axes) = at(Adjust { turn, ..MADE });
                assert!(near(point, [0.0; 3]));
                turn[k] = 64;
                let (_, _, half) = at(Adjust { turn, ..MADE });
                // Of the axis that goes to the next one.
                let axis = [1, 2, 0][k];
                let back = axes[axis].map(f32::abs);
                assert!(near(back, want), "{k}: {back:?}");
                assert!(half[axis][[2, 0, 1][k]] > 0.3 && axes[axis][[2, 0, 1][k]] < -0.7, "{k}");
            }
        }
    }

    #[test]
    fn the_left_hand_wears_it_in_the_mirror() {
        let shape = shape(item::Part::Hand, [0.03, 0.0, 0.01]);
        let body = body(Pose::IDENTITY.rot);
        let at = |part| sub(worn(&shape, part, &MADE, &body).pos, body.pos);
        assert!(
            near(at(Part::RightHand), [-0.12, 0.0, -0.04]),
            "{:?}",
            at(Part::RightHand)
        );
        assert!(near(at(Part::LeftHand), [0.12, 0.0, -0.04]), "{:?}", at(Part::LeftHand));
        // On a part that it isn't made for it stands on the point.
        assert!(near(at(Part::Hips), [0.0; 3]));
    }
}
