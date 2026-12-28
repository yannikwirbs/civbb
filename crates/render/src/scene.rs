//! The GPU-resident data draws reach: shared rest-vertex, attribute, blendshape, index and skinned-vertex buffers,
//! one material buffer and the bindless textures (design doc §6 "GPU-driven path", ADR 0023).

use ash::vk;
use civbb_format::material::{AlphaMode, Material};
use civbb_format::mesh::{Mesh, Submesh};

use crate::material::{MATERIAL_WORDS, PipelineKey, pack};
use crate::memory::bytes;
use crate::pool::Pool;
use crate::texture::Textures;
use crate::{Buffer, Context, Result};

/// Bytes per rest vertex (`Vertex` in `skin.slang`): position, normal, tangent, joints, weights.
pub(crate) const REST: u64 = 80;
/// Bytes per attribute vertex: UV0 and UV1.
const ATTRS: u64 = 16;
/// Bytes per blendshape delta (`Delta` in `skin.slang`).
const DELTA: u64 = 32;
/// Bytes per skinned vertex: position, normal, tangent.
pub(crate) const SKINNED: u64 = 48;

/// How much the shared buffers hold, in elements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capacity {
    /// Rest vertices of all meshes (and their attributes).
    pub vertices: u32,
    /// Indices of all meshes.
    pub indices: u32,
    /// Blendshape deltas of all meshes.
    pub deltas: u32,
    /// Skinned vertices of all mesh instances.
    pub skinned: u32,
    /// Materials.
    pub materials: u32,
}

impl Capacity {
    /// What `meshes` need once each, with `instances` skinned copies and `materials` materials.
    pub fn for_meshes<'m>(meshes: impl IntoIterator<Item = &'m Mesh>, instances: u32, materials: u32) -> Self {
        let mut c = Capacity {
            materials,
            ..Capacity::default()
        };
        for m in meshes {
            c.vertices += m.positions.len() as u32;
            c.indices += m.indices.len() as u32;
            c.deltas += m.blend_shapes.iter().map(|s| s.deltas.len() as u32).sum::<u32>();
        }
        c.skinned = c.vertices * instances;
        c
    }
}

/// A mesh in the shared buffers: where its vertices, indices and blendshape deltas start.
#[derive(Clone, Debug)]
pub struct MeshData {
    /// First rest vertex (and attribute vertex).
    pub(crate) vertex_base: u32,
    pub(crate) vertex_count: u32,
    /// First index.
    pub(crate) index_base: u32,
    index_count: u32,
    /// Its first delta and delta count, all shapes together.
    deltas: (u32, u32),
    /// Each shape's first delta in the shared delta buffer and its delta count.
    pub(crate) shapes: Vec<(u32, u32)>,
    pub(crate) joint_count: u32,
    pub(crate) submeshes: Vec<Submesh>,
}

impl MeshData {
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

    /// The index ranges, one per material, as in the source mesh.
    pub fn submeshes(&self) -> &[Submesh] {
        &self.submeshes
    }
}

/// A material in the material buffer and how its draws are grouped and ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialId {
    /// Index in the material buffer.
    pub index: u32,
    /// The pipeline it draws with.
    pub key: PipelineKey,
    /// Unity render queue, ordering blended draws.
    pub queue: i32,
    /// Its draws write depth: all but some of the blended (ADR 0274).
    pub depth: bool,
    /// The pipeline of its outline draw, if it has an outline (ADR 0034).
    pub outline: Option<PipelineKey>,
}

/// Every mesh, material and texture the GPU draws from, in shared buffers that hand out ranges, take them back and
/// grow when full (ADR 0163).
pub struct Scene {
    /// Rest vertices and their attributes.
    vertices: Pool,
    deltas: Pool,
    indices: Pool,
    skinned: Pool,
    materials: Pool,
    textures: Textures,
    outgrown: Vec<Buffer>,
}

impl Scene {
    /// Creates the shared buffers and the empty texture array.
    pub fn new(ctx: &Context, capacity: Capacity) -> Result<Self> {
        let storage = vk::BufferUsageFlags::STORAGE_BUFFER;
        let index = vk::BufferUsageFlags::INDEX_BUFFER;
        let record = MATERIAL_WORDS as u64 * 4;
        let c = capacity;
        let vertices = vec![
            ("scene rest vertices", REST, storage),
            ("scene attributes", ATTRS, storage),
        ];
        let mut pools = Vec::with_capacity(5);
        let made = [
            (c.vertices, true, vertices),
            (c.deltas, true, vec![("scene deltas", DELTA, storage)]),
            (c.indices, true, vec![("scene indices", 4, index)]),
            // Every frame skins what it draws, so nothing in it is worth copying.
            (c.skinned, false, vec![("scene skinned vertices", SKINNED, storage)]),
            (c.materials, true, vec![("scene materials", record, storage)]),
        ]
        .into_iter()
        .try_for_each(|(n, kept, kinds)| Pool::new(ctx, n, kept, kinds).map(|p| pools.push(p)));
        let textures = match made.and_then(|()| Textures::new(ctx)) {
            Ok(t) => t,
            Err(e) => {
                // SAFETY: nothing used them yet.
                pools.into_iter().for_each(|p| unsafe { p.destroy(ctx) });
                return Err(e);
            }
        };
        let [vertices, deltas, indices, skinned, materials] =
            pools.try_into().unwrap_or_else(|_| unreachable!("five were made"));
        Ok(Scene {
            vertices,
            deltas,
            indices,
            skinned,
            materials,
            textures,
            outgrown: Vec::new(),
        })
    }

    /// Makes room for `extra` more of everything, so that adding it grows nothing unless the free ranges are too
    /// short. What has too little moves to buffers at least twice as large, contents and all; the old ones wait in
    /// [`Scene::take_outgrown`]. Buffers read from the scene before this are out of date.
    pub fn reserve(&mut self, ctx: &Context, extra: Capacity) -> Result<()> {
        let old = &mut self.outgrown;
        self.vertices.reserve(ctx, extra.vertices, old)?;
        self.indices.reserve(ctx, extra.indices, old)?;
        self.deltas.reserve(ctx, extra.deltas, old)?;
        self.skinned.reserve(ctx, extra.skinned, old)?;
        self.materials.reserve(ctx, extra.materials, old)
    }

    /// Gives back the memory past the last element taken in each buffer, as [`Scene::reserve`] by moving to new ones: for
    /// room made for something that then did not fit.
    pub fn trim(&mut self, ctx: &Context) -> Result<()> {
        let old = &mut self.outgrown;
        self.vertices.trim(ctx, old)?;
        self.indices.trim(ctx, old)?;
        self.deltas.trim(ctx, old)?;
        self.skinned.trim(ctx, old)?;
        self.materials.trim(ctx, old)
    }

    /// The buffers replaced by others since the last call, to be destroyed once the GPU no longer uses them.
    pub fn take_outgrown(&mut self) -> Vec<Buffer> {
        std::mem::take(&mut self.outgrown)
    }

    /// Uploads a mesh's rest vertices, attributes, indices and blendshape deltas; takes nothing when it fails.
    ///
    /// # Panics
    ///
    /// If a joint, index or delta vertex is out of range ([`civbb_format::validate`] rules them out).
    pub fn add_mesh(&mut self, ctx: &Context, mesh: &Mesh) -> Result<MeshData> {
        let n = mesh.positions.len();
        let joint_count = mesh.skin.as_ref().map_or(1, |s| s.joints.len().max(1));
        let mut rest = Vec::with_capacity(n * 20);
        let mut attrs = Vec::with_capacity(n * 4);
        for v in 0..n {
            let p = mesh.positions[v];
            let nrm = mesh.normals.get(v).copied().unwrap_or_default();
            let t = mesh.tangents.get(v).copied().unwrap_or_default();
            let (j, w) = match &mesh.skin {
                Some(s) => (s.vertex_joints[v], s.vertex_weights[v]),
                None => ([0; 4], [1.0, 0.0, 0.0, 0.0]),
            };
            assert!(
                j.iter().all(|&j| (j as usize) < joint_count),
                "joint index out of range"
            );
            rest.extend([p[0], p[1], p[2], 0.0, nrm[0], nrm[1], nrm[2], 0.0].map(f32::to_bits));
            rest.extend(t.map(f32::to_bits));
            rest.extend(j.map(u32::from));
            rest.extend(w.map(f32::to_bits));
            let uv0 = mesh.uv0.get(v).copied().unwrap_or_default();
            // A mesh without a second UV set reads the first in its place, as Unity does.
            let uv1 = if mesh.uv1.is_empty() {
                uv0
            } else {
                mesh.uv1.get(v).copied().unwrap_or_default()
            };
            attrs.extend([uv0[0], uv0[1], uv1[0], uv1[1]].map(f32::to_bits));
        }
        assert!(
            mesh.indices.iter().all(|&i| (i as usize) < n),
            "vertex index out of range"
        );
        let delta_count: usize = mesh.blend_shapes.iter().map(|s| s.deltas.len()).sum();
        let mut shapes = Vec::with_capacity(mesh.blend_shapes.len());
        let mut deltas = Vec::with_capacity(delta_count * 8);
        for s in &mesh.blend_shapes {
            shapes.push(((deltas.len() / 8) as u32, s.deltas.len() as u32));
            for d in &s.deltas {
                assert!((d.vertex as usize) < n, "delta vertex out of range");
                let (p, nrm) = (d.position, d.normal);
                deltas.extend([p[0].to_bits(), p[1].to_bits(), p[2].to_bits(), d.vertex]);
                deltas.extend([nrm[0], nrm[1], nrm[2], 0.0].map(f32::to_bits));
            }
        }
        // Counts stay 0 until their range is taken.
        let mut data = MeshData {
            vertex_base: 0,
            vertex_count: 0,
            index_base: 0,
            index_count: 0,
            deltas: (0, 0),
            shapes,
            joint_count: joint_count as u32,
            submeshes: mesh.submeshes.clone(),
        };
        let added = (|| -> Result<()> {
            let delta_base = self.deltas.alloc(ctx, delta_count, &mut self.outgrown)?;
            data.deltas = (delta_base, delta_count as u32);
            data.shapes.iter_mut().for_each(|(first, _)| *first += delta_base);
            data.vertex_base = self.vertices.alloc(ctx, n, &mut self.outgrown)?;
            data.vertex_count = n as u32;
            data.index_base = self.indices.alloc(ctx, mesh.indices.len(), &mut self.outgrown)?;
            data.index_count = mesh.indices.len() as u32;
            let v = u64::from(data.vertex_base);
            ctx.upload(self.rest(), v * REST, &bytes(&rest))?;
            ctx.upload(self.attrs(), v * ATTRS, &bytes(&attrs))?;
            ctx.upload(self.deltas(), u64::from(delta_base) * DELTA, &bytes(&deltas))?;
            ctx.upload(self.indices(), u64::from(data.index_base) * 4, &bytes(&mesh.indices))
        })();
        match added {
            Ok(()) => Ok(data),
            Err(e) => {
                // SAFETY: no frame has seen it.
                unsafe { self.remove_mesh(data) };
                Err(e)
            }
        }
    }

    /// Uploads an RGBA8 texture (`srgb` for colour, linear for data) and returns its bindless index.
    ///
    /// # Panics
    ///
    /// If `rgba` is not `width * height * 4` bytes, or a side is 0 or over 16384.
    pub fn add_texture(&mut self, ctx: &Context, width: u32, height: u32, rgba: &[u8], srgb: bool) -> Result<u32> {
        self.textures.add(ctx, width, height, rgba, srgb)
    }

    /// Uploads a linear RGBA8 texture without mips (UI glyph atlases, ADR 0116) into bindless slot `index`, or a new
    /// slot when `None`, and returns the slot.
    ///
    /// # Safety
    ///
    /// When replacing, the GPU no longer uses the slot's texture.
    ///
    /// # Panics
    ///
    /// If `rgba` is not `width * height * 4` bytes, a side is 0 or over 16384, or `index` is not a slot.
    pub unsafe fn put_flat_texture(
        &mut self,
        ctx: &Context,
        index: Option<u32>,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<u32> {
        // SAFETY: per the contract.
        unsafe { self.textures.put_flat(ctx, index, width, height, rgba) }
    }

    /// Uploads a BC7 texture with all its mips, full size first, and returns its bindless index (ADR 0029).
    ///
    /// # Panics
    ///
    /// If a level's size does not match its blocks, the level count is 0 or too many, or a side is 0 or over 16384.
    pub fn add_bc7_texture(
        &mut self,
        ctx: &Context,
        width: u32,
        height: u32,
        levels: &[Vec<u8>],
        srgb: bool,
    ) -> Result<u32> {
        self.textures.add_bc7(ctx, width, height, levels, srgb)
    }

    /// Uploads a material; `textures` maps its texture indices to bindless indices from [`Scene::add_texture`]. Takes
    /// nothing when it fails.
    pub fn add_material(&mut self, ctx: &Context, material: &Material, textures: &[u32]) -> Result<MaterialId> {
        let index = self.materials.alloc(ctx, 1, &mut self.outgrown)?;
        let record = MATERIAL_WORDS as u64 * 4;
        let words = bytes(&pack(material, textures));
        if let Err(e) = ctx.upload(self.materials(), u64::from(index) * record, &words) {
            self.materials.free(index, 1);
            return Err(e);
        }
        Ok(MaterialId {
            index,
            key: PipelineKey::of(material),
            queue: material.queue(),
            depth: !matches!(material.alpha, AlphaMode::Blend { writes_depth: false }),
            outline: PipelineKey::outline(material),
        })
    }

    /// Frees a mesh's ranges for the next meshes.
    ///
    /// # Safety
    ///
    /// The GPU no longer uses the mesh: later uploads overwrite it.
    ///
    /// # Panics
    ///
    /// If a clone of `mesh` was removed before.
    pub unsafe fn remove_mesh(&mut self, mesh: MeshData) {
        self.vertices.free(mesh.vertex_base, mesh.vertex_count);
        self.indices.free(mesh.index_base, mesh.index_count);
        self.deltas.free(mesh.deltas.0, mesh.deltas.1);
    }

    /// Frees a material's record for the next material.
    ///
    /// # Safety
    ///
    /// The GPU no longer uses the material: later uploads overwrite it.
    ///
    /// # Panics
    ///
    /// If it was removed before.
    pub unsafe fn remove_material(&mut self, material: MaterialId) {
        self.materials.free(material.index, 1);
    }

    /// Destroys the texture in bindless slot `index` and frees the slot for the next texture.
    ///
    /// # Safety
    ///
    /// The GPU no longer uses the texture.
    ///
    /// # Panics
    ///
    /// If the slot holds no texture.
    pub unsafe fn remove_texture(&mut self, ctx: &Context, index: u32) {
        // SAFETY: per the contract.
        unsafe { self.textures.remove(ctx, index) };
    }

    /// Takes `count` skinned vertices for one mesh instance; returns the first.
    pub(crate) fn alloc_skinned(&mut self, ctx: &Context, count: u32) -> Result<u32> {
        self.skinned.alloc(ctx, count as usize, &mut self.outgrown)
    }

    /// Gives back what [`Scene::alloc_skinned`] returned for `count`.
    pub(crate) fn free_skinned(&mut self, first: u32, count: u32) {
        self.skinned.free(first, count);
    }

    /// Rest vertices, read by skinning.
    pub(crate) fn rest(&self) -> &Buffer {
        self.vertices.buffer(0)
    }

    /// UV0 and UV1 per rest vertex, read by draws.
    pub(crate) fn attrs(&self) -> &Buffer {
        self.vertices.buffer(1)
    }

    /// Blendshape deltas, read by skinning.
    pub(crate) fn deltas(&self) -> &Buffer {
        self.deltas.buffer(0)
    }

    /// Mesh-relative indices, the one index buffer of every draw.
    pub(crate) fn indices(&self) -> &Buffer {
        self.indices.buffer(0)
    }

    /// Material records.
    pub(crate) fn materials(&self) -> &Buffer {
        self.materials.buffer(0)
    }

    /// The bindless texture array.
    pub(crate) fn textures(&self) -> &Textures {
        &self.textures
    }

    /// The skinned vertex buffer every mesh instance writes into and draws read from: per vertex, position
    /// (w = 1), normal and tangent (w = handedness) as four floats each. Frames declare it as a graph buffer.
    pub fn skinned(&self) -> &Buffer {
        self.skinned.buffer(0)
    }

    /// How much of each buffer is in use.
    pub fn used(&self) -> Capacity {
        self.counts(Pool::used)
    }

    /// How much each buffer has room for.
    pub fn capacity(&self) -> Capacity {
        self.counts(Pool::capacity)
    }

    fn counts(&self, of: impl Fn(&Pool) -> u32) -> Capacity {
        Capacity {
            vertices: of(&self.vertices),
            indices: of(&self.indices),
            deltas: of(&self.deltas),
            skinned: of(&self.skinned),
            materials: of(&self.materials),
        }
    }

    /// Number of textures loaded.
    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    /// Destroys the buffers and textures.
    ///
    /// # Safety
    ///
    /// The GPU no longer uses them.
    pub unsafe fn destroy(mut self, ctx: &Context) {
        // SAFETY: per the contract.
        unsafe {
            self.textures.destroy(ctx);
            for pool in [self.vertices, self.deltas, self.indices, self.skinned, self.materials] {
                pool.destroy(ctx);
            }
            for b in self.outgrown {
                ctx.destroy_buffer(b);
            }
        }
    }
}
