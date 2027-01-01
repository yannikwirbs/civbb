//! Client: wires the avatar systems into per-avatar islands and runs simulation frames (design doc §5, ADR 0020),
//! shows them in a desktop viewer (ADR 0024) and scores parity renders (ADR 0033).

pub mod affinity;
mod aim;
pub mod bench;
mod body;
mod cache;
pub mod comfort;
pub mod controller;
pub mod controls;
pub mod cull;
pub mod data;
pub mod effects;
pub mod extract;
pub mod face;
pub mod frame;
pub mod gamepad;
mod gpu;
pub mod grabs;
pub mod hands;
pub mod hearing;
pub mod island;
pub mod keys;
pub mod look;
pub mod menu;
pub mod microphone;
pub mod mirror;
pub mod nameplates;
pub mod net;
pub mod package;
#[cfg(feature = "parity")]
pub mod parity;
pub mod pickups;
pub mod play;
pub mod player;
pub mod press;
pub mod quests;
mod reaching;
pub mod recording;
mod render_thread;
pub mod safety;
pub mod scripts;
pub mod settings;
pub mod sounds;
pub mod spawn;
pub mod start;
pub mod station;
pub mod talking;
pub mod touch;
pub mod toys;
pub mod tracking;
mod unpacked;
pub mod view;
pub mod voice;
pub mod vr;
pub mod xr;

pub use island::{Island, Model};
