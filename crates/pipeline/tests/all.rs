//! Every integration test of this crate as one program: linking one per file was most of the gate's build (ADR 0208).
//! `source_memory` has its own global allocator and is a program of its own.

mod audio;
mod cli;
mod collapse;
mod common;
mod emission;
mod exporter;
mod gltf_import;
mod gltf_material;
mod item;
mod lod;
mod machines;
mod main_tiling;
mod material_names;
mod material_records;
mod merge;
mod moving;
mod native_fixtures;
mod native_import;
mod parity;
mod prune;
mod report;
mod scale;
mod schema;
mod shade;
mod sounds;
mod standin;
mod tangents;
mod texture;
mod unity_dialect;
mod unity_export;
mod unity_layers;
mod unity_material;
mod unity_world;
mod world;
mod world_scripts;
