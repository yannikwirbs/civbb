//! Compute skinning and sparse blendshapes: once per mesh per frame, applying only shapes with non-zero weight
//! (design doc §6, ADR 0022).

use ash::vk;
use civbb_format::math::Mat4;

use crate::memory::{bytes, update};
use crate::scene::{MeshData, REST, SKINNED, Scene};
use crate::{Buffer, Context, MemoryLocation, Result};

const SPIRV: &[u8] = include_bytes!("../shaders/spv/skin.spv");
/// Fixed-point units per metre in the blendshape accumulator: 2^20, about a micrometre, range ±2 km.
pub const SCALE: f32 = 1_048_576.0;
const GROUP: u32 = 64;
const PUSH_SIZE: u32 = 64;
/// Groups in a row of `morph`'s dispatch (`ROW` in `skin.slang`): the most per dimension Vulkan guarantees.
const ROW: u32 = 65_535;

/// A shape with non-zero weight as the morph pass reads it: deltas `first .. first + count`, threads
/// `start .. start + count`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Active {
    /// First delta in the mesh's delta buffer.
    pub first: u32,
    /// Number of deltas.
    pub count: u32,
    /// First thread of the morph dispatch working on it.
    pub start: u32,
    /// Its weight.
    pub weight: f32,
}

/// Lists the shapes to apply into `out`: those with non-zero weight and at least one delta. `shapes` holds each
/// shape's first delta and delta count. Returns the number of threads (deltas) the morph pass runs.
pub fn active_shapes(shapes: &[(u32, u32)], weights: &[f32], out: &mut Vec<Active>) -> u32 {
    out.clear();
    let mut start = 0;
    for (&(first, count), &weight) in shapes.iter().zip(weights) {
        if weight != 0.0 && count > 0 {
            out.push(Active {
                first,
                count,
                start,
                weight,
            });
            start += count;
        }
    }
    start
}

/// The groups of a `morph` dispatch for `threads` deltas: rows of [`ROW`], as a mesh may have more than one holds.
fn rows(threads: u32) -> [u32; 2] {
    let n = threads.div_ceil(GROUP);
    [n.min(ROW), n.div_ceil(ROW)]
}

/// One skinned instance of a mesh: its per-frame joints and active shapes, its blendshape accumulator, and its
/// range of the scene's skinned buffer. Rest vertices and deltas are the mesh's, shared by every instance.
pub struct SkinnedMesh {
    /// The mesh's first rest vertex.
    rest: u32,
    shapes: Vec<(u32, u32)>,
    joints: Buffer,
    active: Buffer,
    accum: Buffer,
    base: u32,
    vertex_count: u32,
    joint_count: u32,
}

impl SkinnedMesh {
    /// Creates an instance of `mesh`, taking its output range from `scene`. A mesh without a skin is skinned to
    /// one joint: pass its node's world matrix.
    pub fn new(ctx: &Context, scene: &mut Scene, mesh: &MeshData) -> Result<Self> {
        let n = u64::from(mesh.vertex_count);
        let base = scene.alloc_skinned(ctx, mesh.vertex_count)?;
        use vk::BufferUsageFlags as U;
        let gpu = MemoryLocation::GpuOnly;
        let storage_dst = U::STORAGE_BUFFER | U::TRANSFER_DST;
        let mut made = Vec::with_capacity(3);
        for (name, size) in [
            ("skin joints", u64::from(mesh.joint_count) * 64),
            ("skin active", mesh.shapes.len() as u64 * 16),
            ("skin accum", n * 24),
        ] {
            match ctx.create_buffer(name, size, storage_dst, gpu) {
                Ok(b) => made.push(b),
                Err(e) => {
                    // SAFETY: nothing used them yet.
                    made.into_iter().for_each(|b| unsafe { ctx.destroy_buffer(b) });
                    scene.free_skinned(base, mesh.vertex_count);
                    return Err(e);
                }
            }
        }
        let [joints, active, accum] = made.try_into().unwrap_or_else(|_| unreachable!("three were made"));
        Ok(SkinnedMesh {
            rest: mesh.vertex_base,
            shapes: mesh.shapes.clone(),
            joints,
            active,
            accum,
            base,
            vertex_count: mesh.vertex_count,
            joint_count: mesh.joint_count,
        })
    }

    /// The instance's first vertex in [`Scene::skinned`]; its vertices follow in the mesh's order.
    pub fn base(&self) -> u32 {
        self.base
    }

    /// Number of vertices.
    pub fn vertex_count(&self) -> u32 {
        self.vertex_count
    }

    /// Number of joint matrices a frame passes (1 for a mesh without a skin).
    pub fn joint_count(&self) -> u32 {
        self.joint_count
    }

    /// Number of blendshapes, the length of a frame's weights.
    pub fn shape_count(&self) -> usize {
        self.shapes.len()
    }

    /// Destroys the instance's own buffers and frees its range of `scene`'s skinned buffer.
    ///
    /// # Safety
    ///
    /// The GPU no longer uses them.
    pub unsafe fn destroy(self, ctx: &Context, scene: &mut Scene) {
        scene.free_skinned(self.base, self.vertex_count);
        for b in [self.joints, self.active, self.accum] {
            // SAFETY: per the contract.
            unsafe { ctx.destroy_buffer(b) };
        }
    }
}

/// One mesh to skin this frame.
pub struct Job<'a> {
    /// The mesh.
    pub mesh: &'a SkinnedMesh,
    /// Skinning matrices (joint world matrix times inverse bind), [`SkinnedMesh::joint_count`] of them.
    pub joints: &'a [Mat4],
    /// Blendshape weights, [`SkinnedMesh::shape_count`] of them.
    pub weights: &'a [f32],
}

/// The skinning pipelines: `morph` and `skin` from one Slang module, buffers passed by address in push constants.
pub struct Skinning {
    layout: vk::PipelineLayout,
    morph: vk::Pipeline,
    skin: vk::Pipeline,
}

impl Skinning {
    /// Creates the pipelines.
    pub fn new(ctx: &Context) -> Result<Self> {
        let d = ctx.device();
        let code: Vec<u32> = SPIRV.as_chunks().0.iter().map(|&c| u32::from_le_bytes(c)).collect();
        let range = vk::PushConstantRange {
            stage_flags: vk::ShaderStageFlags::COMPUTE,
            offset: 0,
            size: PUSH_SIZE,
        };
        // SAFETY: valid create infos; the module is only needed while the pipelines are created.
        unsafe {
            let module = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let layout = d.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&[range]),
                None,
            );
            let layout = match layout {
                Ok(l) => l,
                Err(e) => {
                    d.destroy_shader_module(module, None);
                    return Err(e.into());
                }
            };
            let info = |name| {
                vk::ComputePipelineCreateInfo::default().layout(layout).stage(
                    vk::PipelineShaderStageCreateInfo::default()
                        .stage(vk::ShaderStageFlags::COMPUTE)
                        .module(module)
                        .name(name),
                )
            };
            let pipelines =
                d.create_compute_pipelines(vk::PipelineCache::null(), &[info(c"morph"), info(c"skin")], None);
            d.destroy_shader_module(module, None);
            match pipelines {
                Ok(p) => Ok(Skinning {
                    layout,
                    morph: p[0],
                    skin: p[1],
                }),
                Err((p, e)) => {
                    for p in p {
                        d.destroy_pipeline(p, None);
                    }
                    d.destroy_pipeline_layout(layout, None);
                    Err(e.into())
                }
            }
        }
    }

    /// Destroys the pipelines.
    ///
    /// # Safety
    ///
    /// The GPU no longer uses them.
    pub unsafe fn destroy(&self, device: &ash::Device) {
        // SAFETY: per the contract.
        unsafe {
            device.destroy_pipeline(self.morph, None);
            device.destroy_pipeline(self.skin, None);
            device.destroy_pipeline_layout(self.layout, None);
        }
    }

    /// Records skinning for every job, whose meshes are instances in `scene`: uploads joints and active shapes, clears the accumulators of meshes with
    /// active shapes, runs `morph` for those and `skin` for all, with three barriers in total. Ordering the outputs
    /// against their readers is the caller's: in a graph, the pass declares [`Scene::skinned`] as a compute write.
    ///
    /// # Safety
    ///
    /// `cmd` is recording on the device the pipelines and meshes were created on, outside a rendering scope.
    ///
    /// # Panics
    ///
    /// If a job's joint or weight count does not match its mesh.
    pub unsafe fn record(&self, device: &ash::Device, cmd: vk::CommandBuffer, scene: &Scene, jobs: &[Job]) {
        let mut active = Vec::new();
        let plans: Vec<(Vec<Active>, u32)> = jobs
            .iter()
            .map(|j| {
                assert_eq!(j.joints.len(), j.mesh.joint_count as usize, "joint matrix count");
                assert_eq!(j.weights.len(), j.mesh.shapes.len(), "blendshape weight count");
                let threads = active_shapes(&j.mesh.shapes, j.weights, &mut active);
                (active.clone(), threads)
            })
            .collect();
        use vk::AccessFlags2 as A;
        use vk::PipelineStageFlags2 as S;
        // SAFETY: per the contract; every buffer belongs to a live mesh and the dispatches stay within them.
        unsafe {
            // Last frame's reads and writes of the instances' own buffers finish before they are overwritten.
            barrier(
                device,
                cmd,
                S::COMPUTE_SHADER,
                A::SHADER_STORAGE_WRITE,
                S::ALL_TRANSFER,
                A::TRANSFER_WRITE,
            );
            for (job, (active, threads)) in jobs.iter().zip(&plans) {
                let m = job.mesh;
                update(
                    device,
                    cmd,
                    &m.joints,
                    0,
                    &bytes(&job.joints.iter().flatten().map(|x| x.to_bits()).collect::<Vec<_>>()),
                );
                if *threads > 0 {
                    let words: Vec<u32> = active
                        .iter()
                        .flat_map(|a| [a.first, a.count, a.start, a.weight.to_bits()])
                        .collect();
                    update(device, cmd, &m.active, 0, &bytes(&words));
                    device.cmd_fill_buffer(cmd, m.accum.handle, 0, vk::WHOLE_SIZE, 0);
                }
            }
            let rw = A::SHADER_STORAGE_READ | A::SHADER_STORAGE_WRITE;
            barrier(device, cmd, S::ALL_TRANSFER, A::TRANSFER_WRITE, S::COMPUTE_SHADER, rw);
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.morph);
            for (job, (active, threads)) in jobs.iter().zip(&plans) {
                if *threads > 0 {
                    self.push(device, cmd, scene, job.mesh, [active.len() as u32, *threads]);
                    let [x, y] = rows(*threads);
                    device.cmd_dispatch(cmd, x, y, 1);
                }
            }
            barrier(
                device,
                cmd,
                S::COMPUTE_SHADER,
                A::SHADER_STORAGE_WRITE,
                S::COMPUTE_SHADER,
                rw,
            );
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.skin);
            for (job, (active, threads)) in jobs.iter().zip(&plans) {
                self.push(device, cmd, scene, job.mesh, [active.len() as u32, *threads]);
                device.cmd_dispatch(cmd, job.mesh.vertex_count.div_ceil(GROUP), 1, 1);
            }
        }
    }

    /// # Safety
    ///
    /// As [`Skinning::record`].
    unsafe fn push(
        &self,
        device: &ash::Device,
        cmd: vk::CommandBuffer,
        scene: &Scene,
        m: &SkinnedMesh,
        [active, threads]: [u32; 2],
    ) {
        let mut push = Vec::with_capacity(PUSH_SIZE as usize);
        for address in [
            scene.rest().address + u64::from(m.rest) * REST,
            scene.deltas().address,
            m.active.address,
            m.joints.address,
            m.accum.address,
            scene.skinned().address + u64::from(m.base) * SKINNED,
        ] {
            push.extend(address.to_le_bytes());
        }
        push.extend(bytes(&[m.vertex_count, active, threads, SCALE.to_bits()]));
        // SAFETY: per the contract; the layout's range covers the 64 bytes.
        unsafe { device.cmd_push_constants(cmd, self.layout, vk::ShaderStageFlags::COMPUTE, 0, &push) };
    }
}

/// # Safety
///
/// `cmd` is recording outside a rendering scope.
unsafe fn barrier(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    src_stage: vk::PipelineStageFlags2,
    src_access: vk::AccessFlags2,
    dst_stage: vk::PipelineStageFlags2,
    dst_access: vk::AccessFlags2,
) {
    let b = vk::MemoryBarrier2::default()
        .src_stage_mask(src_stage)
        .src_access_mask(src_access)
        .dst_stage_mask(dst_stage)
        .dst_access_mask(dst_access);
    // SAFETY: per the contract.
    unsafe { device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&[b])) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dispatch_stays_within_the_guaranteed_groups() {
        let row = ROW * GROUP;
        assert_eq!([1, 64, 65].map(rows), [[1, 1], [1, 1], [2, 1]]);
        assert_eq!([row, row + 1].map(rows), [[ROW, 1], [ROW, 2]]);
        // The most deltas the format allows.
        let [x, y] = rows(40_000_000);
        assert!(x <= ROW && y <= ROW && u64::from(x) * u64::from(y) * u64::from(GROUP) >= 40_000_000);
    }
}
