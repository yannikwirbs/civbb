//! The view effects (ADR 0253): a [`Look`], and the full-screen pass that applies it to the scene's image on its way
//! into the target. What is drawn into the target afterwards stays as it is.

use ash::vk;

use crate::graph::{Graph, ImageId, Load, Pass};
use crate::memory::bytes;
use crate::sampled::Sampled;
use crate::{Context, Output, Result};

const SPIRV: &[u8] = include_bytes!("../shaders/spv/effects.spv");
/// Push constants: the tangents of two views and the look.
const PUSH_SIZE: u32 = 64;

/// The largest [`Look::wobble`].
pub const MAX_WOBBLE: f32 = 0.2;
/// The largest [`Look::blur`].
pub const MAX_BLUR: f32 = 0.2;
/// The largest [`Look::blocks`].
pub const MAX_BLOCKS: f32 = 0.25;
/// Smaller blocks than this are none.
pub const MIN_BLOCKS: f32 = 1e-4;
/// The most [`Look::waves`].
pub const MAX_WAVES: f32 = 20.0;

/// How the view is changed. Sizes are tangents of angles off the eye's axis. The default changes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// Turns about the grey axis, 0 to 1: a third takes red to green.
    pub hue: f32,
    /// 0 as it is, 1 without colour.
    pub grey: f32,
    /// The largest shift, in tangents.
    pub wobble: f32,
    /// Waves per unit of tangent.
    pub waves: f32,
    /// Where the waves are, in turns; the caller moves it.
    pub phase: f32,
    /// The disc's radius, in tangents.
    pub blur: f32,
    /// A block's side, in tangents.
    pub blocks: f32,
    /// 0 to 1, how dark the rim is.
    pub edges: f32,
}

impl Look {
    /// It with every number in its range, those that are not finite as 0. The only limit the pass has: how strong or
    /// how fast an effect may be is the caller's to say.
    fn sane(&self) -> Look {
        let finite = |x: f32| if x.is_finite() { x } else { 0.0 };
        let within = |x, max| finite(x).clamp(0.0, max);
        let turn = |x| finite(x).rem_euclid(1.0);
        let blocks = within(self.blocks, MAX_BLOCKS);
        Look {
            hue: turn(self.hue),
            grey: within(self.grey, 1.0),
            wobble: within(self.wobble, MAX_WOBBLE),
            waves: within(self.waves, MAX_WAVES),
            phase: turn(self.phase),
            blur: within(self.blur, MAX_BLUR),
            blocks: if blocks < MIN_BLOCKS { 0.0 } else { blocks },
            edges: within(self.edges, 1.0),
        }
    }

    /// Whether nothing of it is visible.
    pub fn is_none(&self) -> bool {
        let l = self.sane();
        [l.hue, l.grey, l.wobble, l.blur, l.blocks, l.edges] == [0.0; 6]
    }
}

/// The pass for targets of one size: the image the scene is drawn into instead of the target, and the pipeline that
/// shows it there through a [`Look`].
pub struct LookPass {
    image: Sampled,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

impl LookPass {
    /// For targets of `output`'s format and layers, `size` large.
    pub fn new(ctx: &Context, output: Output, size: vk::Extent2D) -> Result<Self> {
        let mut p = LookPass {
            image: Sampled::new(ctx, "effects", output.color, size, output.views)?,
            layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
        };
        let code: Vec<u32> = SPIRV.as_chunks().0.iter().map(|&c| u32::from_le_bytes(c)).collect();
        let d = ctx.device();
        let build = |p: &mut LookPass| -> Result<()> {
            // SAFETY: valid create infos over handles of `d`; the module goes once the pipeline is made.
            unsafe {
                p.layout = p.image.pipeline_layout(d, PUSH_SIZE)?;
                let module = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
                let pipeline = create_pipeline(d, p.layout, module, output);
                d.destroy_shader_module(module, None);
                p.pipeline = pipeline?;
            }
            Ok(())
        };
        match build(&mut p) {
            Ok(()) => Ok(p),
            Err(e) => {
                // SAFETY: nothing of it was used on the GPU; null handles are ignored.
                unsafe { p.destroy(ctx) };
                Err(e)
            }
        }
    }

    /// The size of the targets it was made for.
    pub fn target(&self) -> vk::Extent2D {
        self.image.size
    }

    /// Its image in `graph`: what is to be shown is drawn into it, before [`LookPass::add`].
    pub fn import(&self, graph: &mut Graph) -> ImageId {
        self.image.import(graph)
    }

    /// Adds the pass that overwrites `target` with `image` (from [`LookPass::import`]) seen through `look`. `tangents`
    /// are those of each view ([`crate::View`]'s), one or two.
    pub fn add<'a>(
        &'a self,
        graph: &mut Graph<'a>,
        image: ImageId,
        target: ImageId,
        look: &Look,
        tangents: &[[f32; 4]],
    ) {
        let l = look.sane();
        let both = [tangents[0], tangents[tangents.len() - 1]];
        let words: Vec<u32> = (both.into_iter().flatten())
            .chain([l.hue, l.grey, l.wobble, l.waves, l.phase, l.blur, l.blocks, l.edges])
            .map(f32::to_bits)
            .collect();
        let push = bytes(&words);
        let extent = graph.extent(target);
        graph.add(
            Pass::new("effects")
                .views(self.image.layers)
                .color(target, Load::DontCare)
                .sampled(image)
                .record(move |d, cmd| {
                    let viewport = vk::Viewport {
                        x: 0.0,
                        y: 0.0,
                        width: extent.width as f32,
                        height: extent.height as f32,
                        min_depth: 0.0,
                        max_depth: 1.0,
                    };
                    let scissor = vk::Rect2D {
                        offset: vk::Offset2D::default(),
                        extent,
                    };
                    let stages = vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT;
                    let graphics = vk::PipelineBindPoint::GRAPHICS;
                    // SAFETY: inside the pass's rendering scope; every handle is alive for the frame.
                    unsafe {
                        d.cmd_set_viewport(cmd, 0, &[viewport]);
                        d.cmd_set_scissor(cmd, 0, &[scissor]);
                        d.cmd_bind_pipeline(cmd, graphics, self.pipeline);
                        d.cmd_bind_descriptor_sets(cmd, graphics, self.layout, 0, &[self.image.set], &[]);
                        d.cmd_push_constants(cmd, self.layout, stages, 0, &push);
                        d.cmd_draw(cmd, 3, 1, 0, 0);
                    }
                }),
        );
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
            self.image.destroy(ctx);
        }
    }
}

/// The pipeline of the full-screen triangle: no depth, no culling, no blending, single-sampled.
///
/// # Safety
///
/// `layout` and `module` are alive on `d`.
unsafe fn create_pipeline(
    d: &ash::Device,
    layout: vk::PipelineLayout,
    module: vk::ShaderModule,
    output: Output,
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
        .cull_mode(vk::CullModeFlags::NONE)
        .line_width(1.0);
    let attachments =
        [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA)];
    let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
    let assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let multisample =
        vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
    let formats = [output.color];
    let mut rendering = vk::PipelineRenderingCreateInfo::default()
        .view_mask(output.view_mask())
        .color_attachment_formats(&formats);
    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_input)
        .input_assembly_state(&assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_numbers_are_made_sane() {
        let all = |x| Look {
            hue: x,
            grey: x,
            wobble: x,
            waves: x,
            phase: x,
            blur: x,
            blocks: x,
            edges: x,
        };
        for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.0] {
            assert!(all(x).sane() == all(0.0), "{x}");
            assert!(all(x).is_none(), "{x}");
        }
        let big = all(1e30).sane();
        assert_eq!(
            (big.wobble, big.blur, big.blocks, big.waves),
            (MAX_WOBBLE, MAX_BLUR, MAX_BLOCKS, MAX_WAVES)
        );
        assert_eq!((big.grey, big.edges, big.hue, big.phase), (1.0, 1.0, 0.0, 0.0));
        assert!(all(-3.0).is_none());
        assert_eq!(
            Look {
                hue: -0.25,
                ..Look::default()
            }
            .sane()
            .hue,
            0.75
        );
        let unseen = Look {
            waves: 5.0,
            phase: 0.5,
            blocks: 1e-30,
            ..Look::default()
        };
        assert!(unseen.is_none());
        assert!(!Look { grey: 0.1, ..unseen }.is_none());
    }
}
