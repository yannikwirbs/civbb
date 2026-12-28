//! Bone dynamics: PhysBone chains as the VRChat SDK steps them, with grab and pose, and contacts (design doc §7,
//! ADRs 0016, 0017, 0049, 0192).

pub mod contact;
pub mod rig;
pub mod solver;
mod visitors;
mod world;

pub use contact::{ContactRig, ContactState};
pub use rig::Rig;
pub use solver::{ChainParams, Near, State};
pub use visitors::{Reach, placed};
pub use world::Drawn;
