//! A window beside a headset (ADR 0320): shows what was drawn for one eye, whenever the window has room for a frame, and never
//! waits for it.

use ash::vk;

use crate::graph::COLOR;
use crate::swapchain::{Swapchain, area};
use crate::{Context, External, Result};

/// Frames the window may be behind before one is left out.
const FRAMES: usize = 2;

struct Frame {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    acquired: vk::Semaphore,
    done: vk::Fence,
}

/// Shows pictures in the window that a [`Context`] was made with.
#[derive(Default)]
pub struct Monitor {
    frames: Vec<Frame>,
    swapchain: Option<Swapchain>,
    stale: bool,
    current: usize,
}

/// The part of a picture of `size` that fills a window of `into`, from its middle: its corners.
fn part(size: vk::Extent2D, into: vk::Extent2D) -> [vk::Offset3D; 2] {
    let [w, h, to_w, to_h] = [size.width, size.height, into.width, into.height].map(i64::from);
    // As wide as it is, or as high.
    let (part_w, part_h) = match w * to_h <= h * to_w {
        true => (w, (w * to_h / to_w).max(1)),
        false => ((h * to_w / to_h).max(1), h),
    };
    let corner = |x: i64, y: i64, z| vk::Offset3D {
        x: x as i32,
        y: y as i32,
        z,
    };
    let (x, y) = ((w - part_w) / 2, (h - part_h) / 2);
    [corner(x, y, 0), corner(x + part_w, y + part_h, 1)]
}

/// A change of `image`'s layout from the first use to the second.
fn change(
    image: vk::Image,
    [old, new]: [vk::ImageLayout; 2],
    [from, to]: [(vk::PipelineStageFlags2, vk::AccessFlags2); 2],
) -> vk::ImageMemoryBarrier2<'static> {
    vk::ImageMemoryBarrier2::default()
        .image(image)
        .old_layout(old)
        .new_layout(new)
        .src_stage_mask(from.0)
        .src_access_mask(from.1)
        .dst_stage_mask(to.0)
        .dst_access_mask(to.1)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .subresource_range(COLOR)
}

impl Monitor {
    /// Shows the first layer of `picture`, `size` large, just drawn and left as a colour attachment, as it is afterwards again;
    /// cut to the window's shape. False when the window has no room yet or no area, and nothing was done.
    ///
    /// # Safety
    ///
    /// It is always the same `ctx`, whose queue nobody else uses meanwhile; `picture` can be copied from and is the caller's
    /// until this returns.
    pub unsafe fn show(&mut self, ctx: &Context, picture: External, size: vk::Extent2D) -> Result<bool> {
        let device = ctx.device();
        if self.frames.is_empty() {
            self.make(ctx)?;
        }
        let frame = &self.frames[self.current];
        // SAFETY: handles of this context; the fence says that the frame's commands and semaphore are free again. Swapchain and
        // semaphores are only destroyed once the device is idle, and the picture's use is the contract's.
        unsafe {
            if !device.get_fence_status(frame.done)? {
                return Ok(false);
            }
            if self.stale || self.swapchain.is_none() {
                if area(ctx, vk::Extent2D::default())?.is_none() {
                    return Ok(false);
                }
                device.device_wait_idle()?;
                let old = (self.swapchain.as_ref()).map_or(vk::SwapchainKHR::null(), |s| s.handle);
                let Some(new) = Swapchain::new(ctx, vk::Extent2D::default(), old)? else {
                    return Ok(false);
                };
                if let Some(mut old) = self.swapchain.replace(new) {
                    old.destroy(device);
                }
                self.stale = false;
            }
            let sc = self.swapchain.as_ref().expect("made above");
            let index = match (sc.loader).acquire_next_image(sc.handle, 0, frame.acquired, vk::Fence::null()) {
                Ok((index, suboptimal)) => {
                    self.stale |= suboptimal;
                    index as usize
                }
                Err(vk::Result::NOT_READY | vk::Result::TIMEOUT) => return Ok(false),
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    self.stale = true;
                    return Ok(false);
                }
                Err(e) => return Err(e.into()),
            };
            device.reset_command_pool(frame.pool, vk::CommandPoolResetFlags::empty())?;
            let once = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            device.begin_command_buffer(frame.cmd, &once)?;
            use vk::{AccessFlags2 as Access, ImageLayout as Layout, PipelineStageFlags2 as Stage};
            let drawn = (
                Stage::COLOR_ATTACHMENT_OUTPUT,
                Access::COLOR_ATTACHMENT_WRITE | Access::COLOR_ATTACHMENT_READ,
            );
            let (read, written) = (
                (Stage::BLIT, Access::TRANSFER_READ),
                (Stage::BLIT, Access::TRANSFER_WRITE),
            );
            let (attachment, source, target) = (
                Layout::COLOR_ATTACHMENT_OPTIMAL,
                Layout::TRANSFER_SRC_OPTIMAL,
                Layout::TRANSFER_DST_OPTIMAL,
            );
            let window = sc.images[index];
            let before = [
                change(picture.image, [attachment, source], [drawn, read]),
                // From the stage that waits for the image to be free.
                change(
                    window,
                    [Layout::UNDEFINED, target],
                    [(Stage::BLIT, Access::NONE), written],
                ),
            ];
            let after = [
                change(picture.image, [source, attachment], [read, drawn]),
                change(
                    window,
                    [target, Layout::PRESENT_SRC_KHR],
                    [written, (Stage::NONE, Access::NONE)],
                ),
            ];
            device.cmd_pipeline_barrier2(frame.cmd, &vk::DependencyInfo::default().image_memory_barriers(&before));
            let layer = vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .layer_count(1);
            let whole = [
                vk::Offset3D::default(),
                vk::Offset3D {
                    x: sc.extent.width as i32,
                    y: sc.extent.height as i32,
                    z: 1,
                },
            ];
            let blit = [vk::ImageBlit::default()
                .src_subresource(layer)
                .src_offsets(part(size, sc.extent))
                .dst_subresource(layer)
                .dst_offsets(whole)];
            device.cmd_blit_image(
                frame.cmd,
                picture.image,
                source,
                window,
                target,
                &blit,
                vk::Filter::LINEAR,
            );
            device.cmd_pipeline_barrier2(frame.cmd, &vk::DependencyInfo::default().image_memory_barriers(&after));
            device.end_command_buffer(frame.cmd)?;
            let waits = [vk::SemaphoreSubmitInfo::default()
                .semaphore(frame.acquired)
                .stage_mask(Stage::BLIT)];
            let signals = [vk::SemaphoreSubmitInfo::default()
                .semaphore(sc.rendered[index])
                .stage_mask(Stage::ALL_COMMANDS)];
            let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(frame.cmd)];
            let submit = vk::SubmitInfo2::default()
                .command_buffer_infos(&cmds)
                .wait_semaphore_infos(&waits)
                .signal_semaphore_infos(&signals);
            device.reset_fences(&[frame.done])?;
            device.queue_submit2(ctx.queue(), &[submit], frame.done)?;
            let (wait, swapchains, indices) = ([sc.rendered[index]], [sc.handle], [index as u32]);
            let present = vk::PresentInfoKHR::default()
                .wait_semaphores(&wait)
                .swapchains(&swapchains)
                .image_indices(&indices);
            match sc.loader.queue_present(ctx.queue(), &present) {
                Ok(suboptimal) => self.stale |= suboptimal,
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => self.stale = true,
                Err(e) => return Err(e.into()),
            }
        }
        self.current = (self.current + 1) % FRAMES;
        Ok(true)
    }

    fn make(&mut self, ctx: &Context) -> Result<()> {
        let device = ctx.device();
        // SAFETY: valid create infos on the context's device; what exists when one fails is kept for `destroy`.
        unsafe {
            for _ in 0..FRAMES {
                let pool = vk::CommandPoolCreateInfo::default()
                    .queue_family_index(ctx.queue_family())
                    .flags(vk::CommandPoolCreateFlags::TRANSIENT);
                self.frames.push(Frame {
                    pool: device.create_command_pool(&pool, None)?,
                    cmd: vk::CommandBuffer::null(),
                    acquired: vk::Semaphore::null(),
                    done: vk::Fence::null(),
                });
                let frame = self.frames.last_mut().expect("just pushed");
                let one = vk::CommandBufferAllocateInfo::default()
                    .command_pool(frame.pool)
                    .command_buffer_count(1);
                frame.cmd = device.allocate_command_buffers(&one)?[0];
                frame.acquired = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
                let done = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
                frame.done = device.create_fence(&done, None)?;
            }
        }
        Ok(())
    }

    /// Destroys all it made; it can be used again.
    ///
    /// # Safety
    ///
    /// `ctx` is the one of [`Monitor::show`], and its GPU is idle.
    pub unsafe fn destroy(&mut self, ctx: &Context) {
        let device = ctx.device();
        // SAFETY: per the contract nothing is in use; each handle is destroyed once, null ones are ignored.
        unsafe {
            if let Some(mut sc) = self.swapchain.take() {
                sc.destroy(device);
            }
            for f in self.frames.drain(..) {
                device.destroy_fence(f.done, None);
                device.destroy_semaphore(f.acquired, None);
                device.destroy_command_pool(f.pool, None);
            }
        }
        self.current = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_of_the_picture_fills_the_window() {
        let corners = |size: [u32; 2], into: [u32; 2]| {
            let extent = |[width, height]: [u32; 2]| vk::Extent2D { width, height };
            part(extent(size), extent(into)).map(|o| [o.x, o.y])
        };
        assert_eq!(corners([2000, 2000], [1000, 500]), [[0, 500], [2000, 1500]]);
        assert_eq!(corners([2000, 1000], [500, 500]), [[500, 0], [1500, 1000]]);
        assert_eq!(corners([300, 200], [600, 400]), [[0, 0], [300, 200]]);
        assert_eq!(corners([300, 200], [6000, 1]), [[0, 99], [300, 100]]);
    }
}
