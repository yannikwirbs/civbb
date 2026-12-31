//! The window's swapchain: format and size choice, its images and views, and one "rendered" semaphore per image.

use ash::{khr, vk};

use crate::graph::COLOR;
use crate::{Context, Result};

/// Picks the surface format: 8-bit BGRA or RGBA sRGB if offered, else the first.
pub fn choose_format(formats: &[vk::SurfaceFormatKHR]) -> vk::SurfaceFormatKHR {
    formats
        .iter()
        .copied()
        .find(|f| {
            matches!(f.format, vk::Format::B8G8R8A8_SRGB | vk::Format::R8G8B8A8_SRGB)
                && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
        })
        .or(formats.first().copied())
        .unwrap_or_default()
}

/// The size a swapchain has now: the surface's, or about `wanted` where it leaves the choice. `None` while it has no
/// area, as a window minimised a moment ago, for which none can be made.
fn size(caps: &vk::SurfaceCapabilitiesKHR, wanted: vk::Extent2D) -> Option<vk::Extent2D> {
    let (own, min, max) = (caps.current_extent, caps.min_image_extent, caps.max_image_extent);
    let size = if own.width != u32::MAX {
        own
    } else {
        vk::Extent2D {
            width: wanted.width.clamp(min.width, max.width),
            height: wanted.height.clamp(min.height, max.height),
        }
    };
    (size.width > 0 && size.height > 0).then_some(size)
}

/// The size a swapchain for the context's window would have now, as [`size`].
pub(crate) fn area(ctx: &Context, wanted: vk::Extent2D) -> Result<Option<vk::Extent2D>> {
    let (surface_fn, surface) = ctx.surface().expect("the context has a surface");
    // SAFETY: plain query on handles from the context.
    let caps = unsafe { surface_fn.get_physical_device_surface_capabilities(ctx.physical(), surface)? };
    Ok(size(&caps, wanted))
}

pub(crate) struct Swapchain {
    pub(crate) loader: khr::swapchain::Device,
    pub(crate) handle: vk::SwapchainKHR,
    pub(crate) extent: vk::Extent2D,
    pub(crate) images: Vec<vk::Image>,
    pub(crate) views: Vec<vk::ImageView>,
    /// Signalled when rendering to the image is done, waited on by its present. Per image, not per frame: a
    /// present holds its semaphore until the image is acquired again.
    pub(crate) rendered: Vec<vk::Semaphore>,
}

impl Swapchain {
    /// Creates a swapchain of about `extent` (the surface decides), replacing `old` if not null; `None` while the
    /// surface has no area.
    ///
    /// # Safety
    ///
    /// `ctx` has a surface; `old` is null or a swapchain of it no longer in use.
    pub(crate) unsafe fn new(ctx: &Context, extent: vk::Extent2D, old: vk::SwapchainKHR) -> Result<Option<Self>> {
        let (surface_fn, surface) = ctx.surface().expect("renderer contexts have a surface");
        // SAFETY: handles from `ctx`; create infos are alive for each call.
        unsafe {
            let caps = surface_fn.get_physical_device_surface_capabilities(ctx.physical(), surface)?;
            let Some(extent) = size(&caps, extent) else {
                return Ok(None);
            };
            let format = choose_format(&surface_fn.get_physical_device_surface_formats(ctx.physical(), surface)?);
            let mut count = caps.min_image_count + 1;
            if caps.max_image_count > 0 {
                count = count.min(caps.max_image_count);
            }
            let info = vk::SwapchainCreateInfoKHR::default()
                .surface(surface)
                .min_image_count(count)
                .image_format(format.format)
                .image_color_space(format.color_space)
                .image_extent(extent)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_DST)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(caps.current_transform)
                .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                // Always available; vsync (ADR 0021).
                .present_mode(vk::PresentModeKHR::FIFO)
                .clipped(true)
                .old_swapchain(old);
            let loader = khr::swapchain::Device::new(ctx.instance(), ctx.device());
            let handle = loader.create_swapchain(&info, None)?;
            let mut sc = Swapchain {
                loader,
                handle,
                extent,
                images: vec![],
                views: vec![],
                rendered: vec![],
            };
            // On failure below, `destroy` cleans up what exists so far.
            let result = (|| -> Result<()> {
                sc.images = sc.loader.get_swapchain_images(handle)?;
                for &image in &sc.images {
                    let view = vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(format.format)
                        .subresource_range(COLOR);
                    sc.views.push(ctx.device().create_image_view(&view, None)?);
                    sc.rendered.push(
                        ctx.device()
                            .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?,
                    );
                }
                Ok(())
            })();
            match result {
                Ok(()) => Ok(Some(sc)),
                Err(e) => {
                    sc.destroy(ctx.device());
                    Err(e)
                }
            }
        }
    }

    /// # Safety
    ///
    /// The device is idle with respect to this swapchain.
    pub(crate) unsafe fn destroy(&mut self, device: &ash::Device) {
        // SAFETY: per the contract; each handle is destroyed once and the lists are emptied.
        unsafe {
            for s in self.rendered.drain(..) {
                device.destroy_semaphore(s, None);
            }
            for v in self.views.drain(..) {
                device.destroy_image_view(v, None);
            }
            self.loader.destroy_swapchain(self.handle, None);
        }
        self.handle = vk::SwapchainKHR::null();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_surface_without_area_gets_no_swapchain() {
        let extent = |width, height| vk::Extent2D { width, height };
        let caps = |own| vk::SurfaceCapabilitiesKHR {
            current_extent: own,
            min_image_extent: extent(1, 1),
            max_image_extent: extent(100, 100),
            ..Default::default()
        };
        let wanted = extent(640, 50);
        assert_eq!(size(&caps(extent(0, 0)), wanted), None);
        assert_eq!(size(&caps(extent(30, 20)), wanted), Some(extent(30, 20)));
        let free = extent(u32::MAX, u32::MAX);
        assert_eq!(size(&caps(free), wanted), Some(extent(100, 50)));
    }
}
