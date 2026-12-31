//! The OpenXR session on a Vulkan device (ADR 0122), split for two threads (ADR 0123): [`Session`] handles the
//! runtime's events and waits for each frame (the simulation thread), [`Frames`] begins, draws into and ends them
//! (the render thread). Stage or local space; one colour swapchain with a layer per eye, and one of depth where
//! the runtime takes it (ADR 0134); the controller actions (ADR 0124).

use crate::input::{Input, Poses, Pulse};
use crate::xr::sys::platform::{VkDevice, VkFormat, VkImage, VkInstance, VkPhysicalDevice};
use crate::{Error, Result, VIEWS, Xr, xr};

/// The depth swapchain's format: `VK_FORMAT_D32_SFLOAT`.
pub const DEPTH_FORMAT: VkFormat = 126;

/// What the frame loop should do after [`Session::poll`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The session runs: wait for frames and hand each one to [`Frames`].
    Running,
    /// Not begun yet, or stopped: poll again later, no frames.
    Idle,
    /// The runtime stops the session: finish the frames handed over, then [`Session::end`].
    Stopping,
    /// The session is over or the runtime is going away: tear down.
    Exit,
}

/// The session's events and frame pacing, for the thread that simulates frames.
pub struct Session {
    // The actions and their spaces go before the session.
    input: Input,
    waiter: xr::FrameWaiter,
    session: xr::Session<xr::Vulkan>,
    instance: xr::Instance,
    events: xr::EventDataBuffer,
    running: bool,
    /// The last state the runtime reported.
    pub state: xr::SessionState,
}

/// The session's frames and swapchain, for the thread that renders them.
pub struct Frames {
    // The swapchain and the space go before the session (the `openxr` handles keep it alive until then).
    chain: xr::Swapchain<xr::Vulkan>,
    space: xr::Space,
    stream: xr::FrameStream<xr::Vulkan>,
    session: xr::Session<xr::Vulkan>,
    blend: xr::EnvironmentBlendMode,
    /// The depth swapchain and the near plane its depth is relative to.
    depth: Option<(xr::Swapchain<xr::Vulkan>, f32)>,
    /// The swapchain's `VkImage`s, two array layers each (left eye, right eye).
    pub images: Vec<VkImage>,
    /// The depth swapchain's `VkImage`s ([`DEPTH_FORMAT`], two layers each); none without depth.
    pub depth_images: Vec<VkImage>,
    /// Their `VkFormat`.
    pub format: VkFormat,
    /// Each eye's image size in pixels.
    pub size: [u32; 2],
}

impl Session {
    /// Creates the session on `device` (its queue 0 of `queue_family`), a stage space (local without one) and a
    /// colour swapchain of two layers in the first of `formats` the runtime offers; with `near`, a depth swapchain
    /// next to it where the runtime has XR_KHR_composition_layer_depth and [`DEPTH_FORMAT`] (reverse Z, infinite
    /// far plane: depth `near / distance`); attaches the controller actions.
    ///
    /// # Safety
    ///
    /// The handles are valid, `instance` and `device` were created through `xr` on `physical`, and the queue is
    /// used only by the thread that owns the [`Frames`] (the runtime submits on it in [`Frames::release`] and
    /// [`Frames::end`]). Both halves are dropped before the device.
    pub unsafe fn new(
        xr: &Xr,
        instance: VkInstance,
        physical: VkPhysicalDevice,
        device: VkDevice,
        queue_family: u32,
        formats: &[VkFormat],
        near: Option<f32>,
    ) -> Result<(Self, Frames)> {
        let info = xr::vulkan::SessionCreateInfo {
            instance,
            physical_device: physical,
            device,
            queue_family_index: queue_family,
            queue_index: 0,
        };
        // SAFETY: per this function's contract.
        let (session, waiter, stream) = unsafe { xr.instance.create_session::<xr::Vulkan>(xr.system, &info) }?;
        let kind = if session
            .enumerate_reference_spaces()?
            .contains(&xr::ReferenceSpaceType::STAGE)
        {
            xr::ReferenceSpaceType::STAGE
        } else {
            xr::ReferenceSpaceType::LOCAL
        };
        let space = session.create_reference_space(kind, xr::Posef::IDENTITY)?;
        let input = Input::new(
            &xr.instance,
            &session,
            xr.trackers,
            xr.hands,
            session.create_reference_space(kind, xr::Posef::IDENTITY)?,
        )?;
        let offered = session.enumerate_swapchain_formats()?;
        let format = (formats.iter().copied())
            .find(|f| offered.contains(f))
            .ok_or_else(|| Error::Unsupported("a colour format the renderer writes".into()))?;
        let size = [
            (xr.views.iter())
                .map(|v| v.recommended_image_rect_width)
                .max()
                .unwrap_or(0),
            (xr.views.iter())
                .map(|v| v.recommended_image_rect_height)
                .max()
                .unwrap_or(0),
        ];
        // A layer per eye for multiview (ADR 0120).
        let chain = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                // Copied from into the window on the desktop (ADR 0320).
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                    | xr::SwapchainUsageFlags::TRANSFER_DST
                    | xr::SwapchainUsageFlags::TRANSFER_SRC,
                format,
                sample_count: 1,
                width: size[0],
                height: size[1],
                face_count: 1,
                array_size: 2,
                mip_count: 1,
            })
            .map_err(|e| Error::Unsupported(format!("a swapchain with a layer per eye ({e})")))?;
        let depth = match near {
            Some(near) if xr.depth && offered.contains(&DEPTH_FORMAT) => Some((
                session.create_swapchain(&xr::SwapchainCreateInfo {
                    create_flags: xr::SwapchainCreateFlags::EMPTY,
                    usage_flags: xr::SwapchainUsageFlags::DEPTH_STENCIL_ATTACHMENT,
                    format: DEPTH_FORMAT,
                    sample_count: 1,
                    width: size[0],
                    height: size[1],
                    face_count: 1,
                    array_size: 2,
                    mip_count: 1,
                })?,
                near,
            )),
            _ => None,
        };
        let frames = Frames {
            images: chain.enumerate_images()?,
            depth_images: match &depth {
                Some((d, _)) => d.enumerate_images()?,
                None => Vec::new(),
            },
            depth,
            chain,
            space,
            stream,
            session: session.clone(),
            blend: xr.blend,
            format,
            size,
        };
        let session = Self {
            input,
            waiter,
            session,
            instance: xr.instance.clone(),
            events: xr::EventDataBuffer::new(),
            running: false,
            state: xr::SessionState::UNKNOWN,
        };
        Ok((session, frames))
    }

    /// Handles the runtime's events: begins the session when it is ready; reports [`Status::Stopping`] when the
    /// runtime stops it, leaving later events to the next poll.
    pub fn poll(&mut self) -> Result<Status> {
        while let Some(event) = self.instance.poll_event(&mut self.events)? {
            match event {
                xr::Event::SessionStateChanged(e) => {
                    self.state = e.state();
                    match self.state {
                        xr::SessionState::READY => {
                            self.session.begin(VIEWS)?;
                            self.running = true;
                        }
                        xr::SessionState::STOPPING => return Ok(Status::Stopping),
                        xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => return Ok(Status::Exit),
                        _ => {}
                    }
                }
                xr::Event::InstanceLossPending(_) => return Ok(Status::Exit),
                _ => {}
            }
        }
        Ok(if self.running { Status::Running } else { Status::Idle })
    }

    /// Ends the session after [`Status::Stopping`], once no frame is between [`Frames::begin`] and
    /// [`Frames::end`].
    pub fn end(&mut self) -> Result<()> {
        self.running = false;
        self.session.end()?;
        Ok(())
    }

    /// Asks the runtime to stop the session; [`Session::poll`] then reports [`Status::Stopping`] and later
    /// [`Status::Exit`].
    pub fn request_exit(&self) -> Result<()> {
        Ok(self.session.request_exit()?)
    }

    /// Blocks until the runtime wants the next frame (and the last one was begun): its predicted display time, the
    /// display period and whether to render it. Hand every frame waited for to [`Frames::begin`].
    pub fn wait(&mut self) -> Result<xr::FrameState> {
        Ok(self.waiter.wait()?)
    }

    /// The head, hands, hand joints and trackers at `time` (the predicted display time [`Session::wait`] gave), in the space [`Frames`]
    /// draws in, and whether calibration was asked for. Only while [`Status::Running`].
    pub fn poses(&mut self, time: xr::Time) -> Result<Poses> {
        self.input.poses(&self.session, time)
    }

    /// Vibrates `hand`'s controller (0 left, 1 right; ADR 0133). Only while [`Status::Running`].
    pub fn pulse(&self, hand: usize, pulse: Pulse) -> Result<()> {
        self.input.pulse(&self.session, hand, pulse)
    }
}

impl Frames {
    /// Starts the frame [`Session::wait`] returned.
    pub fn begin(&mut self) -> Result<()> {
        Ok(self.stream.begin()?)
    }

    /// Each eye's pose and field of view in the session's space at `time`; `None` while the runtime cannot orient
    /// them (tracking lost). A view without a valid position is at the space's origin.
    pub fn views(&self, time: xr::Time) -> Result<Option<Vec<xr::View>>> {
        let (flags, views) = self.session.locate_views(VIEWS, time, &self.space)?;
        Ok(flags.contains(xr::ViewStateFlags::ORIENTATION_VALID).then_some(views))
    }

    /// Acquires the next swapchain images and waits until they can be written: the index in [`Frames::images`] and,
    /// with depth, in [`Frames::depth_images`].
    pub fn acquire(&mut self) -> Result<(u32, Option<u32>)> {
        let i = self.chain.acquire_image()?;
        self.chain.wait_image(xr::Duration::INFINITE)?;
        let Some((depth, _)) = &mut self.depth else {
            return Ok((i, None));
        };
        let d = depth.acquire_image()?;
        depth.wait_image(xr::Duration::INFINITE)?;
        Ok((i, Some(d)))
    }

    /// Hands the acquired images back once the commands writing them are submitted.
    pub fn release(&mut self) -> Result<()> {
        self.chain.release_image()?;
        if let Some((depth, _)) = &mut self.depth {
            depth.release_image()?;
        }
        Ok(())
    }

    /// Ends the frame begun for `time`, showing `views` (as [`Frames::views`] gave them, rendered into the layers
    /// of the released images, the depth chained to each view) or, with `None`, nothing.
    pub fn end(&mut self, time: xr::Time, views: Option<&[xr::View]>) -> Result<()> {
        let Some(views) = views.filter(|v| v.len() == 2) else {
            return Ok(self.stream.end(time, self.blend, &[])?);
        };
        let rect = xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: 0 },
            extent: xr::Extent2Di {
                width: self.size[0] as i32,
                height: self.size[1] as i32,
            },
        };
        // Depth 0 is infinitely far (minDepth) and 1 the near plane (maxDepth): reverse Z.
        let depth = (self.depth.as_ref()).map(|(chain, near)| {
            [0, 1].map(|eye| xr::sys::CompositionLayerDepthInfoKHR {
                ty: xr::sys::CompositionLayerDepthInfoKHR::TYPE,
                next: std::ptr::null(),
                sub_image: (xr::SwapchainSubImage::new().swapchain(chain))
                    .image_array_index(eye)
                    .image_rect(rect)
                    .into_raw(),
                min_depth: 0.0,
                max_depth: 1.0,
                near_z: f32::INFINITY,
                far_z: *near,
            })
        });
        let projection = [0, 1].map(|eye| {
            let view = xr::CompositionLayerProjectionView::new()
                .pose(views[eye].pose)
                .fov(views[eye].fov)
                .sub_image(
                    xr::SwapchainSubImage::new()
                        .swapchain(&self.chain)
                        .image_array_index(eye as u32)
                        .image_rect(rect),
                );
            let Some(depth) = &depth else { return view };
            let mut raw = view.into_raw();
            raw.next = (&raw const depth[eye]).cast();
            // SAFETY: the raw view came from a valid one; the depth info it chains outlives the `end` below and
            // names a swapchain of this session.
            unsafe { xr::CompositionLayerProjectionView::from_raw(raw) }
        });
        let layer = xr::CompositionLayerProjection::new()
            .space(&self.space)
            .views(&projection);
        Ok(self.stream.end(time, self.blend, &[&layer])?)
    }
}
