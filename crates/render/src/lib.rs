//! Renderer: a Vulkan 1.3 bootstrap, a render graph, compute skinning and a GPU-driven forward pass (design doc §6,
//! ADRs 0021 to 0023).
//!
//! [`Context`] owns the instance (with validation in debug builds), the chosen device and its queue. [`Renderer`]
//! adds a window's swapchain, recreated on resize, and two frames in flight; each frame the caller adds passes to a
//! [`Graph`], which plans the barriers between them and records them with dynamic rendering. A [`Scene`] holds
//! every mesh, material and texture in shared buffers and one bindless array; [`skin::Skinning`] writes skinned
//! vertices into it and [`Forward`] draws them with one indirect multi-draw per pipeline. The window loop that
//! drives it lives in the client.

mod context;
pub mod effects;
pub mod forward;
pub mod graph;
pub mod material;
mod memory;
mod mirror;
mod monitor;
pub mod overlay;
mod pool;
mod renderer;
mod sampled;
pub mod scene;
pub mod skin;
mod swapchain;
pub mod texture;

pub use ash::{self, vk};
pub use context::{Candidate, Context, Create, Direct, Window, pick_device};
pub use effects::{Look, LookPass};
pub use forward::{Batches, DEPTH, Draw, Forward, Marks, Output, Sent, Shown, View, batch};
pub use graph::{Access, BufferId, Graph, ImageDesc, ImageId, Load, Pass, Transients, Use};
pub use memory::{Buffer, Image, MemoryLocation};
pub use mirror::{Mirror, Reflection, Surface};
pub use monitor::Monitor;
pub use overlay::Overlay;
pub use renderer::{External, FRAMES_IN_FLIGHT, FrameStatus, HEADLESS_FORMAT, Renderer};
pub use scene::{Capacity, MaterialId, MeshData, Scene};
pub use swapchain::choose_format;

use std::fmt;

/// Why the renderer could not start or render.
#[derive(Debug)]
pub enum Error {
    /// The Vulkan loader is missing or could not be loaded.
    Load(String),
    /// No device supports Vulkan 1.3 with the needed features and a graphics queue (that can present).
    NoDevice,
    /// GPU memory or a bindless slot could not be allocated. What exists stays usable (ADR 0180).
    Memory(String),
    /// A Vulkan call failed.
    Vk(vk::Result),
    /// A [`Create`] other than [`Direct`] failed for its own reasons (ADR 0122).
    Create(String),
    /// The owner of an [`External`] target (an OpenXR runtime) failed to hand it over or take it back.
    Target(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Load(e) => write!(f, "no Vulkan loader: {e}"),
            Error::NoDevice => write!(f, "no Vulkan 1.3 device with the features the renderer needs"),
            Error::Memory(e) => write!(f, "GPU memory: {e}"),
            Error::Vk(r) => write!(f, "Vulkan error: {r}"),
            Error::Create(e) => write!(f, "creating the Vulkan instance or device: {e}"),
            Error::Target(e) => write!(f, "the frame's target: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<vk::Result> for Error {
    fn from(r: vk::Result) -> Self {
        match r {
            vk::Result::ERROR_OUT_OF_DEVICE_MEMORY | vk::Result::ERROR_OUT_OF_HOST_MEMORY => {
                Error::Memory(r.to_string())
            }
            r => Error::Vk(r),
        }
    }
}

/// Result of renderer calls.
pub type Result<T> = std::result::Result<T, Error>;
