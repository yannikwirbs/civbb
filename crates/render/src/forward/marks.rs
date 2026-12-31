//! The object mask (ADR 0314): a frame's draws once more into an image of numbers, each pixel that of its draw plus
//! one, 0 where there is none.

use ash::vk;

use super::{Batches, Forward, Output, Part, SPIRV, Sent, create_pipelines};
use crate::graph::{Graph, Use};
use crate::memory::Image;
use crate::scene::Scene;
use crate::{Context, Result};

/// The image's format.
const FORMAT: vk::Format = vk::Format::R32_UINT;

/// The image of the numbers, for targets of one size, and the pipelines that draw into it.
pub struct Marks {
    image: Image,
    /// One per pipeline key, as [`Forward`]'s.
    pipelines: Vec<vk::Pipeline>,
    size: vk::Extent2D,
}

impl Marks {
    /// For frames of `forward`'s draws, `size` large.
    pub fn new(ctx: &Context, forward: &Forward, size: vk::Extent2D) -> Result<Self> {
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(FORMAT)
            .extent(size.into())
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC);
        let mut marks = Marks {
            image: ctx.create_image("marks", &info, vk::ImageAspectFlags::COLOR)?,
            pipelines: Vec::new(),
            size,
        };
        let code: Vec<u32> = SPIRV.as_chunks().0.iter().map(|&c| u32::from_le_bytes(c)).collect();
        let d = ctx.device();
        // SAFETY: valid create infos over handles of `d`; the module goes once the pipelines are made.
        let pipelines = unsafe {
            (|| -> Result<Vec<vk::Pipeline>> {
                let module = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
                let made = create_pipelines(d, forward.layout, module, Output::single(FORMAT), true);
                d.destroy_shader_module(module, None);
                made
            })()
        };
        match pipelines {
            Ok(p) => {
                marks.pipelines = p;
                Ok(marks)
            }
            Err(e) => {
                // SAFETY: nothing of it was used on the GPU.
                unsafe { marks.destroy(ctx) };
                Err(e)
            }
        }
    }

    /// The size it was made for.
    pub fn size(&self) -> vk::Extent2D {
        self.size
    }

    /// The numbers of the last [`Forward::mark`] submitted, rows from the top.
    pub fn read(&self, ctx: &Context) -> Result<Vec<u32>> {
        let bytes = ctx.read_image(self.image.handle, self.size.width, self.size.height, 1)?;
        Ok(bytes.as_chunks().0.iter().map(|&c| u32::from_le_bytes(c)).collect())
    }

    /// # Safety
    ///
    /// The GPU no longer uses it.
    pub unsafe fn destroy(self, ctx: &Context) {
        // SAFETY: per the contract.
        unsafe {
            for &p in &self.pipelines {
                ctx.device().destroy_pipeline(p, None);
            }
            ctx.destroy_image(self.image);
        }
    }
}

impl Forward {
    /// Adds the pass that draws `batches`, those [`Forward::add`] has just added to `graph` and returned `sent` for,
    /// once more as numbers into `marks`: what the colour passes discard is not marked, and of blended draws only what
    /// has an alpha of at least a half.
    ///
    /// # Panics
    ///
    /// With more than one view.
    pub fn mark<'a>(
        &'a self,
        graph: &mut Graph<'a>,
        scene: &'a Scene,
        sent: &Sent,
        batches: &Batches,
        marks: &'a Marks,
    ) {
        assert!(self.output.views == 1, "a mask is of one view");
        let target = graph.import(
            marks.image.handle,
            marks.image.view,
            marks.size,
            Use::Undefined,
            Use::TransferSrc,
        );
        let part = Part {
            name: "mark",
            target,
            depth: None,
            first_view: 0,
            first_draw: 0,
            runs: batches.runs.clone(),
            area: vk::Rect2D {
                offset: vk::Offset2D::default(),
                extent: marks.size,
            },
            // Zeros are 0 in an integer image too.
            clear: [0.0; 4],
            shown: None,
            output: Output::single(FORMAT),
            pipelines: &marks.pipelines,
        };
        self.pass(graph, scene, sent, part);
    }
}
