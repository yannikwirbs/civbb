//! Every integration test of this crate as one program: linking one per file was most of the gate's build (ADR 0208).

mod api;
mod blocks;
mod client;
mod devices;
mod fetch;
mod library;
mod moderators;
mod mutes;
mod names;
mod node;
mod owners;
mod packages;
mod players;
mod presence;
mod removal;
mod tidy;
