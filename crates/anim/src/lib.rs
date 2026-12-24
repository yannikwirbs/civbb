//! Animation runtime: curve binding, clip sampling, Mecanim state machines, blend trees, muscles and constraints (design
//! doc §7).

pub mod action;
pub mod bind;
pub mod body;
pub mod clip;
pub mod constraint;
pub mod controller;
pub mod curve;
pub mod defaults;
pub mod eyes;
pub mod frames;
pub mod ik;
pub mod machine;
pub mod material;
mod mix;
pub mod motion;
pub mod mouth;
pub mod muscle;
pub mod tracking;

pub use bind::{Bindings, Bound, Slot, Target, Unbound, bind, on};
pub use clip::BoundClip;
pub use constraint::Constraints;
pub use controller::{Controller, Instance};
pub use muscle::Rig;
