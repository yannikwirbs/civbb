//! A planar mirror (design doc §6, ADR 0174): what the views see in it, the image that is drawn into and the surface
//! that shows it in the forward pass.

use ash::vk;
use civbb_core::math::{add, cross, dot, normalize, scale, sub};
use civbb_format::math::{Mat4, Vec3};

use crate::forward::DEPTH;
use crate::graph::{Graph, ImageId, Use};
use crate::memory::{Image, bytes};
use crate::{Context, Forward, Result, View};

const SPIRV: &[u8] = include_bytes!("../shaders/spv/mirror.spv");
/// Push constants: the views' address, the target's texel size, the surface's centre and half axes.
const PUSH_SIZE: u32 = 64;

/// The image's size over the target's, along each axis.
pub const SCALE: f32 = 0.5;

/// A mirror's reflecting rectangle in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// Its middle.
    pub center: Vec3,
    /// From the middle to the right edge, for who looks into it.
    pub right: Vec3,
    /// From the middle to the upper edge, at a right angle to `right`.
    pub up: Vec3,
}

/// What a frame's views see in a mirror ([`Surface::reflect`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Reflection {
    /// The mirror.
    pub surface: Surface,
    /// Per view, the view from the eye's place behind the mirror: an ordinary camera there, so triangles keep their
    /// winding, whose near plane is the mirror. Swapping left and right in its image gives what the mirror shows.
    pub views: Vec<View>,
    /// World to clip space for the part of those views inside the mirror's edges, for each view that sees the mirror:
    /// what is outside all of them is not reflected.
    pub crops: Vec<Mat4>,
    /// The left, right, top and bottom edges in clip space of what any view sees of the mirror in its image.
    pub area: [f32; 4],
}

impl Reflection {
    /// The pixels of [`Reflection::area`] in an image of size `e`, and one more around them for the surface's filter.
    pub(crate) fn pixels(&self, e: vk::Extent2D) -> vk::Rect2D {
        let span = |lo: f32, hi: f32, n: u32| {
            let at = |x: f32| (x + 1.0) / 2.0 * n as f32;
            let first = (at(lo).floor() - 1.0).max(0.0) as u32;
            (first, ((at(hi).ceil() + 1.0) as u32).min(n) - first)
        };
        let [x0, x1, y0, y1] = self.area;
        let ((x, width), (y, height)) = (span(x0, x1, e.width), span(y0, y1, e.height));
        vk::Rect2D {
            offset: vk::Offset2D {
                x: x as i32,
                y: y as i32,
            },
            extent: vk::Extent2D { width, height },
        }
    }
}

/// Row `r` of a column-major matrix: its direction and its offset.
fn row(m: &Mat4, r: usize) -> (Vec3, f32) {
    ([m[r], m[4 + r], m[8 + r]], m[12 + r])
}

fn from_rows(rows: [(Vec3, f32); 4]) -> Mat4 {
    std::array::from_fn(|i| {
        let (d, o) = rows[i % 4];
        if i < 12 { d[i / 4] } else { o }
    })
}

/// `a * s + b * t` of two rows.
fn mix((a, x): (Vec3, f32), s: f32, (b, y): (Vec3, f32), t: f32) -> (Vec3, f32) {
    (add(scale(a, s), scale(b, t)), x * s + y * t)
}

impl Surface {
    /// The unit normal of the side it reflects on and the plane's offset: `dot(n, p) + d` is how far `p` is in front.
    pub fn plane(&self) -> (Vec3, f32) {
        let n = normalize(cross(self.right, self.up));
        (n, -dot(n, self.center))
    }

    /// What `views` see in it, or `None` when each of them is behind it or looks past it.
    pub fn reflect(&self, views: &[View]) -> Option<Reflection> {
        let (n, d) = self.plane();
        let mut out = Reflection {
            surface: *self,
            views: Vec::with_capacity(views.len()),
            crops: Vec::with_capacity(views.len()),
            area: [1.0, -1.0, 1.0, -1.0],
        };
        for v in views {
            let mirrored = v.behind(n, d);
            // The same place in the image from behind, left and right swapped.
            if let Some([l, r, t, b]) = self.area(v).filter(|_| dot(n, v.eye) + d > 0.0) {
                let [x0, x1, y0, y1] = [-r, -l, t, b];
                let m = &mirrored.view_proj;
                let (x, y, z, w) = (row(m, 0), row(m, 1), row(m, 2), row(m, 3));
                let fit = |v, lo: f32, hi: f32| mix(v, 2.0 / (hi - lo), w, -(hi + lo) / (hi - lo));
                out.crops.push(from_rows([fit(x, x0, x1), fit(y, y0, y1), z, w]));
                let a = &mut out.area;
                *a = [a[0].min(x0), a[1].max(x1), a[2].min(y0), a[3].max(y1)];
            }
            out.views.push(mirrored);
        }
        (!out.crops.is_empty()).then_some(out)
    }

    /// The left, right, top and bottom edges of its bounds in `view`'s clip space, within the view; all of the view
    /// when a corner is behind the eye. `None` outside the view.
    fn area(&self, view: &View) -> Option<[f32; 4]> {
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
            let p = add(self.center, add(scale(self.right, x), scale(self.up, y)));
            [0, 1, 3].map(|r| {
                let (d, o) = row(&view.view_proj, r);
                dot(d, p) + o
            })
        });
        let outside = |f: fn(&[f32; 3]) -> f32| corners.iter().all(|c| f(c) <= 0.0);
        if outside(|c| c[2])
            || outside(|c| c[2] + c[0])
            || outside(|c| c[2] - c[0])
            || outside(|c| c[2] + c[1])
            || outside(|c| c[2] - c[1])
        {
            return None;
        }
        if corners.iter().any(|c| c[2] < 1e-3) {
            return Some([-1.0, 1.0, -1.0, 1.0]);
        }
        let bound = |k: usize, f: fn(f32, f32) -> f32, from: f32| {
            corners.iter().map(|c| c[k] / c[2]).fold(from, f).clamp(-1.0, 1.0)
        };
        let [l, r] = [bound(0, f32::min, f32::MAX), bound(0, f32::max, f32::MIN)];
        let [t, b] = [bound(1, f32::min, f32::MAX), bound(1, f32::max, f32::MIN)];
        (l < r && t < b).then_some([l, r, t, b])
    }
}

impl View {
    /// The view from this one's eye mirrored to the other side of the plane `dot(n, p) + d = 0`, as an ordinary camera
    /// there sees it (left and right swapped against a mirror), with the plane as its near plane: what is behind the
    /// plane is clipped. World space stays as it is, so the light does too.
    fn behind(&self, n: Vec3, d: f32) -> View {
        let reflect = |r: (Vec3, f32)| {
            let k = 2.0 * dot(r.0, n);
            (sub(r.0, scale(n, k)), r.1 - k * d)
        };
        let m = &self.view_proj;
        let [x, y, w] = [0, 1, 3].map(|r| reflect(row(m, r)));
        let x = mix(x, -1.0, x, 0.0);
        // How far in front of the plane the view's corners get per metre along the look, at most: depth is 1 on the
        // plane and falls to 0 there, infinitely far away (a hair above, so rounding clips nothing).
        let (yw, wx, xy) = (cross(y.0, w.0), cross(w.0, x.0), cross(x.0, y.0));
        let steepest = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
            .map(|(sx, sy)| dot(n, add(add(scale(yw, sx), scale(wx, sy)), xy)) / dot(x.0, yw))
            .into_iter()
            .fold(1e-6, f32::max);
        let z = mix(w, 1.0, (n, d), -0.9999 / steepest);
        let [l, r, u, b] = self.tangents;
        View {
            view_proj: from_rows([x, y, z, w]),
            eye: sub(self.eye, scale(n, 2.0 * (dot(n, self.eye) + d))),
            tangents: [-r, -l, u, b],
            ..*self
        }
    }
}

/// A mirror's image and the pipeline of its surface, for a target of one size. The views of a [`Reflection`] are drawn
/// into the image and shown on the surface by [`Forward::add`].
pub struct Mirror {
    image: Image,
    /// An array view of the image, however many layers it has.
    layers: vk::ImageView,
    /// The image's size and layers.
    size: vk::Extent2D,
    views: u32,
    /// The size of the target it was made for.
    target: vk::Extent2D,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    sampler: vk::Sampler,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

impl Mirror {
    /// A mirror for frames `forward` draws into a target of `target`'s size: an image of [`SCALE`] times that.
    pub fn new(ctx: &Context, forward: &Forward, target: vk::Extent2D) -> Result<Self> {
        let output = forward.output();
        let [width, height] = [target.width, target.height].map(|n| ((n as f32 * SCALE).ceil() as u32).max(1));
        let size = vk::Extent2D { width, height };
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(output.color)
            .extent(size.into())
            .mip_levels(1)
            .array_layers(output.views)
            .samples(vk::SampleCountFlags::TYPE_1)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED);
        let mut m = Mirror {
            image: ctx.create_image("mirror", &info, vk::ImageAspectFlags::COLOR)?,
            layers: vk::ImageView::null(),
            size,
            views: output.views,
            target,
            set_layout: vk::DescriptorSetLayout::null(),
            pool: vk::DescriptorPool::null(),
            set: vk::DescriptorSet::null(),
            sampler: vk::Sampler::null(),
            layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
        };
        // SAFETY: the image was just made; on failure everything created so far is destroyed.
        match unsafe { m.build(ctx, forward) } {
            Ok(()) => Ok(m),
            Err(e) => {
                // SAFETY: nothing is used on the GPU (`one_shot` waited); null handles are ignored.
                unsafe { m.destroy(ctx) };
                Err(e)
            }
        }
    }

    /// Makes all but the image, and puts that into the use the frames expect it in.
    ///
    /// # Safety
    ///
    /// Only the image exists yet.
    unsafe fn build(&mut self, ctx: &Context, forward: &Forward) -> Result<()> {
        let d = ctx.device();
        let output = forward.output();
        let range = vk::ImageSubresourceRange {
            layer_count: output.views,
            ..crate::graph::COLOR
        };
        let code: Vec<u32> = SPIRV.as_chunks().0.iter().map(|&c| u32::from_le_bytes(c)).collect();
        let kind = vk::DescriptorType::COMBINED_IMAGE_SAMPLER;
        // SAFETY: valid create infos over handles made here; the set is written before any frame uses it.
        unsafe {
            self.layers = d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(self.image.handle)
                    .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
                    .format(output.color)
                    .subresource_range(range),
                None,
            )?;
            self.sampler = d.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                None,
            )?;
            let bindings = [vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(kind)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
            self.set_layout = d.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            let sizes = [vk::DescriptorPoolSize {
                ty: kind,
                descriptor_count: 1,
            }];
            self.pool = d.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(&sizes),
                None,
            )?;
            let set_layouts = [self.set_layout];
            self.set = d.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(self.pool)
                    .set_layouts(&set_layouts),
            )?[0];
            let images = [vk::DescriptorImageInfo {
                sampler: self.sampler,
                image_view: self.layers,
                image_layout: Use::Sampled.layout(),
            }];
            let write = vk::WriteDescriptorSet::default()
                .dst_set(self.set)
                .descriptor_type(kind)
                .image_info(&images);
            d.update_descriptor_sets(&[write], &[]);
            let push = [vk::PushConstantRange {
                stage_flags: vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                offset: 0,
                size: PUSH_SIZE,
            }];
            self.layout = d.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&set_layouts)
                    .push_constant_ranges(&push),
                None,
            )?;
            let module = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let pipeline = create_pipeline(d, self.layout, module, output);
            d.destroy_shader_module(module, None);
            self.pipeline = pipeline?;
        }
        ctx.one_shot(|d, cmd| {
            let barrier = [vk::ImageMemoryBarrier2::default()
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .new_layout(Use::Sampled.layout())
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(self.image.handle)
                .subresource_range(range)];
            // SAFETY: the image is new; nothing else uses it.
            unsafe { d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&barrier)) };
        })
    }

    /// The size of the target it was made for.
    pub fn target(&self) -> vk::Extent2D {
        self.target
    }

    /// Its image in `graph`.
    pub(crate) fn import(&self, graph: &mut Graph) -> ImageId {
        let (image, view, layers) = (self.image.handle, self.layers, self.views);
        graph.import_layers(image, view, self.size, layers, Use::Sampled, Use::Sampled)
    }

    /// Draws `surface` into the views at address `views`, the image on it.
    ///
    /// # Safety
    ///
    /// `cmd` records a forward pass on `d` with viewport and scissor set and the image in [`Use::Sampled`].
    pub(crate) unsafe fn draw(
        &self,
        d: &ash::Device,
        cmd: vk::CommandBuffer,
        views: vk::DeviceAddress,
        surface: &Surface,
    ) {
        let mut push = views.to_le_bytes().to_vec();
        let texel = [self.target.width, self.target.height].map(|n| 1.0 / n as f32);
        let axes = [surface.center, surface.right, surface.up].map(|[x, y, z]| [x, y, z, 0.0]);
        let words: Vec<u32> = (texel.iter().chain(axes.iter().flatten()))
            .map(|f| f.to_bits())
            .collect();
        push.extend(bytes(&words));
        let stages = vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT;
        let graphics = vk::PipelineBindPoint::GRAPHICS;
        // SAFETY: per the contract; the handles live as long as `self`.
        unsafe {
            d.cmd_bind_pipeline(cmd, graphics, self.pipeline);
            d.cmd_bind_descriptor_sets(cmd, graphics, self.layout, 0, &[self.set], &[]);
            d.cmd_push_constants(cmd, self.layout, stages, 0, &push);
            d.cmd_draw(cmd, 6, 1, 0, 0);
        }
    }

    /// Destroys it.
    ///
    /// # Safety
    ///
    /// The GPU no longer uses it.
    pub unsafe fn destroy(self, ctx: &Context) {
        let d = ctx.device();
        // SAFETY: per the contract; null handles are ignored.
        unsafe {
            d.destroy_pipeline(self.pipeline, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
            d.destroy_sampler(self.sampler, None);
            d.destroy_image_view(self.layers, None);
            ctx.destroy_image(self.image);
        }
    }
}

/// The surface's pipeline: opaque, tested against and written to the depth, seen from the front only.
///
/// # Safety
///
/// `layout` and `module` are alive on `d`.
unsafe fn create_pipeline(
    d: &ash::Device,
    layout: vk::PipelineLayout,
    module: vk::ShaderModule,
    output: crate::Output,
) -> Result<vk::Pipeline> {
    let stages = [
        (vk::ShaderStageFlags::VERTEX, c"vertex"),
        (vk::ShaderStageFlags::FRAGMENT, c"fragment"),
    ]
    .map(|(stage, name)| {
        vk::PipelineShaderStageCreateInfo::default()
            .stage(stage)
            .module(module)
            .name(name)
    });
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::BACK)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let depth = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_write_enable(true)
        .depth_compare_op(vk::CompareOp::GREATER_OR_EQUAL);
    let attachments =
        [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA)];
    let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
    let assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(output.samples);
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
    let formats = [output.color];
    let mut rendering = vk::PipelineRenderingCreateInfo::default()
        .view_mask(output.view_mask())
        .color_attachment_formats(&formats)
        .depth_attachment_format(DEPTH);
    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_input)
        .input_assembly_state(&assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
        .depth_stencil_state(&depth)
        .color_blend_state(&blend)
        .dynamic_state(&dynamic)
        .layout(layout)
        .push_next(&mut rendering);
    // SAFETY: per the contract; every create info and what it points to is alive for the call.
    match unsafe { d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None) } {
        Ok(p) => Ok(p[0]),
        // One pipeline was asked for: a failure made none.
        Err((_, e)) => Err(e.into()),
    }
}
