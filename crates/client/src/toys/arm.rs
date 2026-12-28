//! The arms of a player at a desktop (ADR 0222): a hand that holds something raises it in front of the face, so that the player
//! sees it too, and goes back down without it; so does one that holds a bone (ADR 0266). Whose hands are tracked holds it where
//! they are.

use bevy_ecs::prelude::*;
use civbb_core::math::{Pose, add, conj, mul, nlerp, rotate, scale, sub};
use civbb_core::schedule::Dt;
use civbb_format::math::Vec3;
use civbb_protocol::pose::rotation;
use civbb_protocol::thing::{Hand, Spot};

use super::shape::TALL;
use super::{Toy, Toys};
use crate::frame::Shows;
use crate::grabs::Grabs;
use crate::island::Island;
use crate::net::Network;
use crate::pickups::InHands;
use crate::player::{FloorPose, Player, Posture};
use crate::tracking::Trackers;

/// Seconds that raising a hand takes, and lowering it.
const RAISE: f32 = 0.25;
/// The wrist from the head bone, of the left hand of an avatar whose eyes are at [`TALL`], and the point its elbow is bent towards.
const WRIST: Vec3 = [0.2, -0.14, 0.4];
const ELBOW: Vec3 = [0.6, -0.8, -0.2];

/// One arm, in avatar space.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Arm {
    /// 0 down, 1 raised.
    up: f32,
    /// Where the wrist was when it began, and where it is raised to.
    way: Option<[Pose; 2]>,
}

/// The system of `PosesIn` after [`super::reach::reach_system`].
pub(crate) fn arms_system(
    (dt, player): (Res<Dt>, Res<Player>),
    toys: Res<Toys>,
    (net, grabs, in_hands): (Option<Res<Network>>, Option<Res<Grabs>>, InHands),
    trackers: Option<Res<Trackers>>,
    mut islands: Query<(&mut Island, &Shows), Without<Toy>>,
    mut arms: Local<[Arm; 2]>,
) {
    let Some((mut island, shows)) = player.island.and_then(|e| islands.get_mut(e).ok()) else {
        return;
    };
    if trackers.is_some() {
        return;
    }
    let things = toys.things(net.as_deref());
    let down = player.floor_pose == Some(FloorPose::Lying) || player.posture == Posture::Prone;
    // The head and the wrists are of the last step: into avatar space by where it stood then, not where it stands now.
    let last = island.stepped;
    let eyes = shows.0.avatar.avatar().map_or(TALL, |a| a.viewpoint[1]);
    let inside = |p: Vec3| scale(rotate(conj(last.rot), sub(p, last.pos)), 1.0 / last.scale);
    let head = island.head().map_or([0.0, eyes, 0.0], inside);
    for (h, arm) in arms.iter_mut().enumerate() {
        let (hand, side) = [(Hand::Left, 1.0), (Hand::Right, -1.0)][h];
        let held = things.and_then(|t| Some(t.all[&t.held(t.you?, hand)?].spot));
        // The wrist's rotation: for a thing so that it stands upright and faces where the avatar does, for a bone with the fingers
        // forward and the back of the hand up.
        let raised = match held {
            _ if down => None,
            Some(Spot::Held { grip, .. }) => Some(conj(rotation::decode(grip.offset.rot))),
            _ => (grabs.as_ref().is_some_and(|g| g.holds(h)) || in_hands.holds(h)).then_some([0.0, 1.0, 0.0, 0.0]),
        };
        let by = if raised.is_some() { dt.0 } else { -dt.0 };
        arm.up = (arm.up + by / RAISE).clamp(0.0, 1.0);
        if arm.up == 0.0 {
            if arm.way.take().is_some() {
                (island.targets.hands[h], island.targets.elbows[h]) = (None, None);
            }
            continue;
        }
        let reach = |[x, y, z]: Vec3| add(head, scale([side * x, y, z], eyes / TALL));
        let [from, to] = arm.way.get_or_insert_with(|| {
            let wrist = island.wrist(h);
            let from = Pose {
                pos: inside(wrist.pos),
                rot: mul(conj(last.rot), wrist.rot),
                scale: 1.0,
            };
            [from; 2]
        });
        if let Some(turn) = raised {
            to.rot = turn;
        }
        to.pos = reach(WRIST);
        let t = arm.up * arm.up * (3.0 - 2.0 * arm.up);
        let wrist = Pose {
            pos: add(from.pos, scale(sub(to.pos, from.pos), t)),
            rot: nlerp(from.rot, to.rot, t),
            scale: 1.0,
        };
        island.reach(h, &wrist, reach(ELBOW));
    }
}
