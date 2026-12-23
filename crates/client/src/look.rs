//! Automatic eyes (design doc §7, ADR 0168): the system that lets every avatar blink and look at the nearest head in view,
//! run by the viewer only; an island whose eyes it never advances, as in parity renders, keeps the animated ones.

use bevy_ecs::prelude::*;
use civbb_core::schedule::Dt;
use civbb_format::math::Vec3;

use crate::island::Island;

/// The system of `Avatars` before the islands' step: advances every island's eyes, which see the heads where the last
/// frame left them.
pub(crate) fn look_system(dt: Res<Dt>, mut islands: Query<&mut Island>, mut heads: Local<Vec<(u64, Vec3)>>) {
    heads.clear();
    heads.extend(islands.iter().filter_map(|i| Some((i.id, i.eye_point()?))));
    heads.sort_unstable_by_key(|h| h.0);
    for mut island in &mut islands {
        island.advance_eyes(dt.0, &heads);
    }
}
