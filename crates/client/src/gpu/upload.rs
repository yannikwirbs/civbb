//! What one package and one island have on the GPU, and how they get there and go (ADRs 0104, 0163).

use civbb_format::material::ColorSpace;
use civbb_render::material::{MATERIAL_WORDS, NONE};
use civbb_render::skin::SkinnedMesh;
use civbb_render::{Context, MaterialId, MeshData, Result, Scene};

use crate::cull::MeshBounds;
use crate::package::Package;
use crate::view::Texels;

/// One package on the GPU: its meshes, textures and shared materials, uploaded once.
pub(super) struct Upload {
    pub(super) meshes: Vec<MeshData>,
    /// Per mesh, its bind-space spheres for culling (ADR 0077).
    pub(super) bounds: Vec<MeshBounds>,
    /// The avatar's materials, shared by every island showing it.
    pub(super) materials: Vec<MaterialId>,
    /// Bindless index of each avatar texture.
    pub(super) bindless: Vec<u32>,
    /// The last snapshot that showed it.
    pub(super) seen: u64,
}

impl Upload {
    /// # Safety
    ///
    /// No frame in flight or to come uses it.
    pub(super) unsafe fn free(self, ctx: &Context, scene: &mut Scene) {
        // SAFETY: per the contract.
        unsafe {
            self.meshes.into_iter().for_each(|m| scene.remove_mesh(m));
            self.materials.into_iter().for_each(|m| scene.remove_material(m));
            for slot in self.bindless.into_iter().filter(|&s| s != NONE) {
                scene.remove_texture(ctx, slot);
            }
        }
    }
}

/// One island on the GPU.
pub(super) struct Instance {
    /// The package's id.
    pub(super) package: u64,
    /// Per mesh, its skinned instance.
    pub(super) meshes: Vec<SkinnedMesh>,
    /// Its own records for animated renderers, in [`crate::Island::materials`] order (ADR 0025).
    pub(super) own: Vec<MaterialId>,
    /// Per mesh, the material map of an animated renderer: the shared one with its own records.
    pub(super) maps: Vec<Option<Vec<MaterialId>>>,
    /// Its own records for the materials scripts can set, in [`crate::Model::painted`] order (ADR 0311).
    pub(super) painted: Vec<MaterialId>,
    /// The map of the other renderers: the shared one with those records; `None` without any.
    pub(super) base: Option<Vec<MaterialId>>,
    /// The island's paints that its records have; 0 for a new island and after a skipped frame, so the next frame
    /// writes all that is painted.
    pub(super) paints: u64,
    /// The records last written for its own materials; empty for a new island and after a skipped frame, so the next
    /// frame writes them all.
    pub(super) packed: Vec<[u32; MATERIAL_WORDS]>,
    /// The last snapshot that showed it.
    pub(super) seen: u64,
}

impl Instance {
    /// # Safety
    ///
    /// No frame in flight or to come uses it.
    pub(super) unsafe fn free(self, ctx: &Context, scene: &mut Scene) {
        // SAFETY: per the contract.
        unsafe {
            self.meshes.into_iter().for_each(|m| m.destroy(ctx, scene));
            (self.own.into_iter().chain(self.painted)).for_each(|m| scene.remove_material(m));
        }
    }
}

/// Uploads `p`'s textures, materials and meshes for snapshot `seen`; leaves nothing of them when it fails.
pub(super) fn upload(ctx: &Context, scene: &mut Scene, p: &Package, seen: u64) -> Result<Upload> {
    let avatar = &p.avatar;
    let mut u = Upload {
        meshes: Vec::new(),
        bounds: avatar.meshes.iter().map(MeshBounds::new).collect(),
        materials: Vec::new(),
        bindless: Vec::with_capacity(p.textures.len()),
        seen,
    };
    match fill(ctx, scene, p, &mut u) {
        Ok(()) => Ok(u),
        Err(e) => {
            // SAFETY: no frame has used it.
            unsafe { u.free(ctx, scene) };
            Err(e)
        }
    }
}

/// Uploads `p`'s textures, materials and meshes into `u`, up to the first that fails.
fn fill(ctx: &Context, scene: &mut Scene, p: &Package, u: &mut Upload) -> Result<()> {
    let avatar = &p.avatar;
    for (t, decoded) in avatar.textures.iter().zip(&p.textures) {
        u.bindless.push(match decoded {
            Some(image) => {
                let srgb = t.color_space == ColorSpace::Srgb;
                match &image.texels {
                    Texels::Rgba8(rgba) => scene.add_texture(ctx, image.width, image.height, rgba, srgb)?,
                    Texels::Bc7(levels) => scene.add_bc7_texture(ctx, image.width, image.height, levels, srgb)?,
                }
            }
            None => NONE,
        });
    }
    for m in &avatar.materials {
        u.materials.push(scene.add_material(ctx, m, &u.bindless)?);
    }
    for m in &avatar.meshes {
        u.meshes.push(scene.add_mesh(ctx, m)?);
    }
    Ok(())
}

/// A new instance of `p`, uploaded as `u`, for snapshot `seen`; leaves nothing of it when it fails.
pub(super) fn new_instance(ctx: &Context, scene: &mut Scene, u: &Upload, p: &Package, seen: u64) -> Result<Instance> {
    let mut i = Instance {
        package: p.id,
        meshes: Vec::new(),
        own: Vec::new(),
        maps: vec![None; p.avatar.meshes.len()],
        painted: Vec::new(),
        base: None,
        paints: 0,
        packed: Vec::new(),
        seen,
    };
    let made = (|| -> Result<()> {
        // First: an animated renderer's map starts from this one, and its own copy wins.
        if !p.model.painted().is_empty() {
            let mut base = u.materials.clone();
            for &m in p.model.painted() {
                let id = scene.add_material(ctx, &p.avatar.materials[m as usize], &u.bindless)?;
                base[m as usize] = id;
                i.painted.push(id);
            }
            i.base = Some(base);
        }
        for (mesh, indices) in p.model.animated_materials() {
            let mut map = i.base.as_ref().unwrap_or(&u.materials).clone();
            for &m in indices {
                let id = scene.add_material(ctx, &p.avatar.materials[m as usize], &u.bindless)?;
                map[m as usize] = id;
                i.own.push(id);
            }
            i.maps[mesh as usize] = Some(map);
        }
        for m in &u.meshes {
            i.meshes.push(SkinnedMesh::new(ctx, scene, m)?);
        }
        Ok(())
    })();
    match made {
        Ok(()) => Ok(i),
        Err(e) => {
            // SAFETY: no frame has used it.
            unsafe { i.free(ctx, scene) };
            Err(e)
        }
    }
}
