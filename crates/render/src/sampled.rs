//! An image that one pass draws into and a later one samples, with the descriptor set that shows it to the shader.

use ash::vk;

use crate::graph::{Graph, ImageId, Use};
use crate::memory::Image;
use crate::{Context, Result};

/// A colour image of one layer per view, sampled linearly and clamped at its edges through `set` (binding 0, fragment
/// stage). Between frames it is in [`Use::Sampled`].
pub(crate) struct Sampled {
    image: Image,
    /// An array view of the image, however many layers it has.
    view: vk::ImageView,
    pub(crate) size: vk::Extent2D,
    pub(crate) layers: u32,
    sampler: vk::Sampler,
    pub(crate) set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    pub(crate) set: vk::DescriptorSet,
}

impl Sampled {
    pub(crate) fn new(ctx: &Context, name: &str, format: vk::Format, size: vk::Extent2D, layers: u32) -> Result<Self> {
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(size.into())
            .mip_levels(1)
            .array_layers(layers)
            .samples(vk::SampleCountFlags::TYPE_1)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED);
        let mut s = Sampled {
            image: ctx.create_image(name, &info, vk::ImageAspectFlags::COLOR)?,
            view: vk::ImageView::null(),
            size,
            layers,
            sampler: vk::Sampler::null(),
            set_layout: vk::DescriptorSetLayout::null(),
            pool: vk::DescriptorPool::null(),
            set: vk::DescriptorSet::null(),
        };
        // SAFETY: the image was just made; on failure everything created so far is destroyed.
        match unsafe { s.build(ctx, format) } {
            Ok(()) => Ok(s),
            Err(e) => {
                // SAFETY: nothing is used on the GPU (`one_shot` waited); null handles are ignored.
                unsafe { s.destroy(ctx) };
                Err(e)
            }
        }
    }

    /// Makes all but the image, and puts that into the use the frames expect it in.
    ///
    /// # Safety
    ///
    /// Only the image exists yet.
    unsafe fn build(&mut self, ctx: &Context, format: vk::Format) -> Result<()> {
        let d = ctx.device();
        let range = vk::ImageSubresourceRange {
            layer_count: self.layers,
            ..crate::graph::COLOR
        };
        let kind = vk::DescriptorType::COMBINED_IMAGE_SAMPLER;
        // SAFETY: valid create infos over handles made here; the set is written before any frame uses it.
        unsafe {
            self.view = d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(self.image.handle)
                    .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
                    .format(format)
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
                image_view: self.view,
                image_layout: Use::Sampled.layout(),
            }];
            let write = vk::WriteDescriptorSet::default()
                .dst_set(self.set)
                .descriptor_type(kind)
                .image_info(&images);
            d.update_descriptor_sets(&[write], &[]);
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

    /// A layout of this set and `size` bytes of push constants for both stages.
    ///
    /// # Safety
    ///
    /// `d` is the device it was made on.
    pub(crate) unsafe fn pipeline_layout(&self, d: &ash::Device, size: u32) -> Result<vk::PipelineLayout> {
        let set_layouts = [self.set_layout];
        let push = [vk::PushConstantRange {
            stage_flags: vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
            offset: 0,
            size,
        }];
        let info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push);
        // SAFETY: the set layout lives as long as `self`.
        Ok(unsafe { d.create_pipeline_layout(&info, None)? })
    }

    /// The image in `graph`.
    pub(crate) fn import(&self, graph: &mut Graph) -> ImageId {
        let image = self.image.handle;
        graph.import_layers(image, self.view, self.size, self.layers, Use::Sampled, Use::Sampled)
    }

    /// Destroys it.
    ///
    /// # Safety
    ///
    /// The GPU no longer uses it.
    pub(crate) unsafe fn destroy(self, ctx: &Context) {
        let d = ctx.device();
        // SAFETY: per the contract; null handles are ignored.
        unsafe {
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
            d.destroy_sampler(self.sampler, None);
            d.destroy_image_view(self.view, None);
            ctx.destroy_image(self.image);
        }
    }
}
