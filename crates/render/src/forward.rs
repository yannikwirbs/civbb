//! The forward pass: draws sorted into runs by pipeline, one indirect multi-draw per run, vertices pulled from the
//! scene's shared buffers and textures from the bindless array (design doc §6 "GPU-driven path", ADR 0023).

use ash::vk;
use civbb_core::math::{dot, mat4_mul, normalize, rotate};
use civbb_format::math::{Mat4, Quat, Vec3};
use civbb_format::mesh::Submesh;

use crate::graph::{Access, BufferId, Graph, ImageDesc, ImageId, Load, Pass};
use crate::material::{MATERIAL_WORDS, PipelineKey, Shader};
use crate::memory::{bytes, update};
use crate::mirror::{Mirror, Reflection, Surface};
use crate::scene::{MaterialId, MeshData, Scene};
use crate::skin::SkinnedMesh;
use crate::{Buffer, Context, MemoryLocation, Result};

mod marks;
pub use marks::Marks;

const SPIRV: &[u8] = include_bytes!("../shaders/spv/mesh.spv");
/// Push constants: five buffer addresses.
const PUSH_SIZE: u32 = 40;
/// Words per draw record (`Draw` in `mesh.slang`).
const RECORD_WORDS: usize = 5;
/// Words per `VkDrawIndexedIndirectCommand`.
const COMMAND_WORDS: usize = 5;
/// Words of the view record (`View` in `mesh.slang`).
const VIEW_WORDS: usize = 32;

/// The depth format: 32-bit float, cleared to 0 (reverse Z: near is 1, infinitely far is 0).
pub const DEPTH: vk::Format = vk::Format::D32_SFLOAT;

/// Towards the light of [`View::look_at`] (not normalised): the upper front left.
pub const LIGHT_TOWARDS: Vec3 = [-0.3, 0.8, 0.5];
/// The colour of [`View::look_at`]'s light.
pub const LIGHT_COLOR: Vec3 = [1.0; 3];
/// The ambient light of [`View::look_at`].
pub const AMBIENT: Vec3 = [0.3; 3];

/// The camera and the light of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// World to clip space, column-major; clip depth is reverse Z.
    pub view_proj: Mat4,
    /// Camera position, for view-dependent shading.
    pub eye: Vec3,
    /// Unit direction towards the one directional light.
    pub light_dir: Vec3,
    /// The light's colour: what a white Lambert surface facing it shows.
    pub light_color: Vec3,
    /// Uniform ambient light.
    pub ambient: Vec3,
    /// The tangents of the field of view's left, right, up and down edges (left and down negative), for UI fixed to
    /// the head ([`crate::overlay::lens`]).
    pub tangents: [f32; 4],
    /// Seconds, for materials that move; 0 in a still picture.
    pub time: f32,
}

impl View {
    /// A camera at `eye` looking at `target` with +Y up, a vertical field of view `fov_y` (radians), `aspect`
    /// (width over height) and a near plane at `near`, with an infinite far plane and reverse Z; lit from the
    /// upper front left.
    pub fn look_at(eye: Vec3, target: Vec3, fov_y: f32, aspect: f32, near: f32) -> Self {
        let sub = |a: Vec3, b: Vec3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot = |a: Vec3, b: Vec3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cross = |a: Vec3, b: Vec3| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let unit = |a: Vec3| {
            let l = dot(a, a).sqrt();
            a.map(|x| x / l)
        };
        let f = unit(sub(target, eye));
        let s = unit(cross(f, [0.0, 1.0, 0.0]));
        let u = cross(s, f);
        let view: Mat4 = [
            s[0],
            u[0],
            -f[0],
            0.0,
            s[1],
            u[1],
            -f[1],
            0.0,
            s[2],
            u[2],
            -f[2],
            0.0,
            -dot(s, eye),
            -dot(u, eye),
            dot(f, eye),
            1.0,
        ];
        let g = 1.0 / (fov_y / 2.0).tan();
        // Y flipped for Vulkan's downward clip Y; depth = near / distance.
        let proj: Mat4 = [
            g / aspect,
            0.0,
            0.0,
            0.0,
            0.0,
            -g,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            -1.0,
            0.0,
            0.0,
            near,
            0.0,
        ];
        View {
            view_proj: mat4_mul(&proj, &view),
            eye,
            light_dir: unit(LIGHT_TOWARDS),
            light_color: LIGHT_COLOR,
            ambient: AMBIENT,
            tangents: [-aspect / g, aspect / g, 1.0 / g, -1.0 / g],
            time: 0.0,
        }
    }

    /// An eye at `pos` turned by `rot` (looking along its -Z, +Y up, as OpenXR's views) with an asymmetric field of
    /// view: `fov` is the angles of the left, right, up and down edges in radians (left and down negative), with an
    /// infinite far plane and reverse Z at `near`; lit as [`View::look_at`].
    pub fn eye(pos: Vec3, rot: Quat, fov: [f32; 4], near: f32) -> Self {
        let [a, b, c] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|axis| rotate(rot, axis));
        let view: Mat4 = [
            a[0],
            b[0],
            c[0],
            0.0,
            a[1],
            b[1],
            c[1],
            0.0,
            a[2],
            b[2],
            c[2],
            0.0,
            -dot(a, pos),
            -dot(b, pos),
            -dot(c, pos),
            1.0,
        ];
        let [l, r, u, d] = fov.map(f32::tan);
        // Y flipped for Vulkan's downward clip Y; depth = near / distance.
        let proj: Mat4 = [
            2.0 / (r - l),
            0.0,
            0.0,
            0.0,
            0.0,
            -2.0 / (u - d),
            0.0,
            0.0,
            (r + l) / (r - l),
            -(u + d) / (u - d),
            0.0,
            -1.0,
            0.0,
            0.0,
            near,
            0.0,
        ];
        View {
            view_proj: mat4_mul(&proj, &view),
            eye: pos,
            light_dir: normalize(LIGHT_TOWARDS),
            light_color: LIGHT_COLOR,
            ambient: AMBIENT,
            tangents: [l, r, u, d],
            time: 0.0,
        }
    }

    fn words(&self) -> [u32; VIEW_WORDS] {
        let mut w = [0.0; VIEW_WORDS];
        w[..16].copy_from_slice(&self.view_proj);
        for (i, v) in [self.eye, self.light_dir, self.light_color, self.ambient]
            .iter()
            .enumerate()
        {
            w[16 + i * 4..][..3].copy_from_slice(v);
        }
        w[19] = self.time; // the eye's w
        w.map(f32::to_bits)
    }
}

/// What all draws of one instance share; see the fields of [`Draw`] of the same names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// Distance from the camera.
    pub distance: f32,
    /// How much of it is left out.
    pub faded: f32,
    /// The avatar's size against its size as built.
    pub scale: f32,
}

/// One submesh of one mesh instance to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    /// First index in the scene's index buffer.
    pub first_index: u32,
    /// Number of indices.
    pub index_count: u32,
    /// The instance's first vertex in the skinned buffer.
    pub skinned: u32,
    /// The mesh's first vertex in the attribute buffer.
    pub attrs: u32,
    /// The material.
    pub material: MaterialId,
    /// Distance from the camera, ordering blended draws back to front.
    pub distance: f32,
    /// How much of it is left out, from 0 (none) to 1 (all), as a pattern of pixels (ADR 0248).
    pub faded: f32,
    /// The avatar's size against its size as built, for what is given in metres: outlines (ADR 0325).
    pub scale: f32,
}

impl MeshData {
    /// The submesh that `draw` (of this mesh, from [`MeshData::draws`]) draws.
    pub fn submesh_of(&self, draw: &Draw) -> Option<usize> {
        // An empty one starts where the next does.
        let same =
            |s: &Submesh| self.index_base + s.first_index == draw.first_index && s.index_count == draw.index_count;
        self.submeshes.iter().position(same)
    }

    /// Adds a draw per submesh of `instance` (an instance of this mesh), and an outline draw after it if its
    /// material has one; `materials` maps the avatar's material indices to the scene's. `slots`, when not empty,
    /// replaces each submesh's own material index (an animated material slot). Submeshes whose material is out of
    /// range are skipped. All are `shown` alike.
    pub fn draws(
        &self,
        instance: &SkinnedMesh,
        materials: &[MaterialId],
        slots: &[u32],
        shown: Shown,
        out: &mut Vec<Draw>,
    ) {
        for (i, s) in self.submeshes.iter().enumerate() {
            let index = slots.get(i).copied().unwrap_or(s.material);
            if let Some(&material) = materials.get(index as usize) {
                let draw = Draw {
                    first_index: self.index_base + s.first_index,
                    index_count: s.index_count,
                    skinned: instance.base(),
                    attrs: self.vertex_base,
                    material,
                    distance: shown.distance,
                    faded: shown.faded,
                    scale: shown.scale,
                };
                out.push(draw);
                if let Some(key) = material.outline {
                    out.push(Draw {
                        material: MaterialId { key, ..material },
                        ..draw
                    });
                }
            }
        }
    }
}

/// Consecutive draws sharing a pipeline and whether they write depth: one indirect multi-draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// The pipeline.
    pub key: PipelineKey,
    /// They write depth.
    pub depth: bool,
    /// First draw.
    pub first: u32,
    /// Number of draws.
    pub count: u32,
}

/// A frame's draws as the GPU reads them: a record and an indirect command per draw, and the runs over them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batches {
    /// Per draw: material, first skinned vertex, first attribute vertex, how much it is faded, the avatar's size.
    pub records: Vec<u32>,
    /// Per draw: index count, instance count 1, first index, vertex offset 0, first instance = the draw's index.
    pub commands: Vec<u32>,
    /// Runs of draws sharing a pipeline, in draw order.
    pub runs: Vec<Run>,
}

impl Batches {
    /// Number of draws.
    pub fn len(&self) -> usize {
        self.records.len() / RECORD_WORDS
    }

    /// Whether there are no draws.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

/// Sorts `draws` and fills `out`: opaque draws first, grouped by pipeline; then blended draws by render queue and
/// back to front, each run of one pipeline merged. Draws with equal keys keep their order.
pub fn batch(draws: &mut [Draw], out: &mut Batches) {
    draws.sort_by(|a, b| {
        let (ka, kb) = (a.material.key, b.material.key);
        ka.blend.cmp(&kb.blend).then_with(|| {
            if ka.blend {
                let by_queue = a.material.queue.cmp(&b.material.queue);
                by_queue.then(b.distance.total_cmp(&a.distance))
            } else {
                ka.index().cmp(&kb.index())
            }
        })
    });
    out.records.clear();
    out.commands.clear();
    out.runs.clear();
    for (i, d) in draws.iter().enumerate() {
        let i = i as u32;
        let (faded, scale) = (d.faded.to_bits(), d.scale.to_bits());
        out.records.extend([d.material.index, d.skinned, d.attrs, faded, scale]);
        out.commands.extend([d.index_count, 1, d.first_index, 0, i]);
        match out.runs.last_mut() {
            Some(run) if (run.key, run.depth) == (d.material.key, d.material.depth) => run.count += 1,
            _ => out.runs.push(Run {
                key: d.material.key,
                depth: d.material.depth,
                first: i,
                count: 1,
            }),
        }
    }
}

/// What a [`Forward`] draws into (ADR 0120).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Output {
    /// The target's format.
    pub color: vk::Format,
    /// Samples per pixel; above 1 the pass draws multisampled and resolves into the target.
    pub samples: vk::SampleCountFlags,
    /// Views drawn at once by multiview, one per target layer; 1 is no multiview.
    pub views: u32,
}

impl Output {
    /// One view, single-sampled, into `color` images.
    pub fn single(color: vk::Format) -> Self {
        Output {
            color,
            samples: vk::SampleCountFlags::TYPE_1,
            views: 1,
        }
    }

    /// The view mask of a pass drawing the views: none for one.
    pub(crate) fn view_mask(&self) -> u32 {
        if self.views > 1 { (1 << self.views) - 1 } else { 0 }
    }
}

/// A frame's buffers in the graph, as [`Forward::add`] wrote them, for [`Forward::mark`].
pub struct Sent {
    skinned: BufferId,
    view: BufferId,
    records: BufferId,
    commands: BufferId,
    materials: BufferId,
}

/// One pass over the frame's draws: the mirror's or the views' own.
struct Part<'a> {
    name: &'static str,
    target: ImageId,
    depth: Option<ImageId>,
    /// Its first view and draw in the frame's buffers.
    first_view: u32,
    first_draw: u32,
    runs: Vec<Run>,
    /// The pixels drawn.
    area: vk::Rect2D,
    clear: [f32; 4],
    /// The mirror it shows, and its image.
    shown: Option<(&'a Mirror, Surface, ImageId)>,
    /// What the target is, and a pipeline per key for it.
    output: Output,
    pipelines: &'a [vk::Pipeline],
}

/// The forward pipelines (one per [`PipelineKey`]) and the per-frame view, draw record and command buffers.
pub struct Forward {
    layout: vk::PipelineLayout,
    pipelines: Vec<vk::Pipeline>,
    view: Buffer,
    records: Buffer,
    commands: Buffer,
    max_draws: u32,
    output: Output,
}

impl Forward {
    /// Creates every pipeline for drawing `scene` into `output`'s images, and room for `max_draws` draws a frame.
    pub fn new(ctx: &Context, scene: &Scene, output: Output, max_draws: u32) -> Result<Self> {
        use vk::BufferUsageFlags as U;
        let gpu = MemoryLocation::GpuOnly;
        let [records, commands] = draw_buffers(ctx, max_draws)?;
        let d = ctx.device();
        let code: Vec<u32> = SPIRV.as_chunks().0.iter().map(|&c| u32::from_le_bytes(c)).collect();
        let range = vk::PushConstantRange {
            stage_flags: vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
            offset: 0,
            size: PUSH_SIZE,
        };
        let sets = [scene.textures().layout()];
        let mut f = Forward {
            layout: vk::PipelineLayout::null(),
            pipelines: Vec::new(),
            view: ctx.create_buffer(
                "view",
                // The views, then those of a mirror (ADR 0174).
                2 * u64::from(output.views) * VIEW_WORDS as u64 * 4,
                U::STORAGE_BUFFER | U::TRANSFER_DST,
                gpu,
            )?,
            records,
            commands,
            max_draws,
            output,
        };
        // SAFETY: valid create infos; on failure everything created so far is destroyed.
        let built = unsafe {
            (|| -> Result<()> {
                f.layout = d.create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&sets)
                        .push_constant_ranges(&[range]),
                    None,
                )?;
                let module = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
                let pipelines = create_pipelines(d, f.layout, module, output, false);
                d.destroy_shader_module(module, None);
                f.pipelines = pipelines?;
                Ok(())
            })()
        };
        match built {
            Ok(()) => Ok(f),
            Err(e) => {
                // SAFETY: nothing was used on the GPU; null handles are ignored.
                unsafe { f.destroy(ctx) };
                Err(e)
            }
        }
    }

    /// Makes room for `max_draws` draws a frame, at least twice the old number if that is too few; returns the
    /// buffers it replaced, to be destroyed once the GPU no longer uses them.
    pub fn reserve(&mut self, ctx: &Context, max_draws: u32) -> Result<Vec<Buffer>> {
        if max_draws <= self.max_draws {
            return Ok(Vec::new());
        }
        let n = max_draws.max(self.max_draws.saturating_mul(2));
        let [records, commands] = draw_buffers(ctx, n)?;
        self.max_draws = n;
        Ok(vec![
            std::mem::replace(&mut self.records, records),
            std::mem::replace(&mut self.commands, commands),
        ])
    }

    /// What it draws into.
    pub fn output(&self) -> Output {
        self.output
    }

    /// Adds the frame's passes to `graph`: one writing the views, draw records, commands and the changed
    /// `materials` (index from [`Scene::add_material`], record from [`crate::material::pack`]), then the forward pass
    /// drawing `batches` into `target` (cleared to `clear`) with a transient depth buffer, view `i` into layer `i`;
    /// multisampled, into a transient colour image resolved into `target`. With `depth` (a [`DEPTH`] image of
    /// `target`'s size and layers, single-sampled), the depth is drawn into it instead, or resolved into it from
    /// sample zero when multisampled (ADR 0134). `skinned` is [`Scene::skinned`] in the graph, written by an
    /// earlier skinning pass. With `mirror` (made for `target`'s size), a pass before the forward pass draws what
    /// `views` see in it, those batches from its own views, and the forward pass shows that on its surface (ADR 0174).
    ///
    /// # Panics
    ///
    /// If the batches hold more draws than [`Forward::new`] or [`Forward::reserve`] made room for, a material index is
    /// past the scene's buffer, or the views and `target`'s layers are not the [`Output`]'s view count.
    #[allow(clippy::too_many_arguments)]
    pub fn add<'a>(
        &'a self,
        graph: &mut Graph<'a>,
        scene: &'a Scene,
        target: ImageId,
        depth: Option<ImageId>,
        skinned: BufferId,
        views: &[View],
        batches: &Batches,
        materials: &[(u32, [u32; MATERIAL_WORDS])],
        clear: [f32; 4],
        mirror: Option<(&'a Mirror, &Reflection, &Batches)>,
    ) -> Sent {
        let mirrored = mirror.map_or(&[][..], |(_, r, _)| &r.views);
        let mut records = batches.records.clone();
        let mut commands = batches.commands.clone();
        if let Some((_, _, b)) = mirror {
            records.extend_from_slice(&b.records);
            commands.extend_from_slice(&b.commands);
        }
        assert!(
            records.len() / RECORD_WORDS <= self.max_draws as usize,
            "more draws than Forward has room for"
        );
        let record = (MATERIAL_WORDS * 4) as u64;
        let material_writes: Vec<(u64, Vec<u8>)> = materials
            .iter()
            .map(|(index, words)| {
                assert!(
                    *index < scene.capacity().materials,
                    "material {index} is not in the scene"
                );
                (u64::from(*index) * record, bytes(words))
            })
            .collect();
        let n = self.output.views;
        assert!(
            views.len() == n as usize && graph.layers(target) == n && [0, views.len()].contains(&mirrored.len()),
            "a view and a target layer per view of the Output"
        );
        let view_words: Vec<u32> = views.iter().chain(mirrored).flat_map(View::words).collect();
        let (records, commands) = (bytes(&records), bytes(&commands));
        let buffers = Sent {
            skinned,
            view: graph.import_buffer(self.view.handle, &[Access::VertexRead, Access::FragmentRead]),
            records: graph.import_buffer(self.records.handle, &[Access::VertexRead]),
            commands: graph.import_buffer(self.commands.handle, &[Access::IndirectRead]),
            materials: graph.import_buffer(scene.materials().handle, &[Access::VertexRead, Access::FragmentRead]),
        };
        graph.add(
            Pass::new("draw upload")
                .buffer(buffers.view, Access::TransferWrite)
                .buffer(buffers.records, Access::TransferWrite)
                .buffer(buffers.commands, Access::TransferWrite)
                .buffer(buffers.materials, Access::TransferWrite)
                .record(move |d, cmd| {
                    // SAFETY: the graph records this outside a rendering scope; the buffers hold max_draws draws and
                    // twice the views, and every material written was added to the scene.
                    unsafe {
                        update(d, cmd, &self.view, 0, &bytes(&view_words));
                        update(d, cmd, &self.records, 0, &records);
                        update(d, cmd, &self.commands, 0, &commands);
                        for (offset, data) in &material_writes {
                            update(d, cmd, scene.materials(), *offset, data);
                        }
                    }
                }),
        );
        let all = vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent: graph.extent(target),
        };
        let shown = mirror.map(|(mirror, reflection, b)| {
            assert!(mirror.target() == all.extent, "a mirror made for another target");
            let image = mirror.import(graph);
            let part = Part {
                name: "mirror",
                target: image,
                depth: None,
                first_view: n,
                first_draw: batches.len() as u32,
                runs: b.runs.clone(),
                area: reflection.pixels(graph.extent(image)),
                clear,
                shown: None,
                output: self.output,
                pipelines: &self.pipelines,
            };
            self.pass(graph, scene, &buffers, part);
            (mirror, reflection.surface, image)
        });
        let part = Part {
            name: "forward",
            target,
            depth,
            first_view: 0,
            first_draw: 0,
            runs: batches.runs.clone(),
            area: all,
            clear,
            shown,
            output: self.output,
            pipelines: &self.pipelines,
        };
        self.pass(graph, scene, &buffers, part);
        buffers
    }

    /// Adds the pass drawing `part` of the frame.
    fn pass<'a>(&'a self, graph: &mut Graph<'a>, scene: &'a Scene, buffers: &Sent, part: Part<'a>) {
        let Output { color, samples, views } = part.output;
        let extent = graph.extent(part.target);
        let attachment = |format, usage| ImageDesc {
            samples,
            layers: views,
            ..ImageDesc::new(format, extent, usage)
        };
        let kept = part.depth;
        let depth = match kept {
            Some(d) if samples == vk::SampleCountFlags::TYPE_1 => d,
            _ => graph.transient(attachment(DEPTH, vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)),
        };
        let msaa = vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSIENT_ATTACHMENT;
        let multisampled = (samples != vk::SampleCountFlags::TYPE_1).then(|| graph.transient(attachment(color, msaa)));
        let view = self.view.address + u64::from(part.first_view) * VIEW_WORDS as u64 * 4;
        let mut push = Vec::with_capacity(PUSH_SIZE as usize);
        for address in [
            scene.skinned().address,
            scene.attrs().address,
            scene.materials().address,
            self.records.address + u64::from(part.first_draw) * RECORD_WORDS as u64 * 4,
            view,
        ] {
            push.extend(address.to_le_bytes());
        }
        let load = Load::Clear(part.clear);
        let mut pass = match multisampled {
            Some(m) => {
                let pass = Pass::new(part.name).color(m, load).resolve(part.target);
                match kept {
                    Some(d) => pass.resolve_depth(d),
                    None => pass,
                }
            }
            None => Pass::new(part.name).color(part.target, load),
        };
        if let Some((.., image)) = part.shown {
            pass = pass.sampled(image);
        }
        graph.add(
            pass.views(views)
                .depth(depth, Load::Clear([0.0; 4]))
                .buffer(buffers.skinned, Access::VertexRead)
                .buffer(buffers.view, Access::VertexRead)
                .buffer(buffers.view, Access::FragmentRead)
                .buffer(buffers.records, Access::VertexRead)
                .buffer(buffers.commands, Access::IndirectRead)
                .buffer(buffers.materials, Access::VertexRead)
                .buffer(buffers.materials, Access::FragmentRead)
                .record(move |d, cmd| {
                    let viewport = vk::Viewport {
                        x: 0.0,
                        y: 0.0,
                        width: extent.width as f32,
                        height: extent.height as f32,
                        min_depth: 0.0,
                        max_depth: 1.0,
                    };
                    let stages = vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT;
                    let graphics = vk::PipelineBindPoint::GRAPHICS;
                    let stride = (COMMAND_WORDS * 4) as u32;
                    // SAFETY: inside the pass's rendering scope; every handle is alive for the frame and the runs
                    // stay within the commands written above.
                    unsafe {
                        d.cmd_set_viewport(cmd, 0, &[viewport]);
                        d.cmd_set_scissor(cmd, 0, &[part.area]);
                        // Before everything else: blended draws go over it.
                        if let Some((mirror, surface, _)) = &part.shown {
                            mirror.draw(d, cmd, view, surface);
                        }
                        d.cmd_bind_descriptor_sets(cmd, graphics, self.layout, 0, &[scene.textures().set()], &[]);
                        d.cmd_push_constants(cmd, self.layout, stages, 0, &push);
                        d.cmd_bind_index_buffer(cmd, scene.indices().handle, 0, vk::IndexType::UINT32);
                        for run in &part.runs {
                            d.cmd_bind_pipeline(cmd, graphics, part.pipelines[run.key.index()]);
                            d.cmd_set_depth_write_enable(cmd, run.depth);
                            let offset = u64::from(part.first_draw + run.first) * u64::from(stride);
                            d.cmd_draw_indexed_indirect(cmd, self.commands.handle, offset, run.count, stride);
                        }
                    }
                }),
        );
    }

    /// Destroys the pipelines and buffers.
    ///
    /// # Safety
    ///
    /// The GPU no longer uses them.
    pub unsafe fn destroy(self, ctx: &Context) {
        let d = ctx.device();
        // SAFETY: per the contract; null handles are ignored.
        unsafe {
            for p in &self.pipelines {
                d.destroy_pipeline(*p, None);
            }
            d.destroy_pipeline_layout(self.layout, None);
            ctx.destroy_buffer(self.view);
            ctx.destroy_buffer(self.records);
            ctx.destroy_buffer(self.commands);
        }
    }
}

/// The draw record and command buffers for `max_draws` draws.
fn draw_buffers(ctx: &Context, max_draws: u32) -> Result<[Buffer; 2]> {
    use vk::BufferUsageFlags as U;
    let create = |name, words: usize, usage| {
        let size = u64::from(max_draws) * words as u64 * 4;
        ctx.create_buffer(name, size, usage | U::TRANSFER_DST, MemoryLocation::GpuOnly)
    };
    Ok([
        create("draw records", RECORD_WORDS, U::STORAGE_BUFFER)?,
        create("draw commands", COMMAND_WORDS, U::INDIRECT_BUFFER)?,
    ])
}

/// The mask's fragment shader for draws of `k`.
fn mark_fragment(k: &PipelineKey) -> &'static std::ffi::CStr {
    if k.blend { c"mark_blended" } else { c"mark" }
}

/// One pipeline per key, in key index order; with `marks`, those of the mask (`output` then is its image's).
///
/// # Safety
///
/// `layout` and `module` are alive on `d`.
unsafe fn create_pipelines(
    d: &ash::Device,
    layout: vk::PipelineLayout,
    module: vk::ShaderModule,
    output: Output,
    marks: bool,
) -> Result<Vec<vk::Pipeline>> {
    let keys: Vec<PipelineKey> = PipelineKey::all().collect();
    let stages: Vec<[vk::PipelineShaderStageCreateInfo; 2]> = keys
        .iter()
        .map(|k| {
            let (vertex, fragment) = match k.shader {
                Shader::Outline if marks => (c"mark_outline_vertex", mark_fragment(k)),
                _ if marks => (c"mark_vertex", mark_fragment(k)),
                Shader::Pbr => (c"vertex", c"pbr"),
                Shader::Toon => (c"vertex", c"toon"),
                Shader::Unlit => (c"vertex", c"unlit"),
                Shader::Outline => (c"outline_vertex", c"outline"),
            };
            [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(module)
                    .name(vertex),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(module)
                    .name(fragment),
            ]
        })
        .collect();
    let rasters: Vec<_> = keys
        .iter()
        .map(|k| {
            vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                // Outlines are inverted hulls: only the pushed-out back faces show, around the mesh.
                .cull_mode(match (k.shader, k.double_sided) {
                    (Shader::Outline, _) => vk::CullModeFlags::FRONT,
                    (_, true) => vk::CullModeFlags::NONE,
                    (_, false) => vk::CullModeFlags::BACK,
                })
                // glTF fronts are counter-clockwise; the projection's Y flip keeps them so on screen.
                .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                .line_width(1.0)
        })
        .collect();
    let depth = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_compare_op(vk::CompareOp::GREATER_OR_EQUAL);
    let attachments: Vec<[vk::PipelineColorBlendAttachmentState; 1]> = keys
        .iter()
        .map(|k| {
            [vk::PipelineColorBlendAttachmentState::default()
                // An integer target can't blend.
                .blend_enable(k.blend && !marks)
                .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD)
                .color_write_mask(vk::ColorComponentFlags::RGBA)]
        })
        .collect();
    let blends: Vec<_> = attachments
        .iter()
        .map(|a| vk::PipelineColorBlendStateCreateInfo::default().attachments(a))
        .collect();
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
    let assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(output.samples);
    let dynamic_states = [
        vk::DynamicState::VIEWPORT,
        vk::DynamicState::SCISSOR,
        vk::DynamicState::DEPTH_WRITE_ENABLE,
    ];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
    let formats = [output.color];
    let mut renderings: Vec<_> = keys
        .iter()
        .map(|_| {
            vk::PipelineRenderingCreateInfo::default()
                .view_mask(output.view_mask())
                .color_attachment_formats(&formats)
                .depth_attachment_format(DEPTH)
        })
        .collect();
    let infos: Vec<_> = renderings
        .iter_mut()
        .enumerate()
        .map(|(i, rendering)| {
            vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages[i])
                .vertex_input_state(&vertex_input)
                .input_assembly_state(&assembly)
                .viewport_state(&viewport)
                .rasterization_state(&rasters[i])
                .multisample_state(&multisample)
                .depth_stencil_state(&depth)
                .color_blend_state(&blends[i])
                .dynamic_state(&dynamic)
                .layout(layout)
                .push_next(rendering)
        })
        .collect();
    // SAFETY: per the contract; every create info and what it points to is alive for the call.
    match unsafe { d.create_graphics_pipelines(vk::PipelineCache::null(), &infos, None) } {
        Ok(p) => Ok(p),
        Err((p, e)) => {
            for p in p {
                // SAFETY: just created, never used.
                unsafe { d.destroy_pipeline(p, None) };
            }
            Err(e.into())
        }
    }
}
