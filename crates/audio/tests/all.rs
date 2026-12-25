//! Every integration test of this crate as one program: linking one per file was most of the gate's build (ADR 0208).
//! `alloc` has its own global allocator and is a program of its own.

mod capture;
mod clip;
mod device;
mod guard;
mod lips;
mod made;
mod mixer;
mod opus;
mod playout;
mod process;
mod spatial;
mod speaker;
