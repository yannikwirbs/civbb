//! Touch on the player's hands (ADR 0136): a built-in receiver on each humanoid hand of the player's island, and a
//! controller pulse when another avatar's contact starts touching one.

use bevy_ecs::prelude::*;
use civbb_core::math::{Pose, conj, length, rotate, scale, sub, world_poses};
use civbb_dynamics::contact::{Receiver, Volume};
use civbb_format::Document;
use civbb_format::dynamics::{ContactShape, ReceiverKind};
use civbb_format::hierarchy::HumanBone;
use civbb_xr::Pulse;

use crate::island::Island;
use crate::player::Player;
use crate::vr::Haptics;

/// The broad built-in tags (ADR 0061): every standard sender of another avatar sends one of them.
pub const TAGS: [&str; 5] = ["Finger", "Foot", "Hand", "Head", "Torso"];
/// A hand's radius in metres when its middle finger is not mapped.
pub const HAND_RADIUS: f32 = 0.08;
/// The pulse on a hand that another avatar starts touching.
pub const TOUCH_PULSE: Pulse = Pulse {
    seconds: 0.015,
    frequency: 0.0,
    amplitude: 0.4,
};

/// The hand receivers of a humanoid with both hands mapped, left then right: a sphere over the palm, from the hand
/// bone halfway to the middle finger's first bone with three quarters of that length as its radius (else on the
/// hand bone, [`HAND_RADIUS`] at rest). Others' senders only, constant, writing nothing.
pub(crate) fn receivers(avatar: &Document) -> Option<[Receiver; 2]> {
    let humanoid = avatar.avatar()?.humanoid.as_ref()?;
    let nodes = &avatar.hierarchy.nodes;
    let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
    let rest: Vec<_> = nodes.iter().map(|n| n.rest).collect();
    let world = world_poses(&parents, Pose::IDENTITY, &rest);
    let hand = |bone, middle| {
        let node = humanoid.node(bone)?;
        let w = world[node as usize];
        let (position, radius) = match humanoid.node(middle) {
            Some(m) => {
                let local = scale(rotate(conj(w.rot), sub(world[m as usize].pos, w.pos)), 1.0 / w.scale);
                (scale(local, 0.5), 0.75 * length(local))
            }
            None => ([0.0; 3], HAND_RADIUS / w.scale),
        };
        Some(Receiver {
            volume: Volume {
                node,
                component: node,
                position,
                rotation: [0.0, 0.0, 0.0, 1.0],
                shape: ContactShape::Sphere { radius },
                tags: TAGS.map(String::from).to_vec(),
                local_only: true,
            },
            parameter: None,
            kind: ReceiverKind::Constant,
            allow_self: false,
            allow_others: true,
            min_velocity: 0.0,
            face: false,
        })
    };
    Some([
        hand(HumanBone::LeftHand, HumanBone::LeftMiddleProximal)?,
        hand(HumanBone::RightHand, HumanBone::RightMiddleProximal)?,
    ])
}

/// After the contact pass: gives the player's island its hand receivers (they count from the next pass) and pulses
/// each hand whose receiver was untouched in the last pass and is touched in this one.
pub(crate) fn touch_system(
    player: Res<Player>,
    mut haptics: ResMut<Haptics>,
    mut islands: Query<&mut Island>,
    mut last: Local<[bool; 2]>,
) {
    let Some(mut island) = player.island.and_then(|e| islands.get_mut(e).ok()) else {
        return;
    };
    let Some(now) = island.hands_touched() else {
        island.feel_hands();
        return;
    };
    for hand in 0..2 {
        if now[hand] && !last[hand] {
            haptics.pulse(hand, TOUCH_PULSE);
        }
    }
    *last = now;
}
