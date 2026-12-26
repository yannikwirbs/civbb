//! Avatars of any size with a head of any size (ADR 0225): the lean one with a ball for a head, for what has to fit both.

use civbb_format::Document;
use civbb_format::hierarchy::HumanBone;
use civbb_format::math::Vec3;

use crate::items::ellipsoid;
use crate::world::Part;
use crate::{generate, lean};

/// The lean avatar `size` times as large, with a ball for a head that is `width` metres wide by then. It stands on the head bone,
/// and the eyes are at its middle.
pub fn headed(size: f32, width: f32) -> Document {
    let mut a = generate(&lean());
    let humanoid = a.avatar().and_then(|r| r.humanoid.clone()).expect("generated as one");
    let head = humanoid.node(HumanBone::Head).expect("generated humanoids have a head");
    let nodes = &a.hierarchy.nodes;
    let on_head: Vec<bool> = (0..nodes.len())
        .map(|i| i == head as usize || nodes[i].parent == Some(head))
        .collect();
    let mut neck: Vec3 = [0.0; 3];
    let mut node = Some(head);
    while let Some(n) = node {
        let at = nodes[n as usize].rest.translation;
        neck = std::array::from_fn(|k| neck[k] + at[k]);
        node = nodes[n as usize].parent;
    }

    // Off with the old one.
    for m in &mut a.meshes {
        let Some(skin) = &m.skin else { continue };
        let of_head = |i: &u32| {
            let joints = skin.vertex_joints[*i as usize]
                .iter()
                .zip(skin.vertex_weights[*i as usize]);
            joints.fold(0.0, |all, (&j, w)| {
                all + if on_head[skin.joints[j as usize] as usize] {
                    w
                } else {
                    0.0
                }
            }) > 0.5
        };
        let kept = m.indices.as_chunks::<3>().0.iter().filter(|t| !t.iter().any(of_head));
        m.indices = kept.flatten().copied().collect();
        m.submeshes.truncate(1);
        m.submeshes[0].index_count = m.indices.len() as u32;
    }
    let radius = width / size / 2.0;
    let mut ball = Part::default();
    for face in ellipsoid([0.0, radius, 0.0], [radius; 3]) {
        ball.face(&face);
    }
    let mut ball = ball.mesh("Ball", 0);
    ball.node = head;
    a.meshes.push(ball);

    a.hierarchy.nodes[0].rest.scale = [size; 3];
    let eyes = [neck[0], neck[1] + radius, neck[2] + radius].map(|c| c * size);
    a.avatar_mut().expect("generated as one").viewpoint = eyes;
    a.name = format!("headed {size} {width}");
    a
}

#[cfg(test)]
mod tests {
    use civbb_format::{Caps, validate};

    use super::*;

    #[test]
    fn they_are_avatars() {
        for (size, width) in [(0.3, 0.4), (1.0, 0.2), (2.0, 0.1)] {
            let a = headed(size, width);
            validate(&a, &Caps::default(), |_| true).unwrap_or_else(|e| panic!("{size} {width}: {e:?}"));
            assert!((a.avatar().unwrap().viewpoint[1] - (1.48 * size + width / 2.0)).abs() < 1e-3);
        }
    }
}
