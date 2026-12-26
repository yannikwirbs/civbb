//! Where things are worn on an avatar (ADR 0225): for each part of its body a point, axes and a width, measured once on the avatar
//! at rest, so that a hat fits a huge head and a small one, whatever the avatar's height.

use civbb_core::math::{
    Pose, add, conj, length, mul, rotate, scale, sub, transform_point, world_matrices, world_poses,
};
use civbb_format::Document;
use civbb_format::hierarchy::{HumanBone, Humanoid, NodeIndex};
use civbb_format::math::Vec3;
use civbb_protocol::thing::Part;

/// A part of a body, fixed to the node that moves it: in that node's space, the part's point, its axes as those of
/// [`civbb_format::item::Part`], and its width as the scale. Without a node it is in avatar space.
pub(crate) type Fixed = (Option<NodeIndex>, Pose);

/// The parts of `avatar`, by their numbers in [`Part::ALL`]. Of the hands it is only the width: where they are, the wrists say.
pub(crate) fn parts(avatar: &Document) -> [Fixed; 6] {
    let eyes = avatar.avatar().map_or([0.0, 1.0, 0.0], |a| a.viewpoint);
    let humanoid = avatar.avatar().and_then(|a| a.humanoid.as_ref());
    let nodes = &avatar.hierarchy.nodes;
    let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
    let locals: Vec<_> = nodes.iter().map(|n| n.rest).collect();
    let world = world_poses(&parents, Pose::IDENTITY, &locals);
    let matrices = world_matrices(&parents, Pose::IDENTITY, &locals);
    let place = |n: NodeIndex| transform_point(&matrices[n as usize], [0.0; 3]);
    let rest = Rest {
        eyes: eyes[1].max(0.01),
        place: &place,
        humanoid,
    };
    let surface = humanoid.map_or(Surface::default(), |h| Surface::new(avatar, h, &matrices));

    let mut parts = [(None, Pose::IDENTITY); 6];
    (parts[Part::Head as usize], parts[Part::Face as usize]) = rest.head(eyes, &surface);
    parts[Part::Back as usize] = rest.back(&surface);
    parts[Part::Hips as usize] = rest.hips(&surface);
    parts[Part::LeftHand as usize] = rest.hand([
        HumanBone::LeftHand,
        HumanBone::LeftMiddleProximal,
        HumanBone::LeftLowerArm,
    ]);
    parts[Part::RightHand as usize] = rest.hand([
        HumanBone::RightHand,
        HumanBone::RightMiddleProximal,
        HumanBone::RightLowerArm,
    ]);
    parts.map(|(node, part)| {
        let Some(n) = node else {
            return (None, part);
        };
        let bone = world[n as usize];
        let (back, size) = (conj(bone.rot), 1.0 / bone.scale.abs().max(f32::EPSILON));
        let fixed = Pose {
            pos: scale(rotate(back, sub(part.pos, place(n))), size),
            rot: mul(back, part.rot),
            scale: part.scale * size,
        };
        (Some(n), fixed)
    })
}

/// A part before it is fixed: its node, and where it is in avatar space.
type Found = (Option<NodeIndex>, Pose);

fn upright(pos: Vec3, width: f32) -> Pose {
    Pose {
        pos,
        rot: Pose::IDENTITY.rot,
        scale: width,
    }
}

/// The skeleton at rest, in avatar space.
struct Rest<'a> {
    /// The height of the eyes.
    eyes: f32,
    place: &'a dyn Fn(NodeIndex) -> Vec3,
    humanoid: Option<&'a Humanoid>,
}

impl Rest<'_> {
    fn node(&self, bone: HumanBone) -> Option<NodeIndex> {
        self.humanoid?.node(bone)
    }

    fn bone(&self, bone: HumanBone) -> Option<Vec3> {
        self.node(bone).map(self.place)
    }

    fn apart(&self, a: HumanBone, b: HumanBone) -> Option<f32> {
        Some(length(sub(self.bone(a)?, self.bone(b)?)))
    }

    /// `width` if it is one that somebody of this height may have, `share` of the eyes' height usually.
    fn sane(&self, width: Option<f32>, share: f32) -> f32 {
        let usual = share * self.eyes;
        let width = width.filter(|w| w.is_finite()).unwrap_or(usual);
        width.clamp(0.1 * usual, 10.0 * usual)
    }

    /// The top of the head and the face.
    fn head(&self, [x, y, z]: Vec3, surface: &Surface) -> (Found, Found) {
        let node = self.node(HumanBone::Head);
        let Some(neck) = self.bone(HumanBone::Head) else {
            // As a person's are.
            let top = [x, y + 0.07 * self.eyes, z - 0.05 * self.eyes];
            let width = 0.1 * self.eyes;
            return ((None, upright(top, width)), (None, upright([x, y, z], width)));
        };
        // Where the eyes are matters for their height only: some avatars look from a point before their face.
        let y = match (self.bone(HumanBone::LeftEye), self.bone(HumanBone::RightEye)) {
            (Some(l), Some(r)) if l[1].min(r[1]) > neck[1] => (l[1] + r[1]) / 2.0,
            _ => y,
        };
        // About half a head: what the lines below are spread over.
        let unit = self.sane(Some(y - neck[1]), 0.055);
        let [x, _, z] = neck;
        let at = |[dx, dy, dz]: Vec3| [x + dx * unit, y + dy * unit, z + dz * unit];
        const SKIN: &[u8] = &[HEAD, HEAD | UNDER];
        const HAIR: &[u8] = &[HEAD | UNDER];

        // From in front between the eyes, from behind beside the middle, where a tail of hair would be.
        let front = surface.side(SKIN, (2, 1.0), z, unit, [-0.1, 0.0, 0.1].map(|dx| at([dx, 0.0, 0.0])));
        let behind = [-0.6, -0.45, -0.3, 0.3, 0.45, 0.6].map(|dx| at([dx, 0.2, 0.0]));
        let rear = surface.side(HAIR, (2, -1.0), z, unit, behind);
        let middle = (front + rear) / 2.0;
        // The three heights and depths that `heights` spread, seen from either side.
        let across = |masks: &[u8], heights: [f32; 3]| {
            let lines = std::array::from_fn::<_, 9, _>(|i| {
                let [px, py, _] = at([0.0, heights[i / 3], 0.0]);
                [px, py, middle + [-0.3, 0.0, 0.3][i % 3] * unit]
            });
            let [left, right] = [1.0, -1.0].map(|side| surface.side(masks, (0, side), x, unit, lines));
            self.sane(Some(left - right), 0.1)
        };
        let face = across(SKIN, [0.0, 0.15, 0.3]);

        let crown = std::array::from_fn::<_, 9, _>(|i| {
            let [dx, dz] = [i % 3, i / 3].map(|k| (k as f32 - 1.0) * 0.15 * face);
            [x + dx, 0.0, middle + dz]
        });
        // Not up to the tip of a hat that is part of the avatar.
        let top = surface.side(HAIR, (1, 1.0), y, unit, crown).min(y + 1.5 * face);
        // Where a hat sits, all around: heads are often deeper than wide. Tails of hair and ears stand off further than a hat does.
        let brow = (top - y) / unit;
        let wide = across(HAIR, [0.3, 0.45, 0.6].map(|h| h * brow)).clamp(face, 1.5 * face);
        let deep = (front - rear).clamp(face, 1.5 * face);
        (
            (node, upright([x, top, middle], (wide + deep) / 2.0)),
            (node, upright([x, y, front], face)),
        )
    }

    /// Between the shoulders.
    fn back(&self, surface: &Surface) -> Found {
        let node = [HumanBone::UpperChest, HumanBone::Chest, HumanBone::Spine].into_iter();
        let node = node.filter_map(|b| self.node(b)).next();
        let arms = [HumanBone::LeftUpperArm, HumanBone::RightUpperArm];
        let width = self.sane(self.apart(arms[0], arms[1]), 0.2);
        let (Some(n), Some(l), Some(r)) = (node, self.bone(arms[0]), self.bone(arms[1])) else {
            return (None, upright([0.0, 0.8 * self.eyes, -0.07 * self.eyes], width));
        };
        let [x, y, _] = scale(add(l, r), 0.5);
        let y = y - 0.2 * width;
        let z = (self.place)(n)[2];
        let lines = [-0.25, -0.15, 0.15, 0.25].map(|dx| [x + dx * width, y, 0.0]);
        let z = surface.side(&[CHEST], (2, -1.0), z, 0.3 * width, lines);
        (node, upright([x, y, z], width))
    }

    /// The middle of the hips.
    fn hips(&self, surface: &Surface) -> Found {
        let node = self.node(HumanBone::Hips);
        let legs = self.apart(HumanBone::LeftUpperLeg, HumanBone::RightUpperLeg);
        let Some([x, y, z]) = self.bone(HumanBone::Hips) else {
            return (None, upright([0.0, 0.58 * self.eyes, 0.0], 0.19 * self.eyes));
        };
        let half = 0.9 * self.sane(legs, 0.11);
        let side = |axis, side, from, lines| surface.side(&[HIPS], (axis, side), from, half, lines);
        let along = [-0.3, 0.0, 0.3].map(|dx| [x + dx * half, y, 0.0]);
        let middle = (side(2, 1.0, z, along) + side(2, -1.0, z, along)) / 2.0;
        let along = [-0.2, 0.0, 0.2].map(|dz| [0.0, y, middle + dz * half]);
        let width = side(0, 1.0, x, along) - side(0, -1.0, x, along);
        (node, upright([x, y, middle], self.sane(Some(width), 0.19)))
    }

    /// From a wrist to the middle finger, by the forearm of a hand without one.
    fn hand(&self, [wrist, finger, elbow]: [HumanBone; 3]) -> Found {
        let forearm = || Some(0.36 * self.apart(wrist, elbow)?);
        let width = self.sane(self.apart(wrist, finger).or_else(forearm), 0.055);
        (self.node(wrist), upright(self.bone(wrist).unwrap_or_default(), width))
    }
}

/// What a surface belongs to: the head bone itself, what hangs below it (hair, ears), the upper body and the hips.
const HEAD: u8 = 1;
const UNDER: u8 = 2;
const CHEST: u8 = 4;
const HIPS: u8 = 8;

/// The triangles that show of those parts at rest, in avatar space.
#[derive(Default)]
struct Surface(Vec<(u8, [Vec3; 3])>);

impl Surface {
    fn new(avatar: &Document, humanoid: &Humanoid, matrices: &[[f32; 16]]) -> Surface {
        use HumanBone as H;
        let nodes = &avatar.hierarchy.nodes;
        let mut of = vec![0u8; nodes.len()];
        for (bones, mask) in [
            (&[H::Head][..], HEAD),
            (&[H::Spine, H::Chest, H::UpperChest], CHEST),
            (&[H::Hips, H::Spine, H::LeftUpperLeg, H::RightUpperLeg], HIPS),
        ] {
            for n in bones.iter().filter_map(|&b| humanoid.node(b)) {
                of[n as usize] |= mask;
            }
        }
        let mut active = vec![true; nodes.len()];
        // Parents come before their children.
        for (i, n) in nodes.iter().enumerate() {
            let parent = n.parent.map(|p| p as usize);
            active[i] = n.active && parent.is_none_or(|p| active[p]);
            if parent.is_some_and(|p| of[p] & (HEAD | UNDER) != 0) {
                of[i] |= UNDER;
            }
        }
        let mut triangles = Vec::new();
        let mut at: Vec<(u8, Vec3)> = Vec::new();
        for m in &avatar.meshes {
            if m.hidden || !active[m.node as usize] {
                continue;
            }
            let skin = m.skin.as_ref().filter(|s| !s.joints.is_empty());
            at.clear();
            at.extend(m.positions.iter().enumerate().map(|(i, &p)| {
                let Some(s) = skin else {
                    let n = m.node as usize;
                    return (of[n], transform_point(&matrices[n], p));
                };
                // By the joint that moves it most.
                let weights = s.vertex_weights[i].iter().zip(s.vertex_joints[i]);
                let joint = weights.max_by(|a, b| a.0.total_cmp(b.0)).map_or(0, |(_, j)| j as usize);
                let n = s.joints[joint] as usize;
                match of[n] {
                    0 => (0, p),
                    part => {
                        let p = transform_point(&s.inverse_bind[joint], p);
                        (part, transform_point(&matrices[n], p))
                    }
                }
            }));
            triangles.extend(m.indices.as_chunks::<3>().0.iter().filter_map(|t| {
                let corners = t.map(|i| at[i as usize]);
                let part = corners.iter().fold(0, |all, c| all | c.0);
                // A corner of another part was not moved to where it is.
                (corners.iter().all(|c| c.0 != 0)).then(|| (part, corners.map(|c| c.1)))
            }));
        }
        Surface(triangles)
    }

    /// Where along `axis` one meets the body that comes from its `side` (1 or -1) along each of the lines through `through`: the middle
    /// of what these find, so that one strand of hair doesn't count. The first of `masks` with anything `half` a quarter past
    /// `from`, the body's middle, decides. Of a body that is open there it is what lies furthest out, and of none at all `half`.
    fn side<const N: usize>(
        &self,
        masks: &[u8],
        (axis, side): (usize, f32),
        from: f32,
        half: f32,
        through: [Vec3; N],
    ) -> f32 {
        for mask in masks {
            let mut found = [0.0; N];
            let mut n = 0;
            for p in through {
                let hits = (self.0.iter().filter(|t| t.0 & mask != 0)).filter_map(|(_, t)| hit(t, axis, p));
                if let Some(at) = hits.map(|h| (h - from) * side).reduce(f32::max)
                    && at > 0.25 * half
                {
                    found[n] = at;
                    n += 1;
                }
            }
            if n > 0 {
                found[..n].sort_by(f32::total_cmp);
                return from + side * found[n / 2];
            }
        }
        let of = |t: &&(u8, [Vec3; 3])| masks.last().is_some_and(|mask| t.0 & mask != 0);
        let corners = self
            .0
            .iter()
            .filter(of)
            .flat_map(|(_, t)| t.iter().map(|c| (c[axis] - from) * side));
        let furthest = corners.reduce(f32::max).filter(|at| *at > 0.25 * half);
        from + side * furthest.unwrap_or(half)
    }
}

/// Where the line along `axis` through `p` meets a triangle.
fn hit([a, b, c]: &[Vec3; 3], axis: usize, p: Vec3) -> Option<f32> {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let area = |a: &Vec3, b: &Vec3| (a[u] - p[u]) * (b[v] - p[v]) - (a[v] - p[v]) * (b[u] - p[u]);
    let [wa, wb, wc] = [area(b, c), area(c, a), area(a, b)];
    let all = wa + wb + wc;
    let inside = (wa >= 0.0 && wb >= 0.0 && wc >= 0.0) || (wa <= 0.0 && wb <= 0.0 && wc <= 0.0);
    (inside && all != 0.0).then(|| (wa * a[axis] + wb * b[axis] + wc * c[axis]) / all)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use civbb_corpus::heads::headed;
    use civbb_format::mesh::Mesh;

    use super::*;
    use crate::{Island, Model};

    /// Every part of `avatar` at rest, standing somewhere, back in avatar space.
    fn at_rest(avatar: &Document) -> [Pose; 6] {
        let origin = Pose {
            pos: [5.0, 1.0, -3.0],
            rot: civbb_core::math::euler_to_quat([0.0, 70.0, 0.0]),
            scale: 2.0,
        };
        let mut island = Island::new(Arc::new(Model::new(avatar)), 0, true, origin);
        island.step(0.0, &mut Default::default());
        Part::ALL.map(|part| {
            let p = island.part(part);
            Pose {
                pos: scale(rotate(conj(origin.rot), sub(p.pos, origin.pos)), 0.5),
                rot: mul(conj(origin.rot), p.rot),
                scale: p.scale / 2.0,
            }
        })
    }

    fn near(a: Vec3, b: Vec3, within: f32) -> bool {
        length(sub(a, b)) < within
    }

    /// A box around `at` that follows the head.
    fn on_head(avatar: &mut Document, at: Vec3, half: Vec3) {
        let ball: &Mesh = avatar.meshes.last().expect("the ball");
        let mut m = ball.clone();
        let r = m.positions.iter().map(|p| p[1]).fold(0.0, f32::max) / 2.0;
        for p in &mut m.positions {
            // Of the ball, a cube nearly as large.
            *p = std::array::from_fn(|k| {
                let c = p[k] - if k == 1 { r } else { 0.0 };
                at[k] + (4.0 * c / r).clamp(-1.0, 1.0) * half[k]
            });
        }
        avatar.meshes.push(m);
    }

    #[test]
    fn a_head_is_measured_whatever_its_size_and_the_avatars() {
        for (size, width) in [(1.0, 0.2), (1.0, 0.6), (0.3, 0.3), (2.5, 0.2), (2.5, 1.5)] {
            let avatar = headed(size, width);
            let (neck, r) = (1.48 * size, width / 2.0);
            let check = |avatar: &Document, what: &str| {
                let [head, face, ..] = at_rest(avatar);
                let what = format!("{size} {width} {what}: {head:?} {face:?}");
                assert!(near(head.pos, [0.0, neck + width, 0.0], 0.06 * width), "{what}");
                assert!(near(face.pos, [0.0, neck + r, r], 0.04 * width), "{what}");
                for part in [head, face] {
                    assert!((0.85..1.1).contains(&(part.scale / width)), "{what}");
                    assert!(near(rotate(part.rot, [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0], 1e-3), "{what}");
                }
            };
            check(&avatar, "bald");
            // In the ball's space, which `size` makes larger. A strand that stands up, ears, and tails to both sides and behind.
            let r = r / size;
            let mut hairy = avatar.clone();
            on_head(&mut hairy, [0.0, 2.4 * r, 0.0], [0.05 * r, 0.6 * r, 0.05 * r]);
            for side in [-1.0, 1.0] {
                on_head(&mut hairy, [side * 0.7 * r, 2.1 * r, 0.0], [0.1 * r, 0.6 * r, 0.1 * r]);
            }
            on_head(&mut hairy, [0.0, 1.1 * r, -1.4 * r], [0.15 * r, 0.3 * r, 0.6 * r]);
            check(&hairy, "hairy");
        }
    }

    #[test]
    fn the_other_parts_are_where_the_body_is() {
        for size in [0.3, 1.0, 2.5] {
            let [_, _, back, left, right, hips] = at_rest(&headed(size, 0.2));
            // The lean avatar's: 0.3 m between the shoulders, at 1.37 m, 0.13 m thick, the hips at 0.95 m, forearms of 0.23 m.
            let near = |a: &Pose, b: Vec3| near(a.pos, scale(b, size), 0.02 * size);
            assert!(near(&back, [0.0, 1.31, -0.13]), "{size}: {back:?}");
            assert!(near(&hips, [0.0, 0.95, 0.0]), "{size}: {hips:?}");
            assert!(near(&left, [0.63, 1.37, 0.0]) && near(&right, [-0.63, 1.37, 0.0]));
            for (part, width) in [(back, 0.3), (hips, 0.25), (left, 0.083), (right, 0.083)] {
                assert!((part.scale / (width * size) - 1.0).abs() < 0.05, "{size}: {part:?}");
            }
            // The fingers point away from the body and the back of the hand up.
            for (hand, out) in [(left, 1.0), (right, -1.0)] {
                let turned = |axis, to| length(sub(rotate(hand.rot, axis), to)) < 0.02;
                assert!(turned([0.0, 0.0, 1.0], [out, 0.0, 0.0]) && turned([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]));
            }
        }
    }

    #[test]
    fn any_avatar_has_parts() {
        let mut none = headed(1.0, 0.2);
        none.avatar_mut().unwrap().humanoid = None;
        // Nothing to be seen, and eyes that are nowhere.
        let mut empty = headed(1.0, 0.2);
        empty.meshes.clear();
        let mut sunk = headed(1.0, 0.2);
        sunk.avatar_mut().unwrap().viewpoint = [0.0, -3.0, 1e5];
        for avatar in [&none, &empty, &sunk] {
            for part in at_rest(avatar) {
                assert!(part.pos.iter().chain(&part.rot).all(|c| c.is_finite()), "{part:?}");
                assert!(part.scale > 0.0 && part.scale < 10.0, "{part:?}");
            }
        }
        let [head, ..] = at_rest(&none);
        assert!(head.pos[1] > 1.5 && head.scale > 0.1, "{head:?}");
        let [head, ..] = at_rest(&empty);
        assert!((1.5..1.9).contains(&head.pos[1]) && head.scale > 0.08, "{head:?}");
    }
}
