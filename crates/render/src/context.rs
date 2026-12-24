//! The Vulkan instance with validation in debug builds, device selection and the logical device with its one queue;
//! created directly or by another party such as an OpenXR runtime (ADR 0122).

use std::cmp::Reverse;
use std::ffi::{CStr, c_char, c_void};
use std::mem::ManuallyDrop;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use ash::{ext::debug_utils, khr, vk};
use gpu_allocator::vulkan::{Allocator, AllocatorCreateDesc};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

use crate::memory::Budget;
use crate::{Error, Result};

const VALIDATION_LAYER: &CStr = c"VK_LAYER_KHRONOS_validation";

/// The raw handles of a window to present to.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    /// The window system connection.
    pub display: RawDisplayHandle,
    /// The window.
    pub window: RawWindowHandle,
}

/// Who creates the Vulkan instance and device (ADR 0122): the context itself ([`Direct`]) or a party that adds its
/// own extensions and decides the physical device, such as an OpenXR runtime (XR_KHR_vulkan_enable2). The context
/// builds the create infos either way and owns, and destroys, what was created.
pub trait Create {
    /// Creates the instance from `info`.
    ///
    /// # Safety
    ///
    /// `info` and everything it points to are valid for the call.
    unsafe fn instance(&mut self, entry: &ash::Entry, info: &vk::InstanceCreateInfo<'_>) -> Result<ash::Instance>;

    /// The physical device the creator requires, or `None` to let the context select one.
    ///
    /// # Safety
    ///
    /// `instance` came from [`Create::instance`].
    unsafe fn physical(&mut self, instance: &ash::Instance) -> Result<Option<vk::PhysicalDevice>>;

    /// Creates the device on `physical` from `info`.
    ///
    /// # Safety
    ///
    /// `physical` belongs to `instance` and supports what `info` asks for; `info` is valid for the call.
    unsafe fn device(
        &mut self,
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        info: &vk::DeviceCreateInfo<'_>,
    ) -> Result<ash::Device>;
}

/// Plain Vulkan calls, for the desktop and headless paths.
#[derive(Clone, Copy, Debug, Default)]
pub struct Direct;

impl Create for Direct {
    unsafe fn instance(&mut self, entry: &ash::Entry, info: &vk::InstanceCreateInfo<'_>) -> Result<ash::Instance> {
        // SAFETY: the create info is valid per this function's contract.
        unsafe { entry.create_instance(info, None) }.map_err(|e| match e {
            // A loader without any driver (CI runners).
            vk::Result::ERROR_INCOMPATIBLE_DRIVER => Error::NoDevice,
            e => e.into(),
        })
    }

    unsafe fn physical(&mut self, _: &ash::Instance) -> Result<Option<vk::PhysicalDevice>> {
        Ok(None)
    }

    unsafe fn device(
        &mut self,
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        info: &vk::DeviceCreateInfo<'_>,
    ) -> Result<ash::Device> {
        // SAFETY: per this function's contract.
        Ok(unsafe { instance.create_device(physical, info, None)? })
    }
}

/// What device selection needs to know about one physical device.
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    /// Discrete, integrated, virtual, CPU or other.
    pub kind: vk::PhysicalDeviceType,
    /// The highest Vulkan version the device supports.
    pub api_version: u32,
    /// Whether it has the features the renderer needs (dynamic rendering, synchronization2, buffer device address,
    /// descriptor indexing, multi-draw indirect, BC textures, multiview; ADRs 0021 to 0023, 0029, 0120).
    pub features: bool,
    /// A queue family with graphics and compute (and present, when there is a surface), if any.
    pub queue_family: Option<u32>,
}

/// Picks the device to render on: the first of the most capable kind (discrete, integrated, virtual, CPU) among
/// those with Vulkan 1.3, the needed features and a suitable queue family.
pub fn pick_device(candidates: &[Candidate]) -> Option<usize> {
    let rank = |kind| match kind {
        vk::PhysicalDeviceType::DISCRETE_GPU => 4,
        vk::PhysicalDeviceType::INTEGRATED_GPU => 3,
        vk::PhysicalDeviceType::VIRTUAL_GPU => 2,
        vk::PhysicalDeviceType::CPU => 1,
        _ => 0,
    };
    candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| c.api_version >= vk::API_VERSION_1_3 && c.features && c.queue_family.is_some())
        .max_by_key(|&(i, c)| (rank(c.kind), Reverse(i)))
        .map(|(i, _)| i)
}

/// Instance-level objects, destroyed after the device.
struct Instance {
    instance: ash::Instance,
    debug: Option<(debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
    // Boxed so the debug callback's pointer to it stays put.
    errors: Box<AtomicU32>,
    surface: Option<(khr::surface::Instance, vk::SurfaceKHR)>,
    // Last: unloads the library after everything above is destroyed.
    entry: ash::Entry,
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: the device using these is gone (`Context::drop` runs first) and each handle is destroyed once.
        unsafe {
            if let Some((loader, surface)) = &self.surface {
                loader.destroy_surface(*surface, None);
            }
            if let Some((loader, messenger)) = &self.debug {
                loader.destroy_debug_utils_messenger(*messenger, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

/// The Vulkan instance, the chosen device and its one graphics and compute queue (ADR 0021).
pub struct Context {
    // Dropped before the device is destroyed.
    pub(crate) allocator: ManuallyDrop<Mutex<Allocator>>,
    pub(crate) budget: Budget,
    device: ash::Device,
    physical: vk::PhysicalDevice,
    queue_family: u32,
    queue: vk::Queue,
    instance: Instance,
}

impl Context {
    /// A context without a window, for offscreen work and tests.
    pub fn headless(validation: bool) -> Result<Self> {
        // SAFETY: no window handles.
        unsafe { Self::new(validation, None) }
    }

    /// Creates the instance, a surface for `window` if given, and a device that can render (and present to it).
    /// With `validation`, enables the Khronos validation layer if it is installed and reports its messages to
    /// stderr; without the layer it warns and carries on.
    ///
    /// # Safety
    ///
    /// `window`'s handles must be valid and the window must outlive the context.
    pub unsafe fn new(validation: bool, window: Option<Window>) -> Result<Self> {
        // SAFETY: per this function's contract.
        unsafe { Self::create(validation, window, &mut Direct) }
    }

    /// As [`Context::new`], with `creator` creating the instance and device and perhaps deciding the physical
    /// device (ADR 0122).
    ///
    /// # Safety
    ///
    /// As [`Context::new`]; `creator` creates from the infos it is given.
    pub unsafe fn create(validation: bool, window: Option<Window>, creator: &mut dyn Create) -> Result<Self> {
        // SAFETY: loading the system Vulkan library runs its initialisation; nothing else is loaded under that name.
        let entry = unsafe { ash::Entry::load() }.map_err(|e| Error::Load(e.to_string()))?;
        // SAFETY: plain queries and creation with valid create infos; the window's handles are valid per contract.
        let instance = unsafe { create_instance(entry, validation, window, creator)? };
        let surface = instance.surface.as_ref().map(|(l, s)| (l, *s));
        // SAFETY: the instance came from the creator.
        let required = unsafe { creator.physical(&instance.instance)? };
        let (physical, queue_family) = select(&instance.instance, surface, required)?;
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&priorities)];
        let extensions = if surface.is_some() {
            vec![khr::swapchain::NAME.as_ptr()]
        } else {
            vec![]
        };
        let features = vk::PhysicalDeviceFeatures::default()
            .multi_draw_indirect(true)
            .draw_indirect_first_instance(true)
            .sampler_anisotropy(true)
            .texture_compression_bc(true);
        let mut features11 = vk::PhysicalDeviceVulkan11Features::default().multiview(true);
        let mut features12 = vk::PhysicalDeviceVulkan12Features::default()
            .buffer_device_address(true)
            .descriptor_indexing(true)
            .runtime_descriptor_array(true)
            .shader_sampled_image_array_non_uniform_indexing(true)
            .descriptor_binding_partially_bound(true)
            .descriptor_binding_sampled_image_update_after_bind(true)
            .descriptor_binding_update_unused_while_pending(true);
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true)
            .shader_demote_to_helper_invocation(true);
        let info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .enabled_extension_names(&extensions)
            .enabled_features(&features)
            .push_next(&mut features13)
            .push_next(&mut features12)
            .push_next(&mut features11);
        // SAFETY: `physical` came from this instance and supports everything requested (`select`).
        let device = unsafe { creator.device(&instance.instance, physical, &info)? };
        // SAFETY: the queue family was created with one queue.
        let queue = unsafe { device.get_device_queue(queue_family, 0) };
        let allocator = Allocator::new(&AllocatorCreateDesc {
            instance: instance.instance.clone(),
            device: device.clone(),
            physical_device: physical,
            debug_settings: Default::default(),
            buffer_device_address: true,
            allocation_sizes: Default::default(),
        });
        let allocator = match allocator {
            Ok(a) => a,
            Err(e) => {
                // SAFETY: nothing was created on the device yet.
                unsafe { device.destroy_device(None) };
                return Err(Error::Memory(e.to_string()));
            }
        };
        Ok(Context {
            allocator: ManuallyDrop::new(Mutex::new(allocator)),
            budget: Budget::default(),
            device,
            physical,
            queue_family,
            queue,
            instance,
        })
    }

    /// The Vulkan library's entry points.
    pub fn entry(&self) -> &ash::Entry {
        &self.instance.entry
    }

    /// The instance.
    pub fn instance(&self) -> &ash::Instance {
        &self.instance.instance
    }

    /// The physical device rendering happens on.
    pub fn physical(&self) -> vk::PhysicalDevice {
        self.physical
    }

    /// The physical device's name, as its driver reports it.
    pub fn device_name(&self) -> String {
        // SAFETY: plain query on a device from this instance.
        let props = unsafe { self.instance.instance.get_physical_device_properties(self.physical) };
        props
            .device_name_as_c_str()
            .map_or_else(|_| "unknown".into(), |n| n.to_string_lossy().into_owned())
    }

    /// The logical device.
    pub fn device(&self) -> &ash::Device {
        &self.device
    }

    /// The queue for graphics, compute and present.
    pub fn queue(&self) -> vk::Queue {
        self.queue
    }

    /// The queue's family.
    pub fn queue_family(&self) -> u32 {
        self.queue_family
    }

    /// The window's surface, if the context was created with one.
    pub fn surface(&self) -> Option<(&khr::surface::Instance, vk::SurfaceKHR)> {
        self.instance.surface.as_ref().map(|(l, s)| (l, *s))
    }

    /// The highest sample count up to `n` that colour and depth framebuffers both support (at least 1; ADR 0120).
    pub fn samples(&self, n: u32) -> vk::SampleCountFlags {
        // SAFETY: plain query on a device from this instance.
        let limits = unsafe { self.instance.instance.get_physical_device_properties(self.physical) }.limits;
        let supported = limits.framebuffer_color_sample_counts & limits.framebuffer_depth_sample_counts;
        [64, 32, 16, 8, 4, 2]
            .into_iter()
            .map(vk::SampleCountFlags::from_raw)
            .find(|&s| s.as_raw() <= n && supported.contains(s))
            .unwrap_or(vk::SampleCountFlags::TYPE_1)
    }

    /// How many error messages validation has reported so far (always 0 without validation).
    pub fn validation_errors(&self) -> u32 {
        self.instance.errors.load(Ordering::Relaxed)
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: owners of device objects (the renderer) are dropped before the context; the allocator is dropped
        // once, here, before the device it allocates from.
        unsafe {
            let _ = self.device.device_wait_idle();
            ManuallyDrop::drop(&mut self.allocator);
            self.device.destroy_device(None);
        }
    }
}

/// # Safety
///
/// `window`'s handles must be valid.
unsafe fn create_instance(
    entry: ash::Entry,
    validation: bool,
    window: Option<Window>,
    creator: &mut dyn Create,
) -> Result<Instance> {
    // SAFETY: plain query.
    let layers = unsafe { entry.enumerate_instance_layer_properties()? };
    let validation = validation && {
        let found = layers.iter().any(|l| l.layer_name_as_c_str() == Ok(VALIDATION_LAYER));
        if !found {
            eprintln!("civbb-render: validation requested but {VALIDATION_LAYER:?} is not installed; running without");
        }
        found
    };
    let mut extensions: Vec<*const c_char> = match window {
        Some(w) => ash_window::enumerate_required_extensions(w.display)?.to_vec(),
        None => vec![],
    };
    let mut layer_names = vec![];
    if validation {
        layer_names.push(VALIDATION_LAYER.as_ptr());
        extensions.push(debug_utils::NAME.as_ptr());
    }
    let app = vk::ApplicationInfo::default()
        .application_name(c"civbb")
        .engine_name(c"civbb")
        .api_version(vk::API_VERSION_1_3);
    let info = vk::InstanceCreateInfo::default()
        .application_info(&app)
        .enabled_layer_names(&layer_names)
        .enabled_extension_names(&extensions);
    // SAFETY: the create info and the names it points to are alive for the call.
    let instance = unsafe { creator.instance(&entry, &info)? };
    let mut instance = Instance {
        instance,
        debug: None,
        errors: Box::default(),
        surface: None,
        entry,
    };
    if validation {
        let loader = debug_utils::Instance::new(&instance.entry, &instance.instance);
        let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
            .message_severity(
                vk::DebugUtilsMessageSeverityFlagsEXT::WARNING | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
            )
            .message_type(
                vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                    | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                    | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
            )
            .pfn_user_callback(Some(on_message))
            .user_data(&*instance.errors as *const AtomicU32 as *mut c_void);
        // SAFETY: the user data outlives the messenger (both live in `Instance`, the messenger is destroyed first).
        let messenger = unsafe { loader.create_debug_utils_messenger(&info, None)? };
        instance.debug = Some((loader, messenger));
    }
    if let Some(w) = window {
        // SAFETY: the handles are valid per this function's contract.
        let surface =
            unsafe { ash_window::create_surface(&instance.entry, &instance.instance, w.display, w.window, None)? };
        instance.surface = Some((
            khr::surface::Instance::new(&instance.entry, &instance.instance),
            surface,
        ));
    }
    Ok(instance)
}

/// Gathers a [`Candidate`] per physical device, or only for `required`, and picks one.
fn select(
    instance: &ash::Instance,
    surface: Option<(&khr::surface::Instance, vk::SurfaceKHR)>,
    required: Option<vk::PhysicalDevice>,
) -> Result<(vk::PhysicalDevice, u32)> {
    // SAFETY: plain queries on handles from this instance.
    unsafe {
        let mut devices = instance.enumerate_physical_devices()?;
        devices.retain(|&d| required.is_none_or(|r| r == d));
        let mut candidates = Vec::with_capacity(devices.len());
        for &pd in &devices {
            let props = instance.get_physical_device_properties(pd);
            let mut f11 = vk::PhysicalDeviceVulkan11Features::default();
            let mut f12 = vk::PhysicalDeviceVulkan12Features::default();
            let mut f13 = vk::PhysicalDeviceVulkan13Features::default();
            let mut f2 = vk::PhysicalDeviceFeatures2::default()
                .push_next(&mut f13)
                .push_next(&mut f12)
                .push_next(&mut f11);
            if props.api_version >= vk::API_VERSION_1_3 {
                instance.get_physical_device_features2(pd, &mut f2);
            }
            let f = f2.features;
            let features = [
                f.multi_draw_indirect,
                f.draw_indirect_first_instance,
                f.sampler_anisotropy,
                f.texture_compression_bc,
                f11.multiview,
                f12.buffer_device_address,
                f12.descriptor_indexing,
                f12.runtime_descriptor_array,
                f12.shader_sampled_image_array_non_uniform_indexing,
                f12.descriptor_binding_partially_bound,
                f12.descriptor_binding_sampled_image_update_after_bind,
                f12.descriptor_binding_update_unused_while_pending,
                f13.dynamic_rendering,
                f13.synchronization2,
                f13.shader_demote_to_helper_invocation,
            ]
            .iter()
            .all(|&f| f == vk::TRUE);
            let families = instance.get_physical_device_queue_family_properties(pd);
            let mut queue_family = None;
            for (i, f) in families.iter().enumerate() {
                let i = i as u32;
                let present = match surface {
                    Some((loader, s)) => loader.get_physical_device_surface_support(pd, i, s)?,
                    None => true,
                };
                if f.queue_flags
                    .contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
                    && present
                {
                    queue_family = Some(i);
                    break;
                }
            }
            candidates.push(Candidate {
                kind: props.device_type,
                api_version: props.api_version,
                features,
                queue_family,
            });
        }
        let i = pick_device(&candidates).ok_or(Error::NoDevice)?;
        Ok((
            devices[i],
            candidates[i].queue_family.expect("picked devices have a queue family"),
        ))
    }
}

unsafe extern "system" fn on_message(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _kind: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    errors: *mut c_void,
) -> vk::Bool32 {
    // SAFETY: the layer passes valid callback data; `errors` is the `AtomicU32` registered with the messenger.
    unsafe {
        let message = (*data).message_as_c_str().unwrap_or(c"").to_string_lossy();
        if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
            (*(errors as *const AtomicU32)).fetch_add(1, Ordering::Relaxed);
        }
        eprintln!("civbb-render: [{severity:?}] {message}");
    }
    vk::FALSE
}
