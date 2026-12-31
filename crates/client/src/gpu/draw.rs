//! Draws a snapshot with what is on the GPU: culls its meshes, packs the changed materials, records skinning, the mirror,
//! the forward pass and the overlay (ADRs 0077, 0103, 0174).

use civbb_core::math::{length, mat4_mul, sub};
use civbb_render::material::{MATERIAL_WORDS, pack};
use civbb_render::overlay::{NO_TEXTURE, Vertex, lens, pixels};
use civbb_render::skin::Job;
use civbb_render::{
    Access, Batches, Context, Draw, External, FrameStatus, Graph, ImageId, Marks, Pass, Renderer, Result, Shown, Use,
    View, batch,
};
use civbb_ui::draw::Texture;

use super::{Built, Gpu};
use crate::cull::Frustum;
use crate::extract::{Camera, IslandSnapshot, Seen, Snapshot};

/// The near plane's distance in metres: the world's for the desktop camera, the user's for a headset's eyes.
pub(crate) const NEAR: f32 = 0.05;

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
    /// The views with the snapshot's time.
    views: Vec<View>,
}

impl Scratch {
    /// The last draw's draws from the views, in the order they were numbered.
    pub(super) fn draws(&self) -> &[Draw] {
        &self.draws
    }
}

/// What of a draw is not the snapshot's.
#[derive(Default)]
pub(super) struct How {
    /// Into this instead of the renderer's own target.
    pub(super) into: Option<External>,
    /// Keeping the depth here.
    pub(super) depth: Option<External>,
    /// From another's camera than the frame's: the player with its head, nothing made for its own eye (ADR 0314).
    pub(super) outside: bool,
    /// With the object mask, for one view.
    pub(super) marks: bool,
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
    let how = How {
        into,
        depth,
        ..How::default()
    };
    draw_with(renderer, gpu, snapshot, s, views, &how)
}

/// As [`draw_views`], and as `how` says.
pub(super) fn draw_with(
    renderer: &mut Renderer,
    gpu: &mut Gpu,
    snapshot: &Snapshot,
    s: &mut Scratch,
    views: &[View],
    how: &How,
) -> Result<Option<(usize, usize)>> {
    gpu.sync(renderer, snapshot)?;
    if how.marks {
        let size = renderer.extent().unwrap_or_default();
        let b = gpu.built.as_mut().expect("synced above");
        if b.marks.is_none() {
            b.marks = Some(Marks::new(renderer.context(), &b.forward, size)?);
        }
    }
    // Taken and put back, to be borrowed beside the other buffers.
    let mut timed = std::mem::take(&mut s.views);
    timed.clear();
    timed.extend(views.iter().map(|v| View {
        time: snapshot.time,
        ..*v
    }));
    let views = &timed[..];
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
        // Without one it did not fit (ADR 0180).
        let Some(instance) = b.instances.get_mut(&island.key) else {
            continue;
        };
        let bindless = &b.uploads[&instance.package].bindless;
        instance.packed.resize(island.materials.len(), [0; MATERIAL_WORDS]);
        for ((m, last), id) in island.materials.iter().zip(&mut instance.packed).zip(&instance.own) {
            let record = pack(m, bindless);
            if record != *last {
                *last = record;
                s.updates.push((id.index, record));
            }
        }
        for (painted, id) in island.painted.iter().zip(&instance.painted) {
            if let Some((paint, m)) = painted
                && *paint > instance.paints
            {
                s.updates.push((id.index, pack(m, bindless)));
            }
        }
        instance.paints = island.paints;
    }
    match how.outside {
        true => s.overlay.clear(),
        false => overlay(renderer.context(), b, snapshot, &mut s.overlay)?,
    }
    let camera = &snapshot.camera;
    let panel = (snapshot.overlay.panel)
        .map(|p| p.matrix(&camera.stage.unwrap_or_else(|| crate::xr::stage(camera))))
        .map(|m| views.iter().map(|v| mat4_mul(&v.view_proj, &m)).collect::<Vec<_>>());
    let b = &*b;
    let skinning = gpu.skinning.as_ref().expect("synced above");
    let mut jobs = Vec::new();
    for island in &snapshot.islands {
        let Some(instance) = b.instances.get(&island.key) else {
            continue;
        };
        let u = &b.uploads[&instance.package];
        let o = island.origin;
        let distance = length(sub(o, eye));
        for (m, joints) in island.joints.iter().enumerate() {
            let Some(joints) = joints else { continue };
            // A mesh wholly outside the view is neither skinned nor drawn (ADR 0077).
            let bounds = u.bounds[m].world_box(joints, &island.weights[m]);
            let sees = |frusta: &[Frustum]| bounds.is_some_and(|(lo, hi)| frusta.iter().any(|f| f.sees(lo, hi)));
            // Another's camera sees what a mirror would.
            let not_for = if how.outside { Seen::Directly } else { Seen::InMirror };
            let direct = island.seen != not_for && sees(&s.frusta);
            let mirrored = island.seen != Seen::Directly && sees(&s.mirror_frusta);
            if !direct && !mirrored {
                continue;
            }
            let map = instance.maps[m].as_deref().or(instance.base.as_deref());
            let materials = map.unwrap_or(&u.materials);
            let (mesh, own, slots) = (&u.meshes[m], &instance.meshes[m], &island.slots[m]);
            if direct {
                let shown = shown(island, distance);
                mesh.draws(own, materials, slots, shown, &mut s.draws);
            }
            if mirrored {
                let shown = shown(island, length(sub(o, behind)));
                mesh.draws(own, materials, slots, shown, &mut s.mirror_draws);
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
    let (batches, updates, overlay) = (&s.batches, &s.updates, &s.overlay);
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
        let depth = how
            .depth
            .map(|d| graph.import_depth(d.image, d.view, extent, d.layers, Use::Undefined, d.last));
        // A window whose size just changed shows its mirror again in the next frame.
        let mirror = mirror.filter(|(m, ..)| m.target() == extent);
        // With a look the scene goes into the effects' image, and from there into the target, under the UI (ADR 0253).
        let effects = b.effects.as_ref().filter(|p| !how.outside && p.target() == extent);
        let effects = effects.map(|p| (p, p.import(graph)));
        let scene = effects.map_or(target, |(_, image)| image);
        let sent = b.forward.add(
            graph, &b.scene, scene, depth, skinned, views, batches, updates, clear, mirror,
        );
        if let Some(marks) = b.marks.as_ref().filter(|_| how.marks) {
            b.forward.mark(graph, &b.scene, &sent, batches, marks);
        }
        if let Some((p, image)) = effects {
            let tangents: Vec<_> = views.iter().map(|v| v.tangents).collect();
            p.add(graph, image, target, &snapshot.look, &tangents);
        }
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
    let status = match how.into {
        Some(t) => renderer.frame_into(t, build)?,
        None => renderer.frame(build)?,
    };
    s.views = timed;
    if status == FrameStatus::Skipped {
        // The updates were not recorded: the next frame writes every record again.
        let b = gpu.built.as_mut().expect("synced above");
        for i in b.instances.values_mut() {
            i.packed.clear();
            i.paints = 0;
        }
    }
    Ok((status == FrameStatus::Presented).then_some((draws, skinned)))
}

/// What every draw of `island` shares, seen from `distance`.
fn shown(island: &IslandSnapshot, distance: f32) -> Shown {
    Shown {
        distance,
        faded: island.faded,
        scale: island.scale,
    }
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
    // First, so that names, marks, vignette and menu stay on top. Without its texture nothing: it would be a white sheet.
    if let Some(picture) = &o.image {
        let slot = (b.instances.get(&picture.island))
            .and_then(|i| b.uploads[&i.package].bindless.get(picture.texture as usize));
        if let Some(&slot) = slot.filter(|&&s| s != NO_TEXTURE) {
            crate::toys::image::draw(picture, slot, out);
        }
    }
    crate::nameplates::draw(&o.plates, atlas, out);
    crate::talking::draw(&o.talkers, out);
    crate::toys::marks::draw(&o.marks, out);
    crate::toys::marks::draw(&o.presses, out);
    crate::nameplates::draw(o.quests.as_slice(), atlas, out);
    crate::nameplates::draw(o.note.as_slice(), atlas, out);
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
        level: 0.0,
    }));
    if let Some(ray) = &o.ray {
        ray.draw(out);
    }
    crate::microphone::draw(o.microphone, o.silenced, out);
    Ok(())
}

#[cfg(test)]
mod tests {
    use civbb_corpus::{generate, lean};
    use civbb_format::animator::{MeshProperty, Target};
    use civbb_format::material::{Blink, Emission, MaterialField, MaterialModel};
    use civbb_format::world::{Asset, MaterialName, Meaning, Scripts, World};
    use civbb_format::{BlobId, Document, Role};

    use super::super::need;
    use super::super::tests::{at, end, renderer, runtime};
    use super::*;
    use crate::package::Package;

    /// The lean avatar as a world whose scripts can set values of `painted`, its outfit's emission animated on the body
    /// too, so that there are records of both kinds.
    fn paintable(painted: &[u32]) -> Document {
        let mut document = generate(&lean());
        let mut emission = document.clips[0].curves[0].clone();
        emission.target = Target::Mesh {
            mesh: 0,
            property: MeshProperty::Material {
                field: MaterialField::Emission,
                component: 1,
                srgb: true,
            },
        };
        document.clips[0].curves.push(emission);
        let mut scripts = Scripts::new(BlobId::of(b"module"));
        scripts.assets = painted.iter().map(|&m| Asset::Material(m)).collect();
        scripts.names = (0..scripts.assets.len() as u32)
            .map(|material| MaterialName {
                material,
                name: "_Glossiness".into(),
                means: Meaning::Number(MaterialField::Roughness),
                start: None,
            })
            .collect();
        document.role = Role::World(World {
            scripts: Some(scripts),
            ..World::default()
        });
        document
    }

    /// What scripts paint is drawn, also when the frame that had it first was skipped. Skips without a device.
    #[test]
    fn a_painted_material_is_drawn() {
        let Some(mut renderer) = renderer() else { return };
        let document = paintable(&[]);
        let outfit = document.meshes[1].submeshes[0].material;
        let mut material = document.materials[outfit as usize].clone();
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        let package = Package::new(paintable(&[outfit]), Vec::new());
        runtime.spawn_package(&package, 0, true, at(0.0));
        runtime.step(1.0 / 60.0);
        let mut snapshot = runtime.world.resource_mut::<Snapshot>();
        assert!(!snapshot.islands[0].materials.is_empty());
        draw(&mut renderer, &mut gpu, &snapshot, &mut scratch).unwrap();
        let mut before = renderer.read_last().unwrap();

        for (paint, color, skipped) in [(1, [1.0, 0.0, 0.0, 1.0], false), (2, [0.0, 0.0, 1.0, 1.0], true)] {
            let MaterialModel::Toon(t) = &mut material.model else {
                panic!("toon")
            };
            (t.base_color, t.shade_color) = (color, [color[0], color[1], color[2]]);
            let island = &mut snapshot.islands[0];
            (island.painted, island.paints) = (vec![Some((paint, material.clone()))], paint);
            if skipped {
                renderer.resize(0, 0);
                assert_eq!(draw(&mut renderer, &mut gpu, &snapshot, &mut scratch).unwrap(), None);
                renderer.resize(64, 64);
            }
            draw(&mut renderer, &mut gpu, &snapshot, &mut scratch).unwrap();
            let after = renderer.read_last().unwrap();
            let mut fresh = Gpu::new(&renderer, 1, 1);
            draw(&mut renderer, &mut fresh, &snapshot, &mut scratch).unwrap();
            assert!(before != after, "the change is in view");
            assert!(after == renderer.read_last().unwrap(), "differs from a fresh scene's");
            end(&renderer, fresh);
            before = after;
        }
        end(&renderer, gpu);
    }

    #[test]
    fn only_listed_materials_get_records() {
        let records = |document: Document| {
            let mut runtime = runtime();
            runtime.spawn_package(&Package::new(document, Vec::new()), 0, true, at(0.0));
            runtime.step(1.0 / 60.0);
            need(runtime.world.resource::<Snapshot>(), None).materials
        };
        // Without names: the avatar as it was.
        let mut unnamed = paintable(&[]);
        unnamed.role = generate(&lean()).role;
        let without = records(unnamed);
        let with = [&[] as &[u32], &[0], &[0, 1]].map(|painted| records(paintable(painted)));
        assert_eq!(with, [without, without + 1, without + 2]);
    }

    /// The snapshot's time reaches the materials (ADR 0260): emission that blinks once in two seconds is on in the first and
    /// off in the second. Skips without a device.
    #[test]
    fn what_blinks_follows_the_snapshots_time() {
        let Some(mut renderer) = renderer() else { return };
        let mut avatar = generate(&lean());
        for m in &mut avatar.materials {
            if let MaterialModel::Toon(t) = &mut m.model {
                t.emission = Some(Emission {
                    color: [0.5, 0.0, 0.0],
                    tex: None,
                    strength: 1.0,
                    main_strength: 0.0,
                    gradient: None,
                    blink: Some(Blink {
                        strength: 1.0,
                        hard: true,
                        speed: std::f32::consts::PI,
                        phase: 0.0,
                    }),
                });
            }
        }
        let package = crate::package::Package::new(avatar, Vec::new());
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        runtime.spawn_package(&package, 0, true, at(0.0));
        runtime.step(1.0 / 60.0);
        let mut snapshot = runtime.world.resource_mut::<Snapshot>();
        let [on, off, again] = [0.5, 1.5, 2.5].map(|time| {
            snapshot.time = time;
            draw(&mut renderer, &mut gpu, &snapshot, &mut scratch).unwrap();
            renderer.read_last().unwrap()
        });
        let light = |image: &[u8]| image.iter().map(|&b| u64::from(b)).sum::<u64>();
        assert!(light(&on) > light(&off) + 1000, "{} and {}", light(&on), light(&off));
        assert!(on == again, "the next blink looks like the first");
        end(&renderer, gpu);
    }
}
