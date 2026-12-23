//! The render thread's GPU resources, kept in step with each snapshot: one upload per package shown and one skinned
//! instance per island, keyed by the island, freed when they leave (ADRs 0104, 0163).

use std::collections::HashMap;

use civbb_core::math::{length, mat4_mul, sub};
use civbb_format::material::ColorSpace;
use civbb_render::material::{MATERIAL_WORDS, NONE, pack};
use civbb_render::overlay::{NO_TEXTURE, Vertex, lens, pixels};
use civbb_render::skin::{Job, SkinnedMesh, Skinning};
use civbb_render::{
    Access, Batches, Buffer, Capacity, Context, Draw, External, Forward, FrameStatus, Graph, ImageId, MaterialId,
    MeshData, Mirror, Output, Overlay, Pass, Renderer, Result, Scene, Use, View, batch, vk,
};
use civbb_ui::draw::Texture;

use crate::cull::{Frustum, MeshBounds};
use crate::extract::{Camera, Seen, Snapshot};
use crate::package::Package;
use crate::view::Texels;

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
    /// The records last written for its own materials; empty for a new island and after a skipped frame, so the next
    /// frame writes them all.
    packed: Vec<[u32; MATERIAL_WORDS]>,
    /// The last snapshot that showed it.
    seen: u64,
}

/// Overlay vertices a frame can draw (ADR 0117).
const MAX_OVERLAY: u32 = 1 << 16;

/// The near plane's distance in metres, for the desktop camera and a headset's eyes.
pub(crate) const NEAR: f32 = 0.05;

/// A scene and what is in it.
struct Built {
    scene: Scene,
    forward: Forward,
    overlay: Overlay,
    /// While the snapshots have one (ADR 0174).
    mirror: Option<Mirror>,
    /// The glyph atlas's bindless slot and the version uploaded into it (ADR 0116).
    atlas: Option<(u32, u64)>,
    /// By package id: those the last snapshot showed.
    uploads: HashMap<u64, Upload>,
    /// By island key: those of the last snapshot.
    instances: HashMap<u64, Instance>,
    /// What left, each with the number of frames submitted by then: any of those may still use it (ADR 0163).
    retired: Vec<(u64, Retired)>,
}

/// Something no later frame uses, to be freed once the frames in flight are done.
enum Retired {
    Instance(Instance),
    Upload(Upload),
    /// Buffers replaced by larger ones.
    Buffers(Vec<Buffer>),
    Mirror(Mirror),
}

impl Built {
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
                    Retired::Instance(i) => {
                        i.meshes.into_iter().for_each(|m| m.destroy(ctx, scene));
                        i.own.into_iter().for_each(|m| scene.remove_material(m));
                    }
                    Retired::Upload(u) => {
                        u.meshes.into_iter().for_each(|m| scene.remove_mesh(m));
                        u.materials.into_iter().for_each(|m| scene.remove_material(m));
                        for slot in u.bindless.into_iter().filter(|&s| s != NONE) {
                            scene.remove_texture(ctx, slot);
                        }
                    }
                    Retired::Buffers(b) => b.into_iter().for_each(|b| ctx.destroy_buffer(b)),
                    Retired::Mirror(m) => m.destroy(ctx),
                }
            }
        }
    }

    /// # Safety
    ///
    /// The GPU is idle.
    unsafe fn destroy(mut self, ctx: &Context) {
        self.retire(u64::MAX, 0);
        (self.retired).extend(self.mirror.take().map(|m| (0, Retired::Mirror(m))));
        // SAFETY: per the contract.
        unsafe {
            self.free(ctx, 0);
            self.forward.destroy(ctx);
            self.overlay.destroy(ctx);
            self.scene.destroy(ctx);
        }
    }
}

/// Everything on the GPU: the scene with the packages and islands of the last snapshot, and the pipelines.
pub(crate) struct Gpu {
    skinning: Skinning,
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
    pub(crate) fn new(renderer: &Renderer, msaa: u32, views: u32) -> Result<Self> {
        Ok(Gpu {
            skinning: Skinning::new(renderer.context())?,
            samples: renderer.context().samples(msaa),
            views,
            built: None,
            synced: 0,
        })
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
            self.skinning.destroy(ctx.device());
            if let Some(b) = self.built {
                b.destroy(ctx);
            }
        }
    }

    /// Uploads the packages and gives instances to the islands that are new in `snapshot`, and frees those it lacks
    /// once no frame in flight uses them. The scene grows when it cannot hold what is new; the first snapshot sizes
    /// it exactly.
    fn sync(&mut self, renderer: &Renderer, snapshot: &Snapshot) -> Result<()> {
        self.synced += 1;
        let seen = self.synced;
        let ctx = renderer.context();
        let (extra, draws) = need(snapshot, self.built.as_ref());
        let b = match &mut self.built {
            Some(b) => b,
            None => {
                let scene = Scene::new(ctx, extra)?;
                let color = renderer.color_format()?;
                let output = Output {
                    samples: self.samples,
                    views: self.views,
                    ..Output::single(color)
                };
                self.built.insert(Built {
                    forward: Forward::new(ctx, &scene, output, draws)?,
                    overlay: Overlay::new(ctx, &scene, color, self.views, MAX_OVERLAY)?,
                    mirror: None,
                    atlas: None,
                    scene,
                    uploads: HashMap::new(),
                    instances: HashMap::new(),
                    retired: Vec::new(),
                })
            }
        };
        let mut joined = false;
        for i in &snapshot.islands {
            match b.instances.get_mut(&i.key) {
                Some(instance) => instance.seen = seen,
                None => joined = true,
            }
            if let Some(upload) = b.uploads.get_mut(&i.package.id) {
                upload.seen = seen;
            }
        }
        b.retire(seen, renderer.submitted());
        // Made for the target's size; the first frame of a window has none yet.
        let size = snapshot.mirror.and(renderer.extent());
        if b.mirror.as_ref().map(Mirror::target) != size {
            let old = b.mirror.take().map(|m| (renderer.submitted(), Retired::Mirror(m)));
            b.retired.extend(old);
            b.mirror = size.map(|size| Mirror::new(ctx, &b.forward, size)).transpose()?;
        }
        if !b.retired.is_empty() {
            // Whoever joins takes the room of whoever just left instead of growing the scene. Uploads wait for the
            // frames in flight anyway.
            if joined {
                renderer.wait()?;
            }
            // SAFETY: the renderer knows those frames to be finished.
            unsafe { b.free(ctx, renderer.finished()?) };
        }
        b.scene.reserve(ctx, extra)?;
        let outgrown = b.forward.reserve(ctx, draws)?;
        for i in &snapshot.islands {
            if b.instances.contains_key(&i.key) {
                continue;
            }
            let p = &*i.package;
            if !b.uploads.contains_key(&p.id) {
                let u = upload(ctx, &mut b.scene, p, seen)?;
                b.uploads.insert(p.id, u);
            }
            let instance = new_instance(ctx, &mut b.scene, &b.uploads[&p.id], p, seen)?;
            b.instances.insert(i.key, instance);
        }
        for old in [outgrown, b.scene.take_outgrown()] {
            if !old.is_empty() {
                b.retired.push((renderer.submitted(), Retired::Buffers(old)));
            }
        }
        Ok(())
    }
}

/// What `snapshot` adds to `built` (everything without one), and the draws it may make (at least 1).
fn need(snapshot: &Snapshot, built: Option<&Built>) -> (Capacity, u32) {
    let mut new: HashMap<u64, (&Package, u32)> = HashMap::new();
    let mut draws = 0;
    for i in &snapshot.islands {
        let p = &*i.package;
        // Each submesh may add an outline draw (ADR 0034).
        draws += 2 * p.avatar.meshes.iter().map(|m| m.submeshes.len() as u32).sum::<u32>();
        if built.is_none_or(|b| !b.instances.contains_key(&i.key)) {
            new.entry(p.id).or_insert((p, 0)).1 += 1;
        }
    }
    let mut sum = Capacity::default();
    for (id, (p, n)) in new {
        let own: u32 = p.model.animated_materials().map(|(_, m)| m.len() as u32).sum();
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
    // A mirror may show everything once more.
    let times = if snapshot.mirror.is_some() { 2 } else { 1 };
    (sum, (draws * times).max(1))
}

/// Uploads `p`'s textures, materials and meshes for snapshot `seen`.
fn upload(ctx: &Context, scene: &mut Scene, p: &Package, seen: u64) -> Result<Upload> {
    let avatar = &p.avatar;
    let mut bindless = Vec::with_capacity(p.textures.len());
    for (t, decoded) in avatar.textures.iter().zip(&p.textures) {
        bindless.push(match decoded {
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
    let materials = (avatar.materials.iter())
        .map(|m| scene.add_material(ctx, m, &bindless))
        .collect::<Result<Vec<_>>>()?;
    let meshes = (avatar.meshes.iter())
        .map(|m| scene.add_mesh(ctx, m))
        .collect::<Result<Vec<_>>>()?;
    Ok(Upload {
        meshes,
        bounds: avatar.meshes.iter().map(MeshBounds::new).collect(),
        materials,
        bindless,
        seen,
    })
}

/// A new instance of `p`, uploaded as `u`, for snapshot `seen`.
fn new_instance(ctx: &Context, scene: &mut Scene, u: &Upload, p: &Package, seen: u64) -> Result<Instance> {
    let mut own = Vec::new();
    let mut maps = vec![None; p.avatar.meshes.len()];
    for (mesh, indices) in p.model.animated_materials() {
        let mut map = u.materials.clone();
        for &m in indices {
            let id = scene.add_material(ctx, &p.avatar.materials[m as usize], &u.bindless)?;
            map[m as usize] = id;
            own.push(id);
        }
        maps[mesh as usize] = Some(map);
    }
    let meshes = (u.meshes.iter())
        .map(|m| SkinnedMesh::new(ctx, scene, m))
        .collect::<Result<Vec<_>>>()?;
    Ok(Instance {
        package: p.id,
        meshes,
        own,
        maps,
        packed: Vec::new(),
        seen,
    })
}

/// Per-frame scratch reused across frames.
#[derive(Default)]
pub(crate) struct Scratch {
    draws: Vec<Draw>,
    batches: Batches,
    updates: Vec<(u32, [u32; MATERIAL_WORDS])>,
    overlay: Vec<Vertex>,
    frusta: Vec<Frustum>,
    /// The same for the mirror's views.
    mirror_draws: Vec<Draw>,
    mirror_batches: Batches,
    mirror_frusta: Vec<Frustum>,
}

/// Skins and draws the islands of `snapshot`, each with its own instance in `gpu`, from the snapshot's camera;
/// returns the draws and skinned meshes, or `None` if the frame was skipped.
pub(crate) fn draw(
    renderer: &mut Renderer,
    gpu: &mut Gpu,
    snapshot: &Snapshot,
    s: &mut Scratch,
) -> Result<Option<(usize, usize)>> {
    let Camera { eye, target, fov_y, .. } = snapshot.camera;
    let extent = renderer.extent().unwrap_or_default();
    let aspect = extent.width.max(1) as f32 / extent.height.max(1) as f32;
    let view = View::look_at(eye, target, fov_y, aspect, NEAR);
    draw_views(renderer, gpu, snapshot, s, &[view], None, None)
}

/// As [`draw`] from `views`, one per layer of the target by multiview (the eyes of a headset), into `into` or the
/// renderer's own target, keeping the depth in `depth` (a headset's depth swapchain image, ADR 0134). A mesh is drawn when any view sees it; the overlay on its VR panel in every view (ADR 0130),
/// in window pixels only with one view, and the comfort vignette (ADR 0131) and the microphone's state (ADR 0170) in
/// front of every eye, and who talks in the world (ADR 0172). What the views see in the snapshot's mirror is drawn first
/// (ADR 0174); meshes are skinned once for both.
pub(crate) fn draw_views(
    renderer: &mut Renderer,
    gpu: &mut Gpu,
    snapshot: &Snapshot,
    s: &mut Scratch,
    views: &[View],
    into: Option<External>,
    depth: Option<External>,
) -> Result<Option<(usize, usize)>> {
    gpu.sync(renderer, snapshot)?;
    let clear = snapshot.camera.clear;
    s.draws.clear();
    s.updates.clear();
    s.frusta.clear();
    s.frusta.extend(views.iter().map(|v| Frustum::new(&v.view_proj)));
    s.mirror_draws.clear();
    let reflection = snapshot.mirror.and_then(|m| m.reflect(views));
    s.mirror_frusta.clear();
    (s.mirror_frusta).extend(reflection.iter().flat_map(|r| &r.crops).map(Frustum::new));
    let middle = |views: &[View]| -> [f32; 3] {
        std::array::from_fn(|k| views.iter().map(|v| v.eye[k]).sum::<f32>() / views.len() as f32)
    };
    let eye = middle(views);
    let behind = reflection.as_ref().map_or(eye, |r| middle(&r.views));
    let b = gpu.built.as_mut().expect("synced above");
    // An island's records are rewritten only when they change; the first frame writes them all.
    for island in &snapshot.islands {
        let instance = b.instances.get_mut(&island.key).expect("synced above");
        let bindless = &b.uploads[&instance.package].bindless;
        instance.packed.resize(island.materials.len(), [0; MATERIAL_WORDS]);
        for ((m, last), id) in island.materials.iter().zip(&mut instance.packed).zip(&instance.own) {
            let record = pack(m, bindless);
            if record != *last {
                *last = record;
                s.updates.push((id.index, record));
            }
        }
    }
    overlay(renderer.context(), b, snapshot, &mut s.overlay)?;
    let camera = &snapshot.camera;
    let panel = (snapshot.overlay.panel)
        .map(|p| p.matrix(&camera.stage.unwrap_or_else(|| crate::xr::stage(camera))))
        .map(|m| views.iter().map(|v| mat4_mul(&v.view_proj, &m)).collect::<Vec<_>>());
    let b = &*b;
    let mut jobs = Vec::new();
    for island in &snapshot.islands {
        let instance = &b.instances[&island.key];
        let u = &b.uploads[&instance.package];
        let o = island.origin;
        let distance = length(sub(o, eye));
        for (m, joints) in island.joints.iter().enumerate() {
            let Some(joints) = joints else { continue };
            // A mesh wholly outside the view is neither skinned nor drawn (ADR 0077).
            let bounds = u.bounds[m].world_box(joints, &island.weights[m]);
            let sees = |frusta: &[Frustum]| bounds.is_some_and(|(lo, hi)| frusta.iter().any(|f| f.sees(lo, hi)));
            let direct = island.seen != Seen::InMirror && sees(&s.frusta);
            let mirrored = island.seen != Seen::Directly && sees(&s.mirror_frusta);
            if !direct && !mirrored {
                continue;
            }
            let materials = instance.maps[m].as_deref().unwrap_or(&u.materials);
            let (mesh, own, slots) = (&u.meshes[m], &instance.meshes[m], &island.slots[m]);
            if direct {
                mesh.draws(own, materials, slots, distance, &mut s.draws);
            }
            if mirrored {
                mesh.draws(own, materials, slots, length(sub(o, behind)), &mut s.mirror_draws);
            }
            jobs.push(Job {
                mesh: &instance.meshes[m],
                joints,
                weights: &island.weights[m],
            });
        }
    }
    batch(&mut s.draws, &mut s.batches);
    batch(&mut s.mirror_draws, &mut s.mirror_batches);
    let (draws, skinned) = (s.draws.len() + s.mirror_draws.len(), jobs.len());
    let (batches, updates, overlay, skinning) = (&s.batches, &s.updates, &s.overlay, &gpu.skinning);
    let mirror = b.mirror.as_ref().zip(reflection.as_ref());
    let mirror = mirror.map(|(m, r)| (m, r, &s.mirror_batches));
    let build = graph_of(|graph, target| {
        let skinned = graph.import_buffer(b.scene.skinned().handle, &[Access::VertexRead]);
        graph.add(
            Pass::new("skin")
                .buffer(skinned, Access::ComputeWrite)
                // SAFETY: the graph records this outside a rendering scope on the renderer's device.
                .record(|d, cmd| unsafe { skinning.record(d, cmd, &b.scene, &jobs) }),
        );
        let extent = graph.extent(target);
        let depth = depth.map(|d| graph.import_depth(d.image, d.view, extent, d.layers, Use::Undefined, d.last));
        // A window whose size just changed shows its mirror again in the next frame.
        let mirror = mirror.filter(|(m, ..)| m.target() == extent);
        b.forward.add(
            graph, &b.scene, target, depth, skinned, views, batches, updates, clear, mirror,
        );
        // The menu's pixels on its panel, else the window (nothing in a headset), then the lens (ADR 0131), the plane
        // ahead of the head (ADR 0170) and the world (ADR 0172).
        let mut matrices = match panel {
            Some(m) => m,
            None if views.len() == 1 => vec![pixels(extent.width, extent.height)],
            None => vec![[0.0; 16]; views.len()],
        };
        matrices.extend(views.iter().map(|v| lens(v.tangents)));
        let ahead = crate::microphone::ahead(views, camera.stage.map_or(1.0, |s| s.scale));
        matrices.extend(views.iter().map(|v| mat4_mul(&v.view_proj, &ahead)));
        matrices.extend(views.iter().map(|v| v.view_proj));
        b.overlay.add(graph, &b.scene, target, &matrices, overlay);
    });
    let status = match into {
        Some(t) => renderer.frame_into(t, build)?,
        None => renderer.frame(build)?,
    };
    if status == FrameStatus::Skipped {
        // The updates were not recorded: the next frame writes every record again.
        let b = gpu.built.as_mut().expect("synced above");
        b.instances.values_mut().for_each(|i| i.packed.clear());
    }
    Ok((status == FrameStatus::Presented).then_some((draws, skinned)))
}

/// `build` as what [`Renderer::frame`] takes, so a closure's parameter types are inferred before it is passed on.
fn graph_of<'a, F: FnOnce(&mut Graph<'a>, ImageId)>(build: F) -> F {
    build
}

/// Uploads the snapshot's glyph atlas when its version changed and writes its overlay's vertices into `out`, with
/// bindless slots for the atlas and the icons' package textures.
fn overlay(ctx: &Context, b: &mut Built, snapshot: &Snapshot, out: &mut Vec<Vertex>) -> Result<()> {
    let o = &snapshot.overlay;
    if let Some(atlas) = (o.atlas.as_ref()).filter(|a| b.atlas.is_none_or(|(_, version)| version != a.version)) {
        let slot = b.atlas.map(|(slot, _)| slot);
        if slot.is_some() {
            // Rare (new glyphs): the frames in flight may still sample the old atlas.
            // SAFETY: this thread is the only one using the device (ADR 0103 point 5).
            unsafe { ctx.device().device_wait_idle()? };
        }
        // SAFETY: a new slot, or the GPU is idle after the wait above.
        let slot = unsafe { (b.scene).put_flat_texture(ctx, slot, atlas.width, atlas.height, &atlas.rgba)? };
        b.atlas = Some((slot, atlas.version));
    }
    let icons = (o.icons)
        .and_then(|key| b.instances.get(&key))
        .map(|i| &b.uploads[&i.package].bindless);
    let atlas = b.atlas.map_or(NO_TEXTURE, |(slot, _)| slot);
    out.clear();
    crate::talking::draw(&o.talkers, out);
    crate::comfort::vignette(o.vignette, out);
    out.extend(o.list.vertices.iter().map(|v| Vertex {
        pos: v.pos,
        uv: v.uv,
        color: v.color,
        texture: match v.texture {
            Texture::None => NO_TEXTURE,
            Texture::Atlas => atlas,
            Texture::Icon(i) => icons.and_then(|t| t.get(i as usize)).copied().unwrap_or(NO_TEXTURE),
        },
        space: 0,
        depth: 0.0,
    }));
    if let Some(ray) = &o.ray {
        ray.draw(out);
    }
    crate::microphone::draw(o.microphone, out);
    Ok(())
}

#[cfg(test)]
mod tests {
    use civbb_core::math::Pose;
    use civbb_corpus::{Spec, bloated, generate, lean};
    use civbb_format::BlobId;
    use civbb_format::animator::{MeshProperty, Target};
    use civbb_format::material::{ImageFormat, MaterialField, MaterialModel, Texture as Slot, TextureSlot};

    use super::*;
    use crate::frame::Runtime;
    use crate::package::Handle;
    use crate::view::TextureImage;

    /// A renderer of small images, or `None` without a device.
    fn renderer() -> Option<Renderer> {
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
    fn runtime() -> Runtime {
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
    fn end(renderer: &Renderer, gpu: Gpu) {
        // SAFETY: after the wait nothing is in flight.
        unsafe {
            renderer.context().device().device_wait_idle().unwrap();
            gpu.destroy(renderer);
        }
        assert_eq!(renderer.context().validation_errors(), 0);
    }

    /// `x` metres to the side of the origin.
    fn at(x: f32) -> Pose {
        Pose {
            pos: [x, 0.0, 0.0],
            ..Pose::IDENTITY
        }
    }

    /// Avatar `i`: its own mesh sizes, and a texture of its own colour on every material.
    fn package(i: u32) -> Handle {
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
        let mut gpu = Gpu::new(&renderer, 1, 1).unwrap();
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
                assert_eq!(b.scene.used(), need(snapshot, None).0, "frame {frame}");
                assert_eq!(b.scene.texture_count(), shown.len(), "frame {frame}");
            }
            match frame {
                300 => settled = b.scene.capacity(),
                301.. => assert_eq!(b.scene.capacity(), settled, "frame {frame}"),
                _ => {}
            }
            if frame % 50 == 5 {
                let image = renderer.read_last().unwrap();
                let mut fresh = Gpu::new(&renderer, 1, 1).unwrap();
                draw(&mut renderer, &mut fresh, snapshot, &mut scratch).unwrap();
                assert!(
                    image == renderer.read_last().unwrap(),
                    "frame {frame} differs from a fresh scene's"
                );
                let colours: std::collections::HashSet<&[u8]> = image.chunks(4).collect();
                assert!(colours.len() > 10, "avatars are in view");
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
        let mut gpu = Gpu::new(&renderer, 1, 1).unwrap();
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        let mut frame = |runtime: &mut Runtime, gpu: &mut Gpu| {
            runtime.step(1.0 / 60.0);
            let snapshot = runtime.world.resource::<Snapshot>();
            let counts = draw(&mut renderer, gpu, snapshot, &mut scratch).unwrap().unwrap();
            let image = renderer.read_last().unwrap();
            let mut fresh = Gpu::new(&renderer, 1, 1).unwrap();
            draw(&mut renderer, &mut fresh, snapshot, &mut scratch).unwrap();
            assert!(image == renderer.read_last().unwrap(), "differs from a fresh scene's");
            end(&renderer, fresh);
            let b = gpu.built.as_ref().unwrap();
            assert_eq!(b.scene.used(), need(snapshot, None).0);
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
        let mut gpu = Gpu::new(&renderer, 1, 1).unwrap();
        let mut scratch = Scratch::default();
        // The body's emission is animated, so each island has its own record of its material.
        let mut avatar = generate(&lean());
        let mut emission = avatar.clips[0].curves[0].clone();
        emission.target = Target::Mesh {
            mesh: 0,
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

        let mut fresh = Gpu::new(&renderer, 1, 1).unwrap();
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
        let mut gpu = Gpu::new(&renderer, 1, 1).unwrap();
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
}
