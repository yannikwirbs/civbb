//! Holding a chain (ADR 0266): which bone is near something, how far a chain reaches, holding, letting go and posing.

use civbb_core::math::{Pose, length, sub};
use civbb_format::math::Vec3;

use super::{State, closest_between, closest_on, world_radius};
use crate::rig::Rig;
use crate::world::World;

/// A bone near what was asked about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    /// The particle to hold, counted from the chain root: the nearer end of the nearest bone that can be held.
    pub particle: u32,
    /// The distance to that bone less its radius, metres: below 0 inside it.
    pub gap: f32,
}

impl State {
    /// The bone of chain `chain` nearest to the segment from `from` to `to` (a point where both are the same), as last
    /// shown; `world` is the avatar's nodes after that step. `None` for a chain that lets nobody grab it, one the rig
    /// lacks, and before the first step.
    pub fn nearest(&self, rig: &Rig, world: &[Pose], chain: usize, from: Vec3, to: Vec3) -> Option<Near> {
        let ch = rig.chains.get(chain).filter(|ch| !ch.grab.is_none())?;
        if self.last.is_empty() || world.is_empty() {
            return None;
        }
        let world = World {
            poses: world,
            shapes: &[],
        };
        let range = ch.first as usize..(ch.first + ch.count) as usize;
        // What is fixed to a branching bone goes along with that one (ADR 0267).
        let free = |k: usize| !rig.pinned[k] && !rig.fixed[k];
        let bones = range.filter(|&k| free(k)).map(|k| {
            let p = rig.parent[k] as usize;
            let (a, b) = (self.out.pos[p], self.out.pos[k]);
            let (x, y) = closest_between(from, to, a, b);
            let end = if closest_on(a, b, y).1 < 0.5 && free(p) { p } else { k };
            Near {
                particle: end as u32 - ch.first,
                gap: length(sub(x, y)) - world_radius(rig, world, k),
            }
        });
        bones
            .filter(|n| n.gap.is_finite())
            .min_by(|a, b| a.gap.total_cmp(&b.gap))
    }

    /// Where the root of chain `chain` is, and the length of its longest path of bones as animated, as last shown;
    /// `None` for one the rig lacks and before the first step.
    pub fn span(&self, rig: &Rig, chain: usize) -> Option<(Vec3, f32)> {
        let ch = rig.chains.get(chain).filter(|_| !self.last.is_empty())?;
        let first = ch.first as usize;
        let long = (first..first + ch.count as usize).map(|mut k| {
            let mut sum = 0.0;
            while k > first {
                sum += length(self.out.rest[k]);
                k = rig.parent[k] as usize;
            }
            sum
        });
        Some((self.out.pos[first], long.fold(0.0, f32::max)))
    }

    /// Holds chain `chain`'s particle `particle` (counted from the chain root, 0) at world position `target`,
    /// moving it there each step until [`State::release`]. Whether this holder may is for the
    /// caller to ask ([`crate::rig::ChainRig::grab`]). Refused (false) if the chain lets nobody grab it or the
    /// particle is pinned or fixed. Grabbing clears a pose.
    pub fn grab(&mut self, rig: &Rig, chain: usize, particle: u32, target: Vec3) -> bool {
        let ch = &rig.chains[chain];
        let k = (ch.first + particle.min(ch.count)) as usize;
        if ch.grab.is_none() || particle >= ch.count || rig.pinned[k] || rig.fixed[k] {
            return false;
        }
        self.grab[chain] = Some((ch.first + particle, target));
        self.posed[chain] = None;
        true
    }

    /// Lets go of chain `chain`. With `pose` (and posing allowed to anybody) its current shape becomes its rest shape, relative
    /// to the chain's frame, until it is grabbed again or [`State::unpose`]d.
    pub fn release(&mut self, rig: &Rig, chain: usize, pose: bool) {
        self.grab[chain] = None;
        let ch = &rig.chains[chain];
        let Some(frame) = self.frame[chain] else { return };
        if pose && !ch.pose.is_none() {
            let range = ch.first as usize..(ch.first + ch.count) as usize;
            let pos = &self.p.pos;
            // No pose while the frame is scaled flat.
            self.posed[chain] = range
                .map(|k| match rig.parent[k] {
                    super::NO_PARENT => Some([0.0; 3]),
                    p => frame.local(sub(pos[k], pos[p as usize])),
                })
                .collect();
        }
    }

    /// Returns chain `chain` to its animated rest shape.
    pub fn unpose(&mut self, chain: usize) {
        self.posed[chain] = None;
    }
}
