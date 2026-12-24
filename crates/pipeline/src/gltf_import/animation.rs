//! glTF animations to clips: translation, rotation, scale and morph weight channels as Hermite keys, within the caps.

use civbb_format::animator::{Clip, Curve, Key, MeshProperty, NodeProperty, Target};
use civbb_format::mesh::MeshIndex;
use gltf::animation::{Interpolation, Property as GltfProperty};

use super::Importer;
use crate::accessor::floats;

impl Importer<'_> {
    pub(super) fn animations(&mut self) -> Result<Vec<Clip>, String> {
        let doc = self.doc;
        let (mut curves_left, mut keys_left) = (self.caps.curves, self.caps.keys);
        let mut clips = Vec::new();
        for (ai, anim) in doc.animations().enumerate() {
            let mut clip = Clip {
                name: anim.name().map_or_else(|| format!("animation{ai}"), str::to_owned),
                ..Clip::default()
            };
            for ch in anim.channels() {
                let err = |e: String| format!("animation {ai} channel {}: {e}", ch.index());
                let Some(at) = self.map[ch.target().node().index()] else {
                    self.warnings.push(format!(
                        "animation {ai}: channel {} targets a node outside the scene",
                        ch.index()
                    ));
                    continue;
                };
                let on_node = |property| Target::Node { node: at, property };
                let targets: Vec<Target> = match ch.target().property() {
                    GltfProperty::Translation => (0..3)
                        .map(|i| on_node(NodeProperty::Translation { component: i }))
                        .collect(),
                    GltfProperty::Rotation => (0..4)
                        .map(|i| on_node(NodeProperty::Rotation { component: i }))
                        .collect(),
                    GltfProperty::Scale => (0..3).map(|i| on_node(NodeProperty::Scale { component: i })).collect(),
                    GltfProperty::MorphTargetWeights => match self.node_meshes.get(&at) {
                        Some(&mi) => (0..self.meshes[mi].blend_shapes.len())
                            .map(|s| Target::Mesh {
                                mesh: mi as MeshIndex,
                                property: MeshProperty::Weight { shape: s as u32 },
                            })
                            .collect(),
                        None => return Err(err("morph weights on a node without a mesh".into())),
                    },
                };
                let s = ch.sampler();
                if s.input().dimensions().multiplicity() != 1 {
                    return Err(err("input is not scalar".into()));
                }
                let times = floats(&s.input(), &self.buffers, keys_left).map_err(err)?;
                if !times.iter().all(|t| t.is_finite()) || !times.windows(2).all(|w| w[0] < w[1]) {
                    return Err(err("key times not finite and strictly increasing".into()));
                }
                let cubic = s.interpolation() == Interpolation::CubicSpline;
                let stride = targets.len() * if cubic { 3 } else { 1 };
                // Checked before the output is read: without a buffer view it takes no bytes in the file.
                let used = times.len().saturating_mul(targets.len());
                keys_left = keys_left
                    .checked_sub(used)
                    .ok_or_else(|| err("key cap exceeded".into()))?;
                curves_left = curves_left
                    .checked_sub(targets.len())
                    .ok_or_else(|| err("curve cap exceeded".into()))?;
                let output = s.output();
                let count = output.count().checked_mul(output.dimensions().multiplicity());
                if count != times.len().checked_mul(stride) {
                    return Err(err("output count does not match input".into()));
                }
                let values = floats(&output, &self.buffers, output.count()).map_err(err)?;
                for (c, target) in targets.into_iter().enumerate() {
                    let keys = keys(&times, &values, c, stride, s.interpolation());
                    clip.curves.push(Curve { target, keys });
                }
                clip.length = clip.length.max(times.last().copied().unwrap_or(0.0));
            }
            if !clip.curves.is_empty() {
                clips.push(clip);
            }
        }
        if clips.len() > self.caps.clips {
            return Err(format!("{} clips exceeds cap {}", clips.len(), self.caps.clips));
        }
        Ok(clips)
    }
}

/// Hermite keys for component `c` of a sampler. Linear keys get the segment slopes, step keys infinite tangents.
fn keys(times: &[f32], values: &[f32], c: usize, stride: usize, interp: Interpolation) -> Vec<Key> {
    let cubic = interp == Interpolation::CubicSpline;
    let comps = if cubic { stride / 3 } else { stride };
    // Cubic spline outputs are (in tangent, value, out tangent) triples per key.
    let at = |k: usize, part: usize| values[k * stride + part * comps + c];
    let value = |k: usize| at(k, if cubic { 1 } else { 0 });
    let slope = |a: usize, b: usize| (value(b) - value(a)) / (times[b] - times[a]);
    (0..times.len())
        .map(|k| {
            let (in_tangent, out_tangent) = match interp {
                Interpolation::Step => (f32::INFINITY, f32::INFINITY),
                Interpolation::CubicSpline => (at(k, 0), at(k, 2)),
                Interpolation::Linear => (
                    if k > 0 { slope(k - 1, k) } else { 0.0 },
                    if k + 1 < times.len() { slope(k, k + 1) } else { 0.0 },
                ),
            };
            Key {
                time: times[k],
                value: value(k),
                in_tangent,
                out_tangent,
            }
        })
        .collect()
}
