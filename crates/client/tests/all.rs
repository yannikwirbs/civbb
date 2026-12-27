//! Every integration test of this crate as one program: linking one per file was most of the gate's build (ADR 0208).
//! `alloc` and `decode` have their own global allocator and are programs of their own.

mod bench;
mod controller;
mod cull;
mod face;
mod frame;
mod hands;
mod hostile;
mod hub;
mod jitter;
mod look;
mod measure;
mod menu;
mod microphone;
mod nameplates;
mod net;
mod node_lies;
mod overload;
mod parity;
mod player;
mod reconnect;
mod remote;
mod safety;
mod settings;
mod spawn;
mod stall;
mod start;
mod touch;
mod toys;
mod tracking;
mod unpacked;
mod view;
mod viewer;
mod voice;
mod voice_controls;
mod vr;
