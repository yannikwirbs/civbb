//! What a generated pose rests on, and the skin points of the poses that rest on skin (ADR 0329).

use civbb_core::math::transform_point;
use civbb_format::Document;
use civbb_format::hierarchy::{HumanBone, Humanoid, NodeIndex};
use civbb_format::math::{Mat4, Vec3};

use super::emotes::Emote;
use super::poses::{Kind, Style};

/// What a pose rests on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Rest {
    /// The human bones without the arms.
    Legs,
    /// The human bones without the fingers.
    Limbs,
    /// The skin; without enough of it [`Rest::Legs`].
    Skin,
    /// The skin where it is lower than [`Rest::Limbs`]: an emote that gets down from standing, or back up, and an
    /// avatar need not have skin on its legs.
    SkinAndLimbs,
}

impl Kind {
    pub(super) fn rests_on(self) -> Rest {
        match self {
            Kind::FloorSit | Kind::Lie => Rest::Skin,
            Kind::Emote(Emote::Die | Emote::GetUp) => Rest::SkinAndLimbs,
            Kind::Emote(_)
            | Kind::Gait {
                style: Style::Crawl, ..
            } => Rest::Limbs,
            _ => Rest::Legs,
        }
    }
}

pub(super) fn finger(bone: HumanBone) -> bool {
    bone as u8 >= HumanBone::LeftThumbMetacarpal as u8
}

pub(super) fn arm(bone: HumanBone) -> bool {
    use HumanBone::*;
    finger(bone)
        || matches!(
            bone,
            LeftShoulder
                | LeftUpperArm
                | LeftLowerArm
                | LeftHand
                | RightShoulder
                | RightUpperArm
                | RightLowerArm
                | RightHand
        )
}

/// At most this many vertices stand for the skin.
const MOST: usize = 16_384;
/// Fewer than this are no skin to rest on.
const FEWEST: usize = 100;
/// Skin farther than this many human scales from the avatar's origin is the work of nonsense weights or bind matrices.
const FARTHEST: f32 = 100.0;

/// A vertex: up to four joints' nodes and weights, and its place in each joint's space.
type Point = [(NodeIndex, f32, Vec3); 4];

/// The body's skin: vertices of shown meshes whose strongest joint is a human bone outside the arms. Blend shapes and
/// constraints are not applied.
pub(super) struct Skin(Vec<Point>);

impl Skin {
    pub(super) fn of(doc: &Document, h: &Humanoid) -> Self {
        let nodes = &doc.hierarchy.nodes;
        let mut body = vec![false; nodes.len()];
        for b in h.bones.iter().filter(|b| !arm(b.bone)) {
            if let Some(x) = body.get_mut(b.node as usize) {
                *x = true;
            }
        }
        let shown = |mut node: NodeIndex| {
            loop {
                let Some(n) = nodes.get(node as usize).filter(|n| n.active) else {
                    return false;
                };
                let Some(parent) = n.parent else {
                    return true;
                };
                node = parent;
            }
        };
        let mut found = Vec::new();
        for mesh in doc.meshes.iter().filter(|m| !m.hidden && shown(m.node)) {
            let Some(skin) = &mesh.skin else {
                continue;
            };
            let on_body: Vec<bool> = (skin.joints.iter())
                .map(|&j| body.get(j as usize) == Some(&true))
                .collect();
            for (v, (joints, weights)) in skin.vertex_joints.iter().zip(&skin.vertex_weights).enumerate() {
                let strongest = (0..4).fold(0, |a, k| if weights[k] > weights[a] { k } else { a });
                if on_body.get(usize::from(joints[strongest])) == Some(&true) {
                    found.push((mesh, skin, v));
                }
            }
        }
        let step = found.len().div_ceil(MOST).max(1);
        let points = (found.into_iter().step_by(step))
            .filter_map(|(mesh, skin, v)| {
                let p = *mesh.positions.get(v)?;
                let mut point: Point = [(0, 0.0, [0.0; 3]); 4];
                for (k, slot) in point.iter_mut().enumerate() {
                    let weight = skin.vertex_weights[v][k];
                    let j = usize::from(skin.vertex_joints[v][k]);
                    if weight > 0.0 {
                        *slot = (
                            *skin.joints.get(j)?,
                            weight,
                            transform_point(skin.inverse_bind.get(j)?, p),
                        );
                    }
                }
                Some(point)
            })
            .collect();
        Self(points)
    }

    /// The lowest height in the pose of the nodes' `world` matrices, the lowest 0.1 % left out as strays; `None`
    /// without enough skin, or when that height is not finite or absurd for an avatar of `human_scale`.
    pub(super) fn low(&self, world: &[Mat4], human_scale: f32) -> Option<f32> {
        if self.0.len() < FEWEST {
            return None;
        }
        let mut heights: Vec<f32> = (self.0.iter())
            .map(|point| {
                (point.iter())
                    .filter(|&&(_, weight, _)| weight > 0.0)
                    .filter_map(|&(n, weight, p)| Some(weight * transform_point(world.get(n as usize)?, p)[1]))
                    .sum()
            })
            .collect();
        let strays = (heights.len() / 1000).max(1);
        let low = *heights.select_nth_unstable_by(strays, f32::total_cmp).1;
        (low.is_finite() && low.abs() <= FARTHEST * human_scale).then_some(low)
    }
}
