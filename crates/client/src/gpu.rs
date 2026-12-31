//! The render thread's GPU resources, kept in step with each snapshot: one upload per package shown and one skinned
//! instance per island, keyed by the island, freed when they leave (ADRs 0104, 0163); an island that does not fit is
//! left out (ADR 0180).

mod draw;
mod effects;

use std::collections::HashMap;

use civbb_format::material::ColorSpace;
use civbb_render::material::{MATERIAL_WORDS, NONE};
use civbb_render::skin::{SkinnedMesh, Skinning};
use civbb_render::{
    Buffer, Capacity, Context, Error, Forward, LookPass, MaterialId, MeshData, Mirror, Output, Overlay, Renderer,
    Result, Scene, vk,
};

use crate::cull::MeshBounds;
use crate::extract::{IslandSnapshot, Snapshot};
use crate::package::Package;
use crate::view::Texels;

pub(crate) use draw::{NEAR, Scratch, draw, draw_views};

/// One package on the GPU: its meshes, textures and shared materials, uploaded once.
struct Upload {
    meshes: Vec<MeshData>,
    /// Per mesh, its bind-space spheres for culling (ADR 0077).
    bounds: Vec<MeshBounds>,
    /// The avatar's materials, shared by every island showing it.
    materials: Vec<MaterialId>,
    /// Bindless index of each avatar texture.
    bindless: Vec<u32>,
    /// The last snapshot that showed it.
    seen: u64,
}

impl Upload {
    /// # Safety
    ///
    /// No frame in flight or to come uses it.
    unsafe fn free(self, ctx: &Context, scene: &mut Scene) {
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
struct Instance {
    /// The package's id.
    package: u64,
    /// Per mesh, its skinned instance.
    meshes: Vec<SkinnedMesh>,
    /// Its own records for animated renderers, in [`crate::Island::materials`] order (ADR 0025).
    own: Vec<MaterialId>,
    /// Per mesh, the material map of an animated renderer: the shared one with its own records.
    maps: Vec<Option<Vec<MaterialId>>>,
    /// Its own records for the materials scripts can set, in [`crate::Model::painted`] order (ADR 0311).
    painted: Vec<MaterialId>,
    /// The map of the other renderers: the shared one with those records; `None` without any.
    base: Option<Vec<MaterialId>>,
    /// The island's paints that its records have; 0 for a new island and after a skipped frame, so the next frame
    /// writes all that is painted.
    paints: u64,
    /// The records last written for its own materials; empty for a new island and after a skipped frame, so the next
    /// frame writes them all.
    packed: Vec<[u32; MATERIAL_WORDS]>,
    /// The last snapshot that showed it.
    seen: u64,
}

impl Instance {
    /// # Safety
    ///
    /// No frame in flight or to come uses it.
    unsafe fn free(self, ctx: &Context, scene: &mut Scene) {
        // SAFETY: per the contract.
        unsafe {
            self.meshes.into_iter().for_each(|m| m.destroy(ctx, scene));
            (self.own.into_iter().chain(self.painted)).for_each(|m| scene.remove_material(m));
        }
    }
}

/// Overlay vertices a frame can draw (ADR 0117).
const MAX_OVERLAY: u32 = 1 << 16;

/// A scene and what is in it.
struct Built {
    scene: Scene,
    forward: Forward,
    overlay: Overlay,
    /// While the snapshots have one (ADR 0174).
    mirror: Option<Mirror>,
    /// While the snapshots have a look (ADR 0253), and whether there was no memory for it.
    effects: Option<LookPass>,
    effects_short: bool,
    /// The glyph atlas's bindless slot and the version uploaded into it (ADR 0116).
    atlas: Option<(u32, u64)>,
    /// By package id: those the last snapshot showed.
    uploads: HashMap<u64, Upload>,
    /// By island key: those of the last snapshot.
    instances: HashMap<u64, Instance>,
    /// What did not fit, each with the last snapshot that had it. While they do it is not tried again (ADR 0180).
    refused: HashMap<Refused, u64>,
    /// The scene has room made for something refused.
    slack: bool,
    /// What left, each with the number of frames submitted by then: any of those may still use it (ADR 0163).
    retired: Vec<(u64, Retired)>,
}

/// Something there was no memory for (ADR 0180).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Refused {
    /// By id: none of its islands is tried.
    Package(u64),
    /// By key: an instance of a package that others are shown with.
    Island(u64),
}

/// Something no later frame uses, to be freed once the frames in flight are done.
enum Retired {
    Instance(Instance),
    Upload(Upload),
    /// Buffers replaced by larger ones.
    Buffers(Vec<Buffer>),
    Mirror(Mirror),
    Effects(LookPass),
}

impl Built {
    /// Whether island `i` was refused.
    fn refuses(&self, i: &IslandSnapshot) -> bool {
        [Refused::Package(i.package.id), Refused::Island(i.key)]
            .iter()
            .any(|r| self.refused.contains_key(r))
    }

    /// Retires the instances and uploads that snapshot `seen` lacks; `submitted` frames may still use them.
    fn retire(&mut self, seen: u64, submitted: u64) {
        let instances = self.instances.extract_if(|_, i| i.seen != seen);
        (self.retired).extend(instances.map(|(_, i)| (submitted, Retired::Instance(i))));
        let uploads = self.uploads.extract_if(|_, u| u.seen != seen);
        (self.retired).extend(uploads.map(|(_, u)| (submitted, Retired::Upload(u))));
    }

    /// Frees what was retired by the time `finished` frames were submitted.
    ///
    /// # Safety
    ///
    /// The GPU is done with those frames.
    unsafe fn free(&mut self, ctx: &Context, finished: u64) {
        let scene = &mut self.scene;
        for (_, r) in self.retired.extract_if(.., |(last, _)| *last <= finished) {
            // SAFETY: per the contract no frame in flight uses it, and `retire` took it from what is drawn.
            unsafe {
                match r {
                    Retired::Instance(i) => i.free(ctx, scene),
                    Retired::Upload(u) => u.free(ctx, scene),
                    Retired::Buffers(b) => b.into_iter().for_each(|b| ctx.destroy_buffer(b)),
                    Retired::Mirror(m) => m.destroy(ctx),
                    Retired::Effects(p) => p.destroy(ctx),
                }
            }
        }
    }

    /// Makes room for `draws` draws a frame; `submitted` frames may still use the old buffers.
    fn reserve_draws(&mut self, ctx: &Context, draws: u32, submitted: u64) -> Result<()> {
        let old = self.forward.reserve(ctx, draws)?;
        if !old.is_empty() {
            self.retired.push((submitted, Retired::Buffers(old)));
        }
        Ok(())
    }

    /// Gives island `key` its instance of `p`, uploading the package if it is new, and room for `draws` draws in all.
    /// Leaves nothing of either when it fails.
    fn join(&mut self, renderer: &Renderer, key: u64, p: &Package, draws: u32, seen: u64) -> Result<()> {
        let ctx = renderer.context();
        self.reserve_draws(ctx, draws, renderer.submitted())?;
        let fresh = !self.uploads.contains_key(&p.id);
        if fresh {
            self.uploads.insert(p.id, upload(ctx, &mut self.scene, p, seen)?);
        }
        match new_instance(ctx, &mut self.scene, &self.uploads[&p.id], p, seen) {
            Ok(i) => {
                self.instances.insert(key, i);
                Ok(())
            }
            Err(e) => {
                if fresh && let Some(u) = self.uploads.remove(&p.id) {
                    // SAFETY: no frame has used it.
                    unsafe { u.free(ctx, &mut self.scene) };
                }
                Err(e)
            }
        }
    }

    /// # Safety
    ///
    /// The GPU is idle.
    unsafe fn destroy(mut self, ctx: &Context) {
        self.retire(u64::MAX, u64::MAX);
        (self.retired).extend(self.mirror.take().map(|m| (u64::MAX, Retired::Mirror(m))));
        (self.retired).extend(self.effects.take().map(|p| (u64::MAX, Retired::Effects(p))));
        // SAFETY: per the contract.
        unsafe {
            self.free(ctx, u64::MAX);
            self.forward.destroy(ctx);
            self.overlay.destroy(ctx);
            self.scene.destroy(ctx);
        }
    }
}

/// Everything on the GPU: the scene with the packages and islands of the last snapshot, and the pipelines.
pub(crate) struct Gpu {
    /// `None` until the first snapshot, as what is built, so that only drawing fails.
    skinning: Option<Skinning>,
    /// The forward pass's samples per pixel and views by multiview (ADR 0120).
    samples: vk::SampleCountFlags,
    views: u32,
    /// `None` until the first snapshot.
    built: Option<Built>,
    /// Snapshots synced so far.
    synced: u64,
}

impl Gpu {
    /// The GPU side of a renderer drawing with up to `msaa` samples per pixel, as far as the device supports them,
    /// and `views` views at once into as many target layers (2 for a headset, ADR 0120).
    pub(crate) fn new(renderer: &Renderer, msaa: u32, views: u32) -> Self {
        Gpu {
            skinning: None,
            samples: renderer.context().samples(msaa),
            views,
            built: None,
            synced: 0,
        }
    }

    /// Whether it holds a mirror's image.
    #[cfg(test)]
    pub(crate) fn mirrors(&self) -> bool {
        self.built.as_ref().is_some_and(|b| b.mirror.is_some())
    }

    /// # Safety
    ///
    /// The GPU is idle.
    pub(crate) unsafe fn destroy(self, renderer: &Renderer) {
        let ctx = renderer.context();
        // SAFETY: per the contract.
        unsafe {
            if let Some(s) = self.skinning {
                s.destroy(ctx.device());
            }
            if let Some(b) = self.built {
                b.destroy(ctx);
            }
        }
    }

    /// Uploads the packages and gives instances to the islands that are new in `snapshot`, and frees those it lacks
    /// once no frame in flight uses them. The scene grows when it cannot hold what is new; the first snapshot sizes
    /// it exactly. An island there is no memory or no texture slot for gets no instance, and is not tried again
    /// while the snapshots have it (ADR 0180).
    fn sync(&mut self, renderer: &Renderer, snapshot: &Snapshot) -> Result<()> {
        self.synced += 1;
        let seen = self.synced;
        let ctx = renderer.context();
        if self.skinning.is_none() {
            self.skinning = Some(Skinning::new(ctx)?);
        }
        let extra = need(snapshot, self.built.as_ref());
        let b = match &mut self.built {
            Some(b) => b,
            None => {
                // What does not fit at once is tried island by island below.
                let scene = match Scene::new(ctx, extra) {
                    Err(Error::Memory(_)) => Scene::new(ctx, Capacity::default())?,
                    scene => scene?,
                };
                let color = renderer.color_format()?;
                let output = Output {
                    samples: self.samples,
                    views: self.views,
                    ..Output::single(color)
                };
                self.built.insert(Built {
                    forward: Forward::new(ctx, &scene, output, 1)?,
                    overlay: Overlay::new(ctx, &scene, color, self.views, MAX_OVERLAY)?,
                    mirror: None,
                    effects: None,
                    effects_short: false,
                    atlas: None,
                    scene,
                    uploads: HashMap::new(),
                    instances: HashMap::new(),
                    refused: HashMap::new(),
                    slack: false,
                    retired: Vec::new(),
                })
            }
        };
        let mut joined = false;
        for i in &snapshot.islands {
            for r in [Refused::Package(i.package.id), Refused::Island(i.key)] {
                if let Some(last) = b.refused.get_mut(&r) {
                    *last = seen;
                }
            }
            joined |= !b.refuses(i) && !b.instances.contains_key(&i.key);
            // In another world the key may be of another package (ADR 0229): its instance goes, and is made anew below.
            if let Some(instance) = (b.instances.get_mut(&i.key)).filter(|own| own.package == i.package.id) {
                instance.seen = seen;
            }
            if let Some(upload) = b.uploads.get_mut(&i.package.id) {
                upload.seen = seen;
            }
        }
        b.refused.retain(|_, last| *last == seen);
        b.retire(seen, renderer.submitted());
        // Made for the target's size; the first frame of a window has none yet.
        let size = snapshot.mirror.and(renderer.extent());
        if b.mirror.as_ref().map(Mirror::target) != size {
            let old = b.mirror.take().map(|m| (renderer.submitted(), Retired::Mirror(m)));
            b.retired.extend(old);
            b.mirror = size.map(|size| Mirror::new(ctx, &b.forward, size)).transpose()?;
        }
        effects::sync(b, renderer, snapshot)?;
        if !b.retired.is_empty() {
            // Whoever joins takes the room of whoever just left instead of growing the scene. Uploads wait for the
            // frames in flight anyway.
            if joined {
                renderer.wait()?;
            }
            // SAFETY: the renderer knows those frames to be finished.
            unsafe { b.free(ctx, renderer.finished()?) };
        }
        // A mirror may show everything once more.
        let times = if snapshot.mirror.is_some() { 2 } else { 1 };
        let shown = (snapshot.islands.iter()).filter(|i| b.instances.contains_key(&i.key));
        let mut draws = shown.map(|i| times * draws_of(&i.package)).sum::<u32>();
        b.reserve_draws(ctx, draws, renderer.submitted())?;
        // At once for all who join, so that the buffers grow once; if they don't fit, each takes what it needs.
        let _ = fits(b.scene.reserve(ctx, extra))?;
        for i in &snapshot.islands {
            let p = &*i.package;
            if b.instances.contains_key(&i.key) || b.refuses(i) {
                continue;
            }
            let with = draws + times * draws_of(p);
            match b.join(renderer, i.key, p, with, seen) {
                Ok(()) => draws = with,
                Err(Error::Memory(e)) => {
                    eprintln!("civbb-client: {} is not shown: GPU memory: {e}", p.avatar.name);
                    let r = match b.uploads.contains_key(&p.id) {
                        true => Refused::Island(i.key),
                        false => Refused::Package(p.id),
                    };
                    b.refused.insert(r, seen);
                    b.slack = true;
                }
                Err(e) => return Err(e),
            }
        }
        // The room made for what was refused goes to the others, in a later frame if the smaller buffers don't fit beside
        // the old ones now.
        b.slack = b.slack && !fits(b.scene.trim(ctx))?;
        let old = b.scene.take_outgrown();
        if !old.is_empty() {
            b.retired.push((renderer.submitted(), Retired::Buffers(old)));
        }
        Ok(())
    }
}

/// Whether there was memory for what gave `r`; other errors are passed on.
fn fits(r: Result<()>) -> Result<bool> {
    match r {
        Err(Error::Memory(_)) => Ok(false),
        r => r.map(|()| true),
    }
}

/// The draws an island of `p` may make in a view: each submesh may add an outline draw (ADR 0034).
fn draws_of(p: &Package) -> u32 {
    2 * p.avatar.meshes.iter().map(|m| m.submeshes.len() as u32).sum::<u32>()
}

/// What `snapshot` adds to `built` (everything without one), without what was refused.
fn need(snapshot: &Snapshot, built: Option<&Built>) -> Capacity {
    let mut new: HashMap<u64, (&Package, u32)> = HashMap::new();
    for i in &snapshot.islands {
        let p = &*i.package;
        if built.is_none_or(|b| !b.instances.contains_key(&i.key) && !b.refuses(i)) {
            new.entry(p.id).or_insert((p, 0)).1 += 1;
        }
    }
    let mut sum = Capacity::default();
    for (id, (p, n)) in new {
        let animated: u32 = p.model.animated_materials().map(|(_, m)| m.len() as u32).sum();
        let own = animated + p.model.painted().len() as u32;
        let add = Capacity::for_meshes(&p.avatar.meshes, n, own * n);
        sum.skinned += add.skinned;
        sum.materials += add.materials;
        if built.is_none_or(|b| !b.uploads.contains_key(&id)) {
            sum.vertices += add.vertices;
            sum.indices += add.indices;
            sum.deltas += add.deltas;
            sum.materials += p.avatar.materials.len() as u32;
        }
    }
    sum
}

/// Uploads `p`'s textures, materials and meshes for snapshot `seen`; leaves nothing of them when it fails.
fn upload(ctx: &Context, scene: &mut Scene, p: &Package, seen: u64) -> Result<Upload> {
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
fn new_instance(ctx: &Context, scene: &mut Scene, u: &Upload, p: &Package, seen: u64) -> Result<Instance> {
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

#[cfg(test)]
mod tests {
    use civbb_core::math::Pose;
    use civbb_corpus::{Spec, bloated, generate, lean};
    use civbb_format::BlobId;
    use civbb_format::animator::{MeshProperty, Target};
    use civbb_format::material::{ImageFormat, MaterialField, MaterialModel, Texture as Slot, TextureSlot};
    use civbb_render::View;
    use civbb_render::texture::MAX_TEXTURES;

    use super::*;
    use crate::extract::Camera;
    use crate::frame::Runtime;
    use crate::package::Handle;
    use crate::view::TextureImage;

    /// A renderer of small images, or `None` without a device.
    pub(super) fn renderer() -> Option<Renderer> {
        match Renderer::headless(cfg!(debug_assertions), 64, 64) {
            Ok(r) => Some(r),
            Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => {
                eprintln!("skipped: {e}");
                None
            }
            Err(e) => panic!("{e}"),
        }
    }

    /// A runtime whose camera sees the origin from 4 m.
    pub(super) fn runtime() -> Runtime {
        let mut runtime = Runtime::default();
        runtime.extract_to_snapshot();
        runtime.world.insert_resource(Camera {
            eye: [0.0, 1.0, 4.0],
            target: [0.0, 1.0, 0.0],
            fov_y: 0.9,
            ..Camera::default()
        });
        runtime
    }

    /// # Panics
    ///
    /// If anything was destroyed or overwritten while a frame used it (with the validation layer).
    pub(super) fn end(renderer: &Renderer, gpu: Gpu) {
        // SAFETY: after the wait nothing is in flight.
        unsafe {
            renderer.context().device().device_wait_idle().unwrap();
            gpu.destroy(renderer);
        }
        assert_eq!(renderer.context().validation_errors(), 0);
    }

    /// `x` metres to the side of the origin.
    pub(super) fn at(x: f32) -> Pose {
        Pose {
            pos: [x, 0.0, 0.0],
            ..Pose::IDENTITY
        }
    }

    /// Avatar `i`: its own mesh sizes, and a texture of its own colour on every material.
    pub(super) fn package(i: u32) -> Handle {
        let mut avatar = generate(&Spec {
            outfits: 1 + i % 3,
            shape_keys: 15 + 7 * (i % 5),
            sides: 5 + i % 7,
            rings: 3 + i % 4,
            ..lean()
        });
        let color = [60 + 5 * i as u8, 255 - 6 * i as u8, 40 * (i % 6) as u8, 255];
        avatar.textures = vec![Slot {
            name: "colour".into(),
            format: ImageFormat::Png,
            color_space: ColorSpace::Srgb,
            blob: BlobId([i as u8; 32]),
        }];
        for m in &mut avatar.materials {
            if let MaterialModel::Toon(t) = &mut m.model {
                t.base_color_tex = Some(TextureSlot {
                    texture: 0,
                    uv_set: 0,
                    scale_offset: [1.0, 1.0, 0.0, 0.0],
                    scroll: [0.0; 2],
                });
            }
        }
        let image = TextureImage {
            width: 1,
            height: 1,
            texels: Texels::Rgba8(color.to_vec()),
        };
        Package::new(avatar, vec![Some(image)])
    }

    /// Islands of 30 packages come and go for 600 frames: the scene holds what is shown and nothing else, stops
    /// growing, and draws what a scene made for that frame alone draws (#138, ADR 0163). Skips without a device.
    #[test]
    fn churn_keeps_the_scene_to_what_is_shown() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let packages: Vec<Handle> = (0..30).map(package).collect();
        let mut runtime = runtime();
        let mut live = std::collections::VecDeque::new();
        let mut next = 0;
        let mut settled = Capacity::default();
        for frame in 0..600_usize {
            // Two to five islands: a swap in most frames, then only joins or only leaves; a package may show twice.
            let (leave, join) = match frame % 12 {
                0..6 => (1, 1),
                6 | 7 => (0, 1),
                8 | 9 => (1, 0),
                _ => (0, 0),
            };
            if live.len() > 2 {
                (0..leave).for_each(|_| assert!(runtime.despawn(live.pop_front().unwrap())));
            }
            for _ in 0..join + usize::from(frame == 0) * 2 {
                let x = (next % 3) as f32 - 1.0;
                let p = &packages[(next - next % 5 / 4) % packages.len()];
                live.push_back(runtime.spawn_package(p, next as u64, false, at(x)));
                next += 1;
            }
            runtime.step(1.0 / 60.0);
            let snapshot = runtime.world.resource::<Snapshot>();
            assert_eq!(snapshot.islands.len(), live.len());
            draw(&mut renderer, &mut gpu, snapshot, &mut scratch).unwrap();

            let b = gpu.built.as_ref().unwrap();
            let shown: std::collections::HashSet<u64> = snapshot.islands.iter().map(|i| i.package.id).collect();
            assert_eq!((b.instances.len(), b.uploads.len()), (live.len(), shown.len()));
            // A frame in which someone joins has waited for what left; the last of twelve is two frames after it.
            if join > 0 || frame % 12 == 11 {
                assert_eq!(b.scene.used(), need(snapshot, None), "frame {frame}");
                assert_eq!(b.scene.texture_count(), shown.len(), "frame {frame}");
            }
            match frame {
                300 => settled = b.scene.capacity(),
                301.. => assert_eq!(b.scene.capacity(), settled, "frame {frame}"),
                _ => {}
            }
            if frame % 50 == 5 {
                let image = renderer.read_last().unwrap();
                let mut fresh = Gpu::new(&renderer, 1, 1);
                draw(&mut renderer, &mut fresh, snapshot, &mut scratch).unwrap();
                assert!(
                    image == renderer.read_last().unwrap(),
                    "frame {frame} differs from a fresh scene's"
                );
                let colours: std::collections::HashSet<&[u8]> = image.chunks(4).collect();
                assert!(colours.len() > 5, "avatars are in view");
                end(&renderer, fresh);
            }
        }
        end(&renderer, gpu);
    }

    /// A package the scene has no room for makes it grow and leaves what is there in place: the image is the one of
    /// a scene made for both, in every frame in flight while it grows. Skips without a device.
    #[test]
    fn growing_keeps_what_is_shown() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        let mut frame = |runtime: &mut Runtime, gpu: &mut Gpu| {
            runtime.step(1.0 / 60.0);
            let snapshot = runtime.world.resource::<Snapshot>();
            let counts = draw(&mut renderer, gpu, snapshot, &mut scratch).unwrap().unwrap();
            let image = renderer.read_last().unwrap();
            let mut fresh = Gpu::new(&renderer, 1, 1);
            draw(&mut renderer, &mut fresh, snapshot, &mut scratch).unwrap();
            assert!(image == renderer.read_last().unwrap(), "differs from a fresh scene's");
            end(&renderer, fresh);
            let b = gpu.built.as_ref().unwrap();
            assert_eq!(b.scene.used(), need(snapshot, None));
            (b.scene.capacity(), b.scene.used(), counts.0)
        };
        runtime.spawn_package(&package(3), 0, true, at(-0.7));
        let (capacity, used, draws) = frame(&mut runtime, &mut gpu);
        assert_eq!(used, capacity, "the first snapshot sizes the scene exactly");

        let bloated = Package::new(generate(&bloated()), Vec::new());
        runtime.spawn_package(&bloated, 1, false, at(0.7));
        let (grown, used, more) = frame(&mut runtime, &mut gpu);
        assert!(grown.vertices > 2 * capacity.vertices && grown == used, "{grown:?}");
        assert!(more > draws);

        // The third island needs one more instance: only what is per instance grows, to twice its size.
        runtime.spawn_package(&bloated, 2, false, at(0.0));
        let (last, ..) = frame(&mut runtime, &mut gpu);
        assert_eq!((last.vertices, last.skinned), (grown.vertices, 2 * grown.skinned));
        frame(&mut runtime, &mut gpu);
        end(&renderer, gpu);
    }

    /// Materials that change in a skipped frame are drawn changed by the next one, though they change no more (#229).
    /// Skips without a device.
    #[test]
    fn a_skipped_frame_keeps_material_changes() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        // The outfit's emission is animated, so each island has its own record of its material.
        let mut avatar = generate(&lean());
        let mut emission = avatar.clips[0].curves[0].clone();
        emission.target = Target::Mesh {
            mesh: 1,
            property: MeshProperty::Material {
                field: MaterialField::Emission,
                component: 1,
                srgb: true,
            },
        };
        avatar.clips[0].curves.push(emission);
        let mut runtime = runtime();
        runtime.spawn_package(&Package::new(avatar, Vec::new()), 0, true, at(0.0));
        runtime.step(1.0 / 60.0);
        let mut snapshot = runtime.world.resource_mut::<Snapshot>();
        assert!(
            draw(&mut renderer, &mut gpu, &snapshot, &mut scratch)
                .unwrap()
                .is_some()
        );
        let before = renderer.read_last().unwrap();

        for m in &mut snapshot.islands[0].materials {
            if let MaterialModel::Toon(t) = &mut m.model {
                (t.base_color, t.shade_color) = ([1.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
            }
        }
        renderer.resize(0, 0);
        assert_eq!(draw(&mut renderer, &mut gpu, &snapshot, &mut scratch).unwrap(), None);
        renderer.resize(64, 64);
        draw(&mut renderer, &mut gpu, &snapshot, &mut scratch).unwrap();
        let after = renderer.read_last().unwrap();

        let mut fresh = Gpu::new(&renderer, 1, 1);
        draw(&mut renderer, &mut fresh, &snapshot, &mut scratch).unwrap();
        let expected = renderer.read_last().unwrap();
        assert!(before != expected, "the change is in view");
        assert!(after == expected, "differs from a fresh scene's");
        end(&renderer, fresh);
        end(&renderer, gpu);
    }

    /// The mark above someone who talks (ADR 0172) is where it is in the world, whatever is in front of it. Skips without a
    /// device.
    #[test]
    fn a_talkers_mark_is_drawn_in_the_world() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        runtime.spawn_package(&package(0), 0, true, at(0.0));
        runtime.step(1.0 / 60.0);
        let mut snapshot = runtime.world.resource_mut::<Snapshot>();
        let Camera { eye, target, fov_y, .. } = snapshot.camera;
        let view = View::look_at(eye, target, fov_y, 1.0, NEAR);
        let ways = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let head = [target[0] + 0.3, target[1] + 0.1, target[2]];
        let mark = crate::talking::Talker::above(head, 1.0, [eye, ways[0], ways[1]], true);
        let images = [vec![], vec![mark]].map(|talkers| {
            snapshot.overlay.talkers = talkers;
            draw(&mut renderer, &mut gpu, &snapshot, &mut scratch).unwrap();
            renderer.read_last().unwrap()
        });
        let changed: Vec<[f32; 2]> = (0..64 * 64)
            .filter(|i| images[0][i * 4..][..3] != images[1][i * 4..][..3])
            .map(|i| [(i % 64) as f32 + 0.5, (i / 64) as f32 + 0.5])
            .collect();
        let m = view.view_proj;
        let clip = |r: usize| m[r] * mark.at[0] + m[4 + r] * mark.at[1] + m[8 + r] * mark.at[2] + m[12 + r];
        for (k, clip) in [clip(0), clip(1)].into_iter().map(|c| c / clip(3)).enumerate() {
            let middle = changed.iter().map(|p| p[k]).sum::<f32>() / changed.len() as f32;
            let want = 32.0 * (1.0 + clip);
            assert!((middle - want).abs() < 1.0, "axis {k}: {middle}, not {want}");
        }
        end(&renderer, gpu);
    }

    /// A name over a head (ADR 0247) is in the world too, its letters from the atlas. Skips without a device or fonts.
    #[test]
    fn a_nameplate_is_drawn_in_the_world() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        runtime.spawn_package(&package(0), 0, true, at(0.0));
        runtime.step(1.0 / 60.0);
        let mut snapshot = runtime.world.resource_mut::<Snapshot>();
        // Narrow, so that a plate is more than a pixel or two of this small image.
        snapshot.camera.fov_y = 0.15;
        let Camera { eye, target, fov_y, .. } = snapshot.camera;
        let view = View::look_at(eye, target, fov_y, 1.0, NEAR);
        let ways = [eye, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let head = [target[0] + 0.05, target[1] - 0.4, target[2]];
        let mut text = civbb_ui::text::Text::new();
        let plate = crate::nameplates::plate(&mut text, "Ben", head, ways).expect("near");
        snapshot.overlay.atlas = Some(std::sync::Arc::clone(text.atlas()));
        let at = plate.at;
        let images = [vec![], vec![plate]].map(|plates| {
            snapshot.overlay.plates = plates;
            draw(&mut renderer, &mut gpu, &snapshot, &mut scratch).unwrap();
            renderer.read_last().unwrap()
        });
        let changed: Vec<usize> = (0..64 * 64)
            .filter(|i| images[0][i * 4..][..3] != images[1][i * 4..][..3])
            .collect();
        if changed.is_empty() && text.atlas().rgba.iter().all(|&b| b == 0) {
            eprintln!("skipped: no fonts");
            return end(&renderer, gpu);
        }
        let m = view.view_proj;
        let clip = |r: usize| m[r] * at[0] + m[4 + r] * at[1] + m[8 + r] * at[2] + m[12 + r];
        for (k, clip) in [clip(0), clip(1)].into_iter().map(|c| c / clip(3)).enumerate() {
            let pixels = changed.iter().map(|i| [i % 64, i / 64][k] as f32 + 0.5);
            let middle = pixels.sum::<f32>() / changed.len() as f32;
            let want = 32.0 * (1.0 + clip);
            assert!((middle - want).abs() < 1.0, "axis {k}: {middle}, not {want}");
        }
        assert!(
            changed.iter().any(|i| images[1][i * 4..][..3].iter().all(|&c| c > 200)),
            "white letters"
        );
        end(&renderer, gpu);
    }

    /// A package there is no memory for, wherever in its upload that shows, is left out and everything made for it is freed
    /// (ADR 0180): the others are drawn as before, and it is tried again only once nobody wears it. Allocations fail at a
    /// simulated limit. Skips without a device.
    #[test]
    fn an_avatar_that_does_not_fit_is_left_out() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        let mut frame = |runtime: &mut Runtime, gpu: &mut Gpu, limit: u64| {
            runtime.step(0.0);
            let snapshot = runtime.world.resource::<Snapshot>();
            renderer.context().limit_memory(limit);
            let counts = draw(&mut renderer, gpu, snapshot, &mut scratch).unwrap().unwrap();
            renderer.context().limit_memory(u64::MAX);
            let b = gpu.built.as_ref().unwrap();
            let image = renderer.read_last().unwrap();
            (image, counts, renderer.context().memory(), b.scene.used())
        };
        runtime.spawn_package(&package(3), 0, true, at(-0.7));
        let mut avatar = generate(&bloated());
        avatar.textures = vec![package(0).avatar.textures[0].clone(); 3];
        let image = |side: u32| TextureImage {
            width: side,
            height: side,
            texels: Texels::Rgba8(vec![200; (side * side * 4) as usize]),
        };
        let big = Package::new(avatar, [256, 1024, 256].map(|s| Some(image(s))).into());
        let mut shown = Vec::new();
        // Every limit up to the one that lets it in, for its upload and then for another instance of that.
        for (id, x, step) in [(1, 0.7, 1 << 20), (2, 0.0, 1 << 16)] {
            for _ in 0..4 {
                frame(&mut runtime, &mut gpu, u64::MAX);
            }
            let alone = frame(&mut runtime, &mut gpu, u64::MAX);
            let (mut refused, mut limit) = (0, alone.2);
            loop {
                let island = runtime.spawn_package(&big, id, false, at(x));
                let first = frame(&mut runtime, &mut gpu, limit);
                if first.1 != alone.1 {
                    shown = first.0;
                    break;
                }
                refused += 1;
                assert!(first.0 == alone.0, "the others changed at {limit}");
                // Its room is back once the frames in flight are done, and that there is memory now changes nothing for it.
                for _ in 0..3 {
                    frame(&mut runtime, &mut gpu, u64::MAX);
                }
                let after = frame(&mut runtime, &mut gpu, u64::MAX);
                assert!(
                    (&after.0, after.1, after.3) == (&alone.0, alone.1, alone.3),
                    "at {limit}"
                );
                // Only the draw list keeps its few kilobytes.
                let left = after.2 - alone.2;
                assert!(left < 1 << 14, "{left} bytes are left of a refusal at {limit}");
                assert!(runtime.despawn(island));
                frame(&mut runtime, &mut gpu, u64::MAX);
                limit += step;
            }
            assert!(refused > 10, "{refused} limits");
        }
        let mut fresh = Gpu::new(&renderer, 1, 1);
        let snapshot = runtime.world.resource::<Snapshot>();
        draw(&mut renderer, &mut fresh, snapshot, &mut scratch).unwrap();
        assert!(shown == renderer.read_last().unwrap(), "differs from a fresh scene's");
        end(&renderer, fresh);
        end(&renderer, gpu);
    }

    /// The next world's avatar may have the key that the last one's had (ADR 0229), with no frame in between: it is drawn as by a
    /// fresh scene. Skips without a device.
    #[test]
    fn another_world_takes_over_the_keys() {
        let Some(mut renderer) = renderer() else { return };
        let mut scratch = Scratch::default();
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let worlds = [Package::new(generate(&bloated()), Vec::new()), package(1)].map(|p| {
            let mut runtime = runtime();
            runtime.spawn_package(&p, 0, true, at(0.0));
            runtime.step(0.0);
            runtime
        });
        let [_, last] = worlds.each_ref().map(|runtime| {
            let snapshot = runtime.world.resource::<Snapshot>();
            draw(&mut renderer, &mut gpu, snapshot, &mut scratch).unwrap();
            renderer.read_last().unwrap()
        });
        let mut fresh = Gpu::new(&renderer, 1, 1);
        let snapshot = worlds[1].world.resource::<Snapshot>();
        draw(&mut renderer, &mut fresh, snapshot, &mut scratch).unwrap();
        assert!(last == renderer.read_last().unwrap(), "differs from a fresh scene's");
        end(&renderer, fresh);
        end(&renderer, gpu);
    }

    /// Also the first avatar of all, and one with more textures than there are slots, is left out: the last slot is kept for the
    /// UI. Skips without a device.
    #[test]
    fn an_avatar_with_too_many_textures_is_left_out() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        let one = package(1);
        let mut avatar = generate(&lean());
        avatar.textures = vec![one.avatar.textures[0].clone(); MAX_TEXTURES as usize];
        let texel = || {
            Some(TextureImage {
                width: 1,
                height: 1,
                texels: Texels::Rgba8(vec![255; 4]),
            })
        };
        let many = Package::new(avatar, (0..MAX_TEXTURES).map(|_| texel()).collect());
        runtime.spawn_package(&many, 0, true, at(0.7));
        for islands in 0..2 {
            runtime.step(0.0);
            let snapshot = runtime.world.resource::<Snapshot>();
            draw(&mut renderer, &mut gpu, snapshot, &mut scratch).unwrap();
            let b = gpu.built.as_ref().unwrap();
            assert_eq!((b.instances.len(), b.scene.texture_count()), (islands, islands));
            runtime.spawn_package(&one, 1, false, at(-0.7));
        }
        end(&renderer, gpu);
    }
}
