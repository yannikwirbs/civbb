//! The Vulkan instance and device as an OpenXR runtime creates them (ADR 0122).

use std::ffi::c_void;

use civbb_render::ash::vk::Handle as _;
use civbb_render::{Create, Error, ash, vk};
use civbb_xr::Xr;
use civbb_xr::xr::sys::platform::VkGetInstanceProcAddr;

/// Creates the Vulkan instance and device through an OpenXR runtime (XR_KHR_vulkan_enable2).
pub struct ByRuntime<'a> {
    xr: &'a Xr,
    /// The Vulkan loader's `vkGetInstanceProcAddr`, kept from the instance's creation for the device's.
    gipa: Option<VkGetInstanceProcAddr>,
}

impl<'a> ByRuntime<'a> {
    /// Creation through `xr`'s runtime.
    pub fn new(xr: &'a Xr) -> Self {
        Self { xr, gipa: None }
    }
}

fn failed(e: civbb_xr::Error) -> Error {
    match e {
        civbb_xr::Error::Vulkan(r) => Error::Vk(vk::Result::from_raw(r)),
        e => Error::Create(e.to_string()),
    }
}

impl Create for ByRuntime<'_> {
    unsafe fn instance(
        &mut self,
        entry: &ash::Entry,
        info: &vk::InstanceCreateInfo<'_>,
    ) -> civbb_render::Result<ash::Instance> {
        // SAFETY: both are `vkGetInstanceProcAddr`'s signature; dispatchable handles are pointers either way.
        let gipa: VkGetInstanceProcAddr = unsafe { std::mem::transmute(entry.static_fn().get_instance_proc_addr) };
        self.gipa = Some(gipa);
        // SAFETY: the info is valid per the trait's contract; the function is the loader's.
        let raw = unsafe { self.xr.create_vulkan_instance(gipa, std::ptr::from_ref(info).cast()) }.map_err(failed)?;
        // SAFETY: the runtime created the instance with this entry's loader.
        Ok(unsafe { ash::Instance::load(entry.static_fn(), vk::Instance::from_raw(raw as u64)) })
    }

    unsafe fn physical(&mut self, instance: &ash::Instance) -> civbb_render::Result<Option<vk::PhysicalDevice>> {
        let raw = instance.handle().as_raw() as *const c_void;
        // SAFETY: the instance came from `instance` above, i.e. from the runtime.
        let physical = unsafe { self.xr.vulkan_physical_device(raw) }.map_err(failed)?;
        Ok(Some(vk::PhysicalDevice::from_raw(physical as u64)))
    }

    unsafe fn device(
        &mut self,
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        info: &vk::DeviceCreateInfo<'_>,
    ) -> civbb_render::Result<ash::Device> {
        let gipa = (self.gipa).ok_or_else(|| Error::Create("the device before the instance".into()))?;
        let physical = physical.as_raw() as *const c_void;
        // SAFETY: the physical device is the runtime's and the info valid, per the trait's contract.
        let raw = unsafe {
            self.xr
                .create_vulkan_device(gipa, physical, std::ptr::from_ref(info).cast())
        }
        .map_err(failed)?;
        // SAFETY: the runtime created the device on this instance.
        Ok(unsafe { ash::Device::load(instance.fp_v1_0(), vk::Device::from_raw(raw as u64)) })
    }
}
