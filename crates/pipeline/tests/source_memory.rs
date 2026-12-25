//! Importing a small hostile source file takes memory in proportion to its size, not to what its parts multiply to
//! (#255). A measuring global allocator, so it has a file of its own; it counts per thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use civbb_format::Caps;
use civbb_pipeline::gltf_import::{ImportError, Imported, Limits, import};
use image::{DynamicImage, ImageFormat};
use serde_json::{Value, json};

/// The system allocator, measuring what the current thread holds.
struct Measuring;

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

fn add(bytes: isize) {
    let _ = LIVE.try_with(|live| {
        live.set(live.get() + bytes);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(live.get())));
    });
}

// SAFETY: forwards every call unchanged to the system allocator; the counts are const-initialised thread locals, which never
// allocate.
unsafe impl GlobalAlloc for Measuring {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size() as isize);
        // SAFETY: the caller upholds `alloc`'s contract, passed on as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        add(-(layout.size() as isize));
        // SAFETY: the caller upholds `dealloc`'s contract, passed on as is.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Measuring = Measuring;

/// Imports `bytes` and returns the memory it took at its peak.
fn measured(bytes: &[u8], limits: &Limits) -> (usize, Result<Imported, ImportError>) {
    let before = LIVE.get();
    PEAK.set(before);
    let result = import(bytes, limits, |_| None);
    ((PEAK.get() - before) as usize, result)
}

/// Imports `bytes`, which must take less than 100 times their size (parsed JSON alone takes up to 65 times its text) and
/// 1 MiB, and returns the error, if any.
fn within(bytes: &[u8], limits: &Limits) -> Option<String> {
    let (peak, result) = measured(bytes, limits);
    let error = result.err().map(|e| e.to_string());
    println!(
        "{} kB in, {} kB at the peak, {error:?}",
        bytes.len() / 1000,
        peak / 1000
    );
    assert!(
        peak < 100 * bytes.len() + (1 << 20),
        "{} times the input, {error:?}",
        peak / bytes.len()
    );
    error
}

fn refused(bytes: &[u8], limits: &Limits, why: &str) {
    let error = within(bytes, limits).expect("an error was due");
    assert!(error.contains(why), "{error}");
}

fn glb(doc: &Value, bin: &[u8]) -> Vec<u8> {
    let mut j = serde_json::to_vec(doc).unwrap();
    j.resize(j.len().next_multiple_of(4), b' ');
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend((12 + 8 + j.len() as u32 + 8 + bin.len() as u32).to_le_bytes());
    out.extend((j.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(j);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    out
}

#[test]
fn buffers_of_one_binary_chunk_share_it() {
    let doc = json!({"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}], "nodes": [{}],
        "buffers": vec![json!({"byteLength": 4}); 200]});
    assert_eq!(within(&glb(&doc, &vec![0u8; 1 << 20]), &Limits::default()), None);
}

/// A sparse accessor without a buffer view states any count in a few bytes. The caps on keys and curves and the
/// expected count are checked before it is filled.
#[test]
fn an_animation_output_over_a_cap_is_refused_before_it_is_read() {
    let (keys, shapes) = (10_000usize, 1_000usize);
    let bin: Vec<u8> = (0..keys)
        .flat_map(|i| (i as f32).to_le_bytes())
        .chain([0; 36])
        .collect();
    let file = |ty: &str| {
        let doc = json!({"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 1},
                "targets": vec![json!({"POSITION": 1}); shapes]}], "weights": vec![0.0; shapes]}],
            "buffers": [{"byteLength": bin.len()}],
            "bufferViews": [{"buffer": 0, "byteLength": keys * 4},
                {"buffer": 0, "byteOffset": keys * 4, "byteLength": 36}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": keys, "type": "SCALAR", "min": [0], "max": [keys]},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3",
                    "min": [0, 0, 0], "max": [0, 0, 0]},
                {"componentType": 5126, "count": keys * shapes * 3, "type": ty, "sparse": {"count": 1,
                    "indices": {"bufferView": 1, "componentType": 5125},
                    "values": {"bufferView": 1, "byteOffset": 4}}}],
            "animations": [{"channels": [{"sampler": 0, "target": {"node": 0, "path": "weights"}}],
                "samplers": [{"input": 0, "output": 2, "interpolation": "CUBICSPLINE"}]}]});
        glb(&doc, &bin)
    };
    let limits = |caps| Limits {
        caps,
        ..Limits::default()
    };
    let few_keys = limits(Caps {
        keys: keys * shapes - 1,
        ..Caps::default()
    });
    refused(&file("SCALAR"), &few_keys, "key cap exceeded");
    let few_curves = limits(Caps {
        curves: shapes - 1,
        ..Caps::default()
    });
    refused(&file("SCALAR"), &few_curves, "curve cap exceeded");
    refused(&file("VEC2"), &Limits::default(), "output count does not match input");
}

fn vrm(extensions: Value, children: usize) -> Vec<u8> {
    let used: Vec<&String> = extensions.as_object().unwrap().keys().collect();
    let mut nodes = vec![json!({}); children + 3];
    nodes[0] = json!({"children": [1]});
    nodes[1] = json!({"children": [2]});
    nodes[2] = json!({"children": (3..children + 3).collect::<Vec<_>>()});
    if children == 0 {
        nodes[2] = json!({});
    }
    let doc = json!({"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}], "nodes": nodes,
        "extensionsUsed": used, "extensions": extensions});
    serde_json::to_vec(&doc).unwrap()
}

/// `bones` VRM 0.x spring bones that share `colliders` colliders.
fn springs_v0(bones: usize, colliders: usize) -> Vec<u8> {
    let spring = json!({
        "humanoid": {"humanBones": [{"bone": "hips", "node": 1}, {"bone": "head", "node": 2}]},
        "secondaryAnimation": {
            "boneGroups": [{"bones": vec![2; bones], "colliderGroups": [0]}],
            "colliderGroups": [{"node": 0, "colliders": vec![json!({}); colliders]}]}});
    vrm(json!({"VRM": spring}), 0)
}

/// VRM 1.0 with `springs` and `colliders` colliders in one group, and `children` nodes under node 2.
fn springs_v1(springs: Vec<Value>, colliders: usize, children: usize) -> Vec<u8> {
    let extensions = json!({
        "VRMC_vrm": {"specVersion": "1.0",
            "humanoid": {"humanBones": {"hips": {"node": 1}, "head": {"node": 2}}}},
        "VRMC_springBone": {"specVersion": "1.0", "springs": springs,
            "colliders": vec![json!({"node": 0}); colliders],
            "colliderGroups": [{"colliders": (0..colliders).collect::<Vec<_>>()}]}});
    vrm(extensions, children)
}

/// Each count fits the file; only their product is large.
#[test]
fn vrm_0_springs_stop_at_the_caps() {
    let limits = Limits::default();
    refused(&springs_v0(10_000, 10_000), &limits, "colliders exceed");
    refused(&springs_v0(10_000, 500), &limits, "colliders of spring chains exceed");
    refused(&springs_v0(2_000, 0), &limits, "spring chains exceed");
}

#[test]
fn vrm_1_springs_stop_at_the_caps() {
    let limits = Limits::default();
    let spring = |groups: usize| json!({"joints": [{"node": 2}], "colliderGroups": vec![0; groups]});
    refused(
        &springs_v1(vec![spring(1); 5_000], 10_000, 0),
        &limits,
        "colliders exceed",
    );
    refused(
        &springs_v1(vec![spring(1); 5_000], 500, 0),
        &limits,
        "colliders of spring chains exceed",
    );
    refused(
        &springs_v1(vec![spring(0); 5_000], 0, 0),
        &limits,
        "spring chains exceed",
    );
}

#[test]
fn a_spring_that_names_one_collider_group_many_times_reads_it_once() {
    let spring = json!({"joints": [{"node": 2}], "colliderGroups": vec![0; 20_000]});
    assert_eq!(within(&springs_v1(vec![spring], 500, 0), &Limits::default()), None);
}

/// Every mention of a joint ignores the children it has beside the next joint.
#[test]
fn a_spring_that_names_one_joint_many_times_stops_at_the_cap() {
    let spring = json!({"joints": vec![json!({"node": 2}); 5_000]});
    refused(
        &springs_v1(vec![spring], 0, 5_000),
        &Limits::default(),
        "nodes ignored by spring chains exceed",
    );
}

/// Images whose texels the importer reads: MToon's outline width texture, Unity's ramps, lilToon's emission masks. One colour compresses to next
/// to nothing, so what they take is limited on its own, from the header.
#[test]
fn a_texture_read_at_import_is_limited_before_it_is_decoded() {
    // An outline width texture through VRM 0.x, and a ramp and an emission map with its mask through Unity materials.
    let files = |image: &DynamicImage, format| {
        let mut bin = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bin, format).unwrap();
        let bin = bin.into_inner();
        let doc = |material: Value, extensions: Value| {
            let doc = json!({"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}], "nodes": [{}],
                "extensionsUsed": ["VRM", "X_toon_material"], "extensions": extensions, "materials": [material],
                "textures": [{"source": 0}], "images": [{"bufferView": 0, "mimeType": "image/png"}],
                "buffers": [{"byteLength": bin.len()}], "bufferViews": [{"buffer": 0, "byteLength": bin.len()}]});
            glb(&doc, &bin)
        };
        let outline = json!({"shader": "VRM/MToon", "floatProperties": {"_OutlineWidthMode": 1, "_OutlineWidth": 0.5},
            "textureProperties": {"_OutlineWidthTexture": 0}});
        let ramp = json!({"shader": "VRChat/Mobile/Toon Standard",
            "textures": {"_Ramp": {"index": 0, "scale_offset": [1, 1, 0, 0]}}});
        let slot = json!({"index": 0, "scale_offset": [1, 1, 0, 0]});
        let masked = json!({"shader": "lilToon", "floats": {"_UseEmission": 1},
            "textures": {"_EmissionMap": slot, "_EmissionBlendMask": slot}});
        [
            doc(
                json!({}),
                json!({"VRM": {"humanoid": {"humanBones": []}, "materialProperties": [outline]}}),
            ),
            doc(json!({"extensions": {"X_toon_material": ramp}}), json!({})),
            doc(json!({"extensions": {"X_toon_material": masked}}), json!({})),
        ]
    };
    // Red alone differs from green, so the outline gets its grey copy.
    let red = |w, h| DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([200, 0, 0])));
    let grey = |w, h| DynamicImage::ImageLuma8(image::GrayImage::new(w, h));
    let mut worst = 0;
    for (image, format, read) in [
        (red(4096, 4096), ImageFormat::Png, true),
        (red(4096, 4096), ImageFormat::Jpeg, true),
        (grey(8192, 2048), ImageFormat::Png, true),
        (red(4097, 4096), ImageFormat::Png, false),
        (grey(8192, 8192), ImageFormat::Jpeg, false),
        (grey(8192, 8192), ImageFormat::Png, false),
    ] {
        for file in files(&image, format) {
            let (peak, result) = measured(&file, &Limits::default());
            let warnings = result.unwrap().warnings;
            println!(
                "{} kB in, {} MB at the peak, {warnings:?}",
                file.len() / 1000,
                peak / 1_000_000
            );
            let refused = warnings.iter().any(|w| w.contains("too many to read"));
            assert_eq!(refused, !read, "{warnings:?}");
            if read {
                worst = worst.max(peak);
            } else {
                assert!(peak < 10 * file.len() + (1 << 20), "{peak} bytes");
            }
        }
    }
    // The emission map as RGBA8, its mask as stored and as RGBA8 (64 MiB each at most), and what the decoder holds itself.
    assert!(worst < 224 << 20, "{worst} bytes");
}
