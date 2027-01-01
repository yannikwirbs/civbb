//! The world's pickups in the player's hands (ADRs 0303, 0306): which one each hand means, takes, uses, carries and lets
//! go of. What is held and what the scripts hear of it is [`crate::scripts`]'.

use std::collections::HashMap;

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;
use civbb_core::math::{add, conj, length, mul, rotate, sub, transform_point};
use civbb_core::schedule::Dt;
use civbb_format::Document;
use civbb_format::math::{Quat, Vec3};

use crate::aim::{Aim, Boxes, Kept, Kind};
use crate::controller::WorldMesh;
use crate::controls::Controls;
use crate::extract::Camera;
use crate::frame::Shows;
use crate::grabs::{Among, Grabs, Islands, size_of};
use crate::hands::Headset;
use crate::island::{Island, within};
use crate::menu::ExpressionMenu;
use crate::net::Network;
use crate::player::{Input, Player};
use crate::press::{PULL, Ringed, rays};
use crate::safety::Safety;
use crate::scripts::Scripts;
use crate::toys::Toys;
use crate::toys::reach::GOT;
use crate::toys::shape;
use crate::vr::Haptics;

/// How near to the palm a thing is touched, in metres, times the player's size.
const TOUCH: f32 = 0.1;
/// The left mouse button's and the pad's right trigger's `KeyCode`: what uses on the desktop.
const USE: [i32; 2] = [323, 345];
/// A wrist whose fingers point ahead and whose back of the hand is up, to the body.
const RAISED: Quat = [0.0, 1.0, 0.0, 0.0];

/// What each hand would take, and what its buttons were at the last look.
#[derive(Resource, Default)]
pub struct Pickups {
    targets: [Option<u32>; 2],
    closed: [bool; 2],
    pulled: [bool; 2],
    kept: [Kept; 2],
    /// The boxes of the pickups that have been near a hand.
    boxes: HashMap<u32, Ringed>,
}

impl Pickups {
    /// The object each hand means.
    pub(crate) fn targets(&self) -> [Option<u32>; 2] {
        self.targets
    }
}

/// What the other things a hand does ask of this one.
#[derive(SystemParam)]
pub(crate) struct InHands<'w> {
    scripts: Option<Res<'w, Scripts>>,
    pickups: Option<Res<'w, Pickups>>,
}

impl InHands<'_> {
    /// The hand holds a pickup.
    pub(crate) fn holds(&self, hand: usize) -> bool {
        self.scripts.as_ref().is_some_and(|s| s.holds(hand).is_some())
    }

    /// The hand means a pickup.
    pub(crate) fn means(&self, hand: usize) -> bool {
        self.pickups.as_ref().is_some_and(|p| p.targets[hand].is_some())
    }
}

/// How far `point` is from the boxes of one object's meshes, each where its node is drawn; infinite without any.
fn gap(boxes: &Ringed, island: &Island, point: Vec3) -> f32 {
    let each = boxes.boxes.iter().filter_map(|&(node, [lo, hi])| {
        let place = island.matrix(node);
        let at = within(&place, point)?;
        let near: Vec3 = std::array::from_fn(|k| at[k].max(lo[k]).min(hi[k]));
        Some(length(sub(transform_point(&place, near), point)))
    });
    each.fold(f32::INFINITY, f32::min)
}

impl Pickups {
    /// The nearest thing that `palm` touches.
    fn touched(&mut self, scripts: &Scripts, world: (&Island, &Document), palm: Vec3, reach: f32) -> Option<u32> {
        let (island, document) = world;
        let mut best: Option<(f32, u32)> = None;
        for node in scripts.takeables().filter(|&n| island.active()[n as usize]) {
            let boxes = self.boxes.entry(node).or_insert_with(|| {
                let mut boxes = Ringed::default();
                boxes.take(document, node);
                boxes
            });
            let gap = gap(boxes, island, palm);
            if gap <= reach && best.is_none_or(|(b, _)| gap < b) {
                best = Some((gap, node));
            }
        }
        best.map(|(_, node)| node)
    }
}

/// The system of `PosesIn` after [`crate::toys::reach::reach_system`] and before the bones': what the own hands do with
/// pickups.
pub(crate) fn pickups_system(
    (mut pickups, mut scripts): (ResMut<Pickups>, ResMut<Scripts>),
    (world, boxes, dt): (Res<WorldMesh>, Res<Boxes>, Res<Dt>),
    (mut input, controls): (Option<ResMut<Input>>, Option<Res<Controls>>),
    (player, camera): (Option<Res<Player>>, Option<Res<Camera>>),
    (headset, mut haptics, menu): (Headset, Option<ResMut<Haptics>>, Option<Res<ExpressionMenu>>),
    (toys, grabs): (Option<Res<Toys>>, Option<Res<Grabs>>),
    (net, safety, islands): (Option<Res<Network>>, Option<Res<Safety>>, Islands),
) {
    let shut = menu.is_some_and(|m| m.radial.is_open() || m.covered);
    let poses = headset.felt();
    // Followed while the menu is open too: a trigger held as it closes is no new pull.
    let mouse = controls.is_some_and(|c| USE.iter().any(|&code| c.pressed(code)));
    let pulls: [(bool, bool); 2] = std::array::from_fn(|h| {
        let was = pickups.pulled[h];
        let is = match &poses {
            // A bare hand that is closed uses with its index finger (ADR 0323).
            Some(p) => {
                (headset.used(h)).unwrap_or_else(|| p.0.fingers[h].is_some_and(|f| f.trigger >= PULL[usize::from(was)]))
            }
            None => mouse,
        };
        pickups.pulled[h] = is;
        (is, !was)
    });
    pickups.targets = [None; 2];
    // Kept only by the hands that look for something in this frame.
    let mut kept = std::mem::take(&mut pickups.kept);
    // At a desk the one mouse button is the right hand's if that holds something, else the left's.
    let mouse_hand = usize::from(scripts.holds(1).is_some());
    let (Some(input), Some(player)) = (input.as_deref_mut(), player) else {
        return;
    };
    let Ok((_, island, shows)) = islands.get(scripts.island()) else {
        return;
    };
    if island.world().is_empty() {
        return;
    }
    let document: &Document = &shows.0.avatar;
    let own = player.island.and_then(|e| islands.get(e).ok());
    let own = own.filter(|(_, own, _)| !own.world().is_empty());
    let (reach, rays) = rays(&player, camera.as_deref(), poses.as_ref(), own.map(|o| o.2));
    for h in 0..2 {
        let (takes, opens) = match input.grips {
            Some(closed) => {
                let was = std::mem::replace(&mut pickups.closed[h], closed[h]);
                (closed[h] && !was, !closed[h] && was)
            }
            None => (input.take[h], input.take[h]),
        };
        if let Some(node) = scripts.holds(h) {
            let gone = !island.active().get(node as usize).is_some_and(|&a| a);
            if opens || gone {
                scripts.let_go(h);
                // The key that lets go takes nothing else.
                input.take[h] = false;
                continue;
            }
            let (is, new) = pulls[h];
            let is = is && (poses.is_some() || h == mouse_hand);
            if !is || shut {
                scripts.using(h, false);
            } else if new {
                scripts.using(h, true);
            }
            continue;
        }
        let Some((_, own, own_shows)) = own else { continue };
        // A hand with a toy or a bone takes nothing.
        if shut || toys.as_ref().is_some_and(|t| t.busy(h)) || grabs.as_ref().is_some_and(|g| g.holds(h)) {
            continue;
        }
        let size = size_of(own, own_shows);
        let palm = shape::palm(&own.wrist(h), size);
        let touched = input
            .grips
            .and_then(|_| pickups.touched(&scripts, (island, document), palm, TOUCH * size));
        let meant = touched.map(|node| (node, palm)).or_else(|| {
            let ray = rays[h]?;
            let aim = Aim {
                world: &world,
                island,
                scripts: &scripts,
                document,
                boxes: &boxes,
                reach,
                dt: dt.0,
            };
            // At a desk only what the eyes meet.
            if poses.is_none() {
                return aim.met(ray, Kind::Take);
            }
            let meant = aim.meant(ray, Kind::Take, &mut kept[h]);
            pickups.kept[h] = kept[h];
            // A hand at hair or a tail takes no pickup that is only near its ray: closing, it grabs that.
            let grasps = || {
                let among = Among {
                    net: net.as_deref(),
                    safety: safety.as_deref(),
                    player: &player,
                    islands: &islands,
                };
                input.grips.is_some() && grabs.as_ref().is_some_and(|g| g.within_grasp(h, &among, palm, size))
            };
            meant
                .filter(|&(_, _, direct)| direct || !grasps())
                .map(|(node, point, _)| (node, point))
        });
        let Some((node, point)) = meant else { continue };
        pickups.targets[h] = Some(node);
        if !takes {
            continue;
        }
        // At a desk the hand has to rise first: the thing is turned to it as it will be then.
        let wrist = match input.grips {
            Some(_) => own.wrist(h).rot,
            None => mul(own.origin.rot, RAISED),
        };
        let place = island.matrix(node);
        let from = conj(wrist);
        let pos = rotate(from, sub([place[12], place[13], place[14]], point));
        let rot = mul(from, island.world()[node as usize].rot);
        if scripts.hold(h, node, pos, rot) {
            (input.take[h], pickups.targets[h]) = (false, None);
            if let Some(haptics) = &mut haptics {
                haptics.pulse(h, GOT);
            }
        }
    }
    // The bones take what is left of the keys; without them it is spent here.
    if grabs.is_none() {
        input.take = [false; 2];
    }
}

/// The system of [`civbb_core::schedule::Step::Avatars`] after the islands': what a hand holds goes where the hand is
/// now, and the scripts hear of it with their next frame.
pub(crate) fn carry_system(
    mut scripts: ResMut<Scripts>,
    player: Option<Res<Player>>,
    mut islands: Query<(&mut Island, &Shows)>,
) {
    let mut held = scripts.held();
    if held.iter().all(Option::is_none) {
        return;
    }
    let Some(Ok((own, shows))) = player.and_then(|p| p.island).map(|e| islands.get(e)) else {
        return;
    };
    let size = size_of(own, shows);
    let mut places = [None; 2];
    for (h, (place, held)) in places.iter_mut().zip(&mut held).enumerate() {
        *place = held.map(|held| {
            let wrist = own.wrist(h);
            let pos = add(shape::palm(&wrist, size), rotate(wrist.rot, held.pos));
            (held.node, pos, mul(wrist.rot, held.rot))
        });
    }
    // One may hang from the other: the lower node first.
    places.sort_by_key(|p| p.map(|p| p.0));
    let Ok((mut island, _)) = islands.get_mut(scripts.island()) else {
        return;
    };
    for (node, pos, rot) in places.into_iter().flatten() {
        if let Some(local) = island.carry(node, pos, rot) {
            scripts.carried(node, local);
        }
    }
}
