//! Cost profile: counted and measured CPU, GPU, memory and network cost of content (design doc §8).

use std::collections::HashSet;
use std::mem::size_of_val;

use serde::{Deserialize, Serialize};

use crate::document::Document;
use crate::dynamics::Chain;
use crate::material::{AlphaMode, MaterialModel};
use crate::mesh::Mesh;

/// The cost of one piece of content, produced by the compiler and used by the runtime governor.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CostProfile {
    /// CPU inputs.
    pub cpu: CpuCost,
    /// GPU inputs.
    pub gpu: GpuCost,
    /// Memory.
    pub memory: MemoryCost,
    /// Network.
    pub network: NetworkCost,
}

impl CostProfile {
    /// Counts what a validated `document` costs without running it: nothing is measured (ADR 0210). Its textures take `textures`
    /// bytes decoded, and it takes `root` bytes encoded.
    pub fn count(document: &Document, textures: u64, root: u64) -> Self {
        let d = document;
        let n = |count: usize| count as u32;
        let layers = d.animator.iter().flat_map(|a| &a.layers);
        let bones: HashSet<u32> = (d.meshes.iter().filter_map(|m| m.skin.as_ref()))
            .flat_map(|s| s.joints.iter().copied())
            .collect();
        let pipelines: HashSet<_> = (d.materials.iter())
            .map(|m| {
                let model = std::mem::discriminant::<MaterialModel>(&m.model);
                (model, matches!(m.alpha, AlphaMode::Blend { .. }), m.double_sided)
            })
            .collect();
        let levels = d.meshes.iter().map(|m| m.lods.len()).max().unwrap_or(0) + 1;
        CostProfile {
            cpu: CpuCost {
                animator_layers: n(layers.clone().count()),
                animator_states: layers.map(|l| n(l.state_machine.states.len())).sum(),
                animated_curves: d.clips.iter().map(|c| n(c.curves.len())).sum(),
                bones: n(bones.len()),
                dynamic_chains: n(d.dynamics.chains.len()),
                dynamic_transforms: d.dynamics.chains.iter().map(|c| moved(d, c)).sum(),
                colliders: n(d.dynamics.colliders.len()),
                contacts: n(d.contacts.senders.len() + d.contacts.receivers.len()),
                constraints: n(d.constraints.len()),
                measured_us: None,
            },
            gpu: GpuCost {
                skinned_vertices: (d.meshes.iter().filter(|m| m.skin.is_some()))
                    .map(|m| n(m.positions.len()))
                    .sum(),
                blend_shapes: d.meshes.iter().map(|m| n(m.blend_shapes.len())).sum(),
                triangles_per_lod: (0..levels)
                    .map(|l| d.meshes.iter().map(|m| triangles(m, l)).sum())
                    .collect(),
                materials: n(d.materials.len()),
                pipelines: n(pipelines.len()),
                measured_us: None,
            },
            memory: MemoryCost {
                vram_bytes: textures + d.meshes.iter().map(buffers).sum::<u64>(),
                ram_bytes: root,
            },
            network: NetworkCost {
                synced_bits: d.state.synced_bits(),
            },
        }
    }
}

/// The nodes a chain moves: its root and what hangs from it, without what it ignores.
fn moved(document: &Document, chain: &Chain) -> u32 {
    let nodes = &document.hierarchy.nodes;
    let ignored: HashSet<u32> = chain.ignore.iter().copied().collect();
    let mut moves = vec![false; nodes.len()];
    // Parents come before their children.
    for (i, node) in (0..).zip(nodes) {
        let hangs = i == chain.root || node.parent.is_some_and(|p| moves[p as usize]);
        moves[i as usize] = hangs && !ignored.contains(&i);
    }
    moves.iter().filter(|m| **m).count() as u32
}

/// The triangles of a mesh at a level of detail; one with fewer levels stays at its last.
fn triangles(mesh: &Mesh, level: usize) -> u32 {
    let coarser = level.checked_sub(1).and_then(|l| mesh.lods.get(l).or(mesh.lods.last()));
    (coarser.map_or(&mesh.indices, |lod| &lod.indices).len() / 3) as u32
}

/// The bytes of a mesh's vertices, blend shapes and triangles.
fn buffers(mesh: &Mesh) -> u64 {
    let m = mesh;
    let skin = (m.skin.as_ref()).map_or(0, |s| {
        size_of_val(&s.vertex_joints[..]) + size_of_val(&s.vertex_weights[..])
    });
    let shapes: usize = m.blend_shapes.iter().map(|b| size_of_val(&b.deltas[..])).sum();
    let lods: usize = m.lods.iter().map(|l| size_of_val(&l.indices[..])).sum();
    let vertices = size_of_val(&m.positions[..]) + size_of_val(&m.normals[..]) + size_of_val(&m.tangents[..]);
    let uvs = size_of_val(&m.uv0[..]) + size_of_val(&m.uv1[..]);
    (vertices + uvs + skin + shapes + size_of_val(&m.indices[..]) + lods) as u64
}

/// Counted CPU work plus the measured time on reference hardware.
#[allow(missing_docs)]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CpuCost {
    pub animator_layers: u32,
    pub animator_states: u32,
    pub animated_curves: u32,
    pub bones: u32,
    pub dynamic_chains: u32,
    pub dynamic_transforms: u32,
    pub colliders: u32,
    pub contacts: u32,
    pub constraints: u32,
    /// Measured microseconds per frame on reference hardware; `None` until measured.
    pub measured_us: Option<f32>,
}

/// Counted GPU work plus the measured time on reference hardware.
#[allow(missing_docs)]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuCost {
    pub skinned_vertices: u32,
    pub blend_shapes: u32,
    /// Triangles at each LOD level, highest detail first.
    pub triangles_per_lod: Vec<u32>,
    pub materials: u32,
    pub pipelines: u32,
    /// Measured microseconds per frame on reference hardware; `None` until measured.
    pub measured_us: Option<f32>,
}

/// Memory at full detail.
#[allow(missing_docs)]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryCost {
    pub vram_bytes: u64,
    pub ram_bytes: u64,
}

/// Network cost.
#[allow(missing_docs)]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NetworkCost {
    pub synced_bits: u32,
}

/// Times measured by running a package on this machine (`civbb-client measure`, ADR 0032).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    /// `release`; debug builds refuse to measure.
    pub profile: String,
    /// The headless benchmark on one worker.
    pub cpu: CpuTimes,
    /// The viewer drawing offscreen; `None` without a Vulkan device.
    pub gpu: Option<GpuTimes>,
}

/// The benchmark's numbers for one avatar, stepped on one worker.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CpuTimes {
    /// Avatars stepped together.
    pub avatars: u32,
    /// Measured frames, after `warmup` frames.
    pub frames: u32,
    /// Warm-up frames.
    pub warmup: u32,
    /// Workers (1).
    pub threads: usize,
    /// Logical cores the OS reports.
    pub logical_cores: usize,
    /// Mean wall time per frame, milliseconds.
    pub ms_per_frame: f64,
    /// 99th percentile wall time per frame, milliseconds.
    pub ms_per_frame_p99: f64,
    /// Mean wall time per frame and avatar, milliseconds.
    pub ms_per_avatar: f64,
    /// CPU time per frame and avatar by system, milliseconds.
    pub systems_ms_per_avatar: std::collections::BTreeMap<String, f64>,
    /// The core the worker was pinned to (ADR 0080); `None` when it ran unpinned (not Windows, or the OS refused).
    #[serde(default)]
    pub pinned: Option<Pinned>,
}

/// The logical CPU a one-worker benchmark was pinned to (ADR 0080).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pinned {
    /// Logical CPU index (Windows: in processor group 0).
    pub logical_cpu: u32,
    /// The OS's efficiency class of that core: higher is faster, and no core in the machine has a higher one.
    pub efficiency_class: u8,
    /// The logical CPU the worker read after its last measured frame; differs from `logical_cpu` only if pinning
    /// did not hold.
    pub ran_on: u32,
}

/// The viewer's numbers for copies of one avatar drawn offscreen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuTimes {
    /// The device's name.
    pub device: String,
    /// Copies drawn.
    pub copies: u32,
    /// Measured frames, after the warm-up.
    pub frames: u32,
    /// Target size in pixels.
    pub width: u32,
    /// Target size in pixels.
    pub height: u32,
    /// Mean GPU time per frame from timestamps, milliseconds.
    pub gpu_ms_per_frame: f64,
    /// `gpu_ms_per_frame` divided by the copies.
    pub gpu_ms_per_avatar: f64,
    /// Mean CPU time per frame (simulation and draw preparation), milliseconds.
    pub cpu_ms_per_frame: f64,
    /// Mean CPU time per frame of the avatar systems alone, milliseconds.
    pub systems_ms_per_frame: f64,
    /// Draws in the last frame, all copies.
    pub draws: usize,
    /// Meshes skinned in the last frame, all copies.
    pub skinned_meshes: usize,
}

/// FLIP parity of a compiled avatar against reference images of the same states and views (ADR 0033).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Parity {
    /// What the reference images show: `source`, our renderer on the imported avatar before any compiler stage.
    pub reference: String,
    /// The camera rig both sides are rendered with.
    pub rig: Rig,
    /// FLIP's pixels per degree of visual angle.
    pub pixels_per_degree: f32,
    /// The traffic light's bounds.
    pub thresholds: Thresholds,
    /// Rest, then each parameter set away from its default on top of the state before.
    pub states: Vec<StateParity>,
    /// The worst state's light.
    pub light: Light,
}

/// Fixed cameras around an avatar, framed from its rest bounds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rig {
    /// Image size in pixels.
    pub width: u32,
    /// Image size in pixels.
    pub height: u32,
    /// Vertical field of view in radians.
    pub fov_y: f32,
    /// Background colour, linear RGB.
    pub background: [f32; 3],
    /// The views, in the order of each state's scores.
    pub views: Vec<RigView>,
}

/// One camera of the rig, avatar space (+Y up, the avatar faces +Z).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RigView {
    /// `front`, `left` and so on.
    pub name: String,
    /// Camera position.
    pub eye: [f32; 3],
    /// The point looked at.
    pub target: [f32; 3],
}

/// Traffic-light bounds on a view's FLIP error over the avatar's pixels: green when both the mean and the 99th
/// percentile are at most the green bounds, red when either is above the red bounds, yellow between.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Thresholds {
    pub green_mean: f32,
    pub green_p99: f32,
    pub red_mean: f32,
    pub red_p99: f32,
}

/// One state's scores.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StateParity {
    /// `rest`, or the parameter set in this state and its value (`Hat=1`).
    pub name: String,
    /// The worst view's light.
    pub light: Light,
    /// One score per rig view.
    pub views: Vec<ViewScore>,
}

/// FLIP error of one view over the pixels the avatar covers in either image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewScore {
    /// Mean error, 0 (identical) to 1.
    pub mean: f32,
    /// 99th percentile.
    pub p99: f32,
    /// Largest error.
    pub max: f32,
    /// Pixels covered by the avatar in either image.
    pub pixels: u32,
    /// The covered pixels inside both images' avatar, more than 1 px from either image's edge (#101).
    #[serde(default)]
    pub interior: Region,
    /// The other covered pixels: covered in one image only, or within 1 px of either image's edge.
    #[serde(default)]
    pub silhouette: Region,
}

/// FLIP error over part of a view's covered pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Region {
    /// Mean error, 0 (identical) to 1.
    pub mean: f32,
    /// 99th percentile.
    pub p99: f32,
    /// Pixels in the region.
    pub pixels: u32,
}

/// A parity traffic light (design doc §10): green publishes, yellow publishes with a note, red needs a fix.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Light {
    #[default]
    Green,
    Yellow,
    Red,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::sample_avatar;

    #[test]
    fn everything_is_counted_and_nothing_measured() {
        let mut a = sample_avatar();
        // A second chain from the top, which leaves out what the first one moves.
        a.dynamics.chains.push(a.dynamics.chains[0].clone());
        (a.dynamics.chains[1].root, a.dynamics.chains[1].ignore) = (0, vec![1]);
        let c = CostProfile::count(&a, 1000, 7);
        assert_eq!((c.cpu.dynamic_chains, c.cpu.dynamic_transforms), (2, 2));
        assert_eq!((c.cpu.bones, c.cpu.animated_curves), (1, 1));
        assert_eq!((c.gpu.skinned_vertices, c.gpu.blend_shapes), (3, 1));
        assert_eq!((c.gpu.materials, c.gpu.pipelines), (1, 1));
        assert_eq!(c.gpu.triangles_per_lod, [1]);
        // Three vertices of 12 + 12 + 8 bytes with 8 + 16 of skin, one delta of 28, three indices.
        assert_eq!(c.memory.vram_bytes, 1000 + 3 * 56 + 28 + 12);
        assert_eq!((c.memory.ram_bytes, c.network.synced_bits), (7, 1));
        assert_eq!((c.cpu.measured_us, c.gpu.measured_us), (None, None));

        // A mesh without levels stays as it is in a coarser one of the others.
        let mut lean = a.meshes[0].clone();
        lean.lods = vec![crate::mesh::Lod::default(); 2];
        a.meshes.push(lean);
        assert_eq!(CostProfile::count(&a, 0, 0).gpu.triangles_per_lod, [2, 1, 1]);
    }
}
