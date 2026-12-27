//! The view effects' pass on a real device (ADR 0253): a known image drawn into its scene image and read back from the
//! target, each effect alone, and two views with a headset's asymmetric tangents. Skips without a Vulkan device.

use civbb_render::overlay::{NO_TEXTURE, Vertex, pixels};
use civbb_render::{
    Capacity, Context, Graph, Load, Look, LookPass, MemoryLocation, Output, Overlay, Pass, Scene, Transients, Use, vk,
};

use crate::common::context;

const SIZE: u32 = 64;
const FORMAT: vk::Format = vk::Format::R8G8B8A8_SRGB;
/// One tangent to each side: 32 pixels to a tangent, the axis between the pixels 31 and 32.
const AHEAD: [f32; 4] = [-1.0, 1.0, 1.0, -1.0];
/// A headset's eyes: the axis 40 and 24 pixels from the left, so that a direction is 16 pixels apart between them.
const EYES: [[f32; 4]; 2] = [[-1.25, 0.75, 1.0, -1.0], [-0.75, 1.25, 1.0, -1.0]];
const APART: u32 = 16;

/// The linear colour of each pixel of the scene, as (layer, x, y).
type Paint<'a> = &'a dyn Fn(u32, u32, u32) -> [f32; 3];

/// Draws `paint` and reads the layers back, one after the other: through the pass with `look`, or straight into the
/// target without one.
fn render(ctx: &Context, look: Option<Look>, tangents: &[[f32; 4]], paint: Paint) -> Vec<u8> {
    let layers = tangents.len() as u32;
    let extent = vk::Extent2D {
        width: SIZE,
        height: SIZE,
    };
    let none = Capacity {
        vertices: 1,
        indices: 1,
        deltas: 1,
        skinned: 1,
        materials: 1,
    };
    let scene = Scene::new(ctx, none).unwrap();
    let overlay = Overlay::new(ctx, &scene, FORMAT, layers, 1 << 16).unwrap();
    // A vertex of space `s` is in layer `s` only.
    let matrices: Vec<[f32; 16]> = (0..layers * layers)
        .map(|i| {
            if i / layers == i % layers {
                pixels(SIZE, SIZE)
            } else {
                [0.0; 16]
            }
        })
        .collect();
    let mut vertices = Vec::new();
    for layer in 0..layers {
        for (x, y) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y))) {
            let [r, g, b] = paint(layer, x, y);
            let corners = [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)];
            vertices.extend(corners.map(|(dx, dy)| Vertex {
                pos: [(x + dx) as f32, (y + dy) as f32],
                uv: [0.0; 2],
                color: [r, g, b, 1.0],
                texture: NO_TEXTURE,
                space: layer,
                depth: 0.0,
                level: 0.0,
            }));
        }
    }
    let info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(FORMAT)
        .extent(extent.into())
        .mip_levels(1)
        .array_layers(layers)
        .samples(vk::SampleCountFlags::TYPE_1)
        .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC);
    let target = ctx.create_image("target", &info, vk::ImageAspectFlags::COLOR).unwrap();
    let bytes = SIZE * SIZE * 4 * layers;
    let readback = ctx
        .create_buffer(
            "readback",
            u64::from(bytes),
            vk::BufferUsageFlags::TRANSFER_DST,
            MemoryLocation::GpuToCpu,
        )
        .unwrap();
    let output = Output {
        views: layers,
        ..Output::single(FORMAT)
    };
    let pass = look.map(|look| (LookPass::new(ctx, output, extent).unwrap(), look));
    let mut pool = Transients::default();
    // SAFETY: `cmd` is recording on `ctx`'s device; all that is imported belongs to `ctx`, and the target starts
    // undefined.
    ctx.one_shot(|d, cmd| unsafe {
        let mut graph = Graph::new();
        let out = graph.import_layers(
            target.handle,
            target.view,
            extent,
            layers,
            Use::Undefined,
            Use::TransferSrc,
        );
        let image = pass.as_ref().map_or(out, |(p, _)| p.import(&mut graph));
        graph.add(
            Pass::new("clear")
                .views(layers)
                .color(image, Load::Clear([0.0, 0.0, 0.0, 1.0]))
                .record(|_, _| {}),
        );
        overlay.add(&mut graph, &scene, image, &matrices, &vertices);
        if let Some((p, look)) = &pass {
            p.add(&mut graph, image, out, look, tangents);
        }
        graph.record(ctx, &mut pool, cmd).unwrap();
        let region = vk::BufferImageCopy::default()
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                layer_count: layers,
                ..Default::default()
            })
            .image_extent(extent.into());
        d.cmd_copy_image_to_buffer(
            cmd,
            target.handle,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            readback.handle,
            &[region],
        );
        let to_host = vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COPY)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::HOST)
            .dst_access_mask(vk::AccessFlags2::HOST_READ);
        d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&[to_host]));
    })
    .unwrap();
    let out = readback.mapped().unwrap()[..bytes as usize].to_vec();
    // SAFETY: `one_shot` waited for the GPU to finish.
    unsafe {
        pool.destroy(ctx);
        if let Some((p, _)) = pass {
            p.destroy(ctx);
        }
        overlay.destroy(ctx);
        scene.destroy(ctx);
        ctx.destroy_buffer(readback);
        ctx.destroy_image(target);
    }
    assert_eq!(ctx.validation_errors(), 0);
    out
}

/// One view straight ahead.
fn see(ctx: &Context, look: Look, paint: Paint) -> Vec<u8> {
    render(ctx, Some(look), &[AHEAD], paint)
}

fn at(image: &[u8], layer: u32, x: u32, y: u32) -> [u8; 3] {
    image[((layer * SIZE * SIZE + y * SIZE + x) * 4) as usize..][..3]
        .try_into()
        .unwrap()
}

fn near(got: [u8; 3], want: [u8; 3]) -> bool {
    got.iter().zip(want).all(|(&g, w)| g.abs_diff(w) <= 1)
}

/// Black left of the middle, white right of it.
fn edge(_: u32, x: u32, _: u32) -> [f32; 3] {
    [if x < SIZE / 2 { 0.0 } else { 1.0 }; 3]
}

/// Another colour in each pixel.
fn busy(_: u32, x: u32, y: u32) -> [f32; 3] {
    [x as f32 / 64.0, y as f32 / 64.0, ((x * 7 + y * 3) % 16) as f32 / 16.0]
}

#[test]
fn a_look_without_effects_shows_the_image_as_it_is() {
    let Some(ctx) = context() else { return };
    let unseen = Look {
        waves: 3.0,
        phase: 0.3,
        ..Look::default()
    };
    let direct = render(&ctx, None, &[AHEAD], &busy);
    for look in [Look::default(), unseen] {
        assert!(look.is_none());
        assert!(see(&ctx, look, &busy) == direct);
    }
}

#[test]
fn hue_turns_colours_and_leaves_grey() {
    let Some(ctx) = context() else { return };
    let third = Look {
        hue: 1.0 / 3.0,
        ..Look::default()
    };
    let paint = |_, x: u32, _| [[1.0, 0.0, 0.0], [0.2; 3], [1.0; 3], [0.0, 1.0, 0.0]][x as usize / 16];
    let before = render(&ctx, None, &[AHEAD], &paint);
    let after = see(&ctx, third, &paint);
    assert!(near(at(&after, 0, 8, 8), [0, 255, 0]), "{:?}", at(&after, 0, 8, 8));
    assert!(near(at(&after, 0, 24, 8), at(&before, 0, 24, 8)), "grey");
    assert!(near(at(&after, 0, 40, 8), [255; 3]), "white");
    assert!(near(at(&after, 0, 56, 8), [0, 0, 255]), "green goes on to blue");
}

#[test]
fn saturation_zero_is_grey() {
    let Some(ctx) = context() else { return };
    let grey = Look {
        grey: 1.0,
        ..Look::default()
    };
    let after = see(&ctx, grey, &busy);
    for p in after.as_chunks::<4>().0 {
        assert!(p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1, "{p:?}");
    }
    // Linear 0.2126 of red is 127 in sRGB.
    let red = see(&ctx, grey, &|_, _, _| [1.0, 0.0, 0.0]);
    assert!(near(at(&red, 0, 8, 8), [127; 3]), "{:?}", at(&red, 0, 8, 8));
}

/// The pixel of each row where the image gets brighter than half.
fn edges_of_rows(image: &[u8]) -> Vec<u32> {
    (0..SIZE)
        .map(|y| (0..SIZE).find(|&x| at(image, 0, x, y)[0] >= 188).unwrap_or(SIZE))
        .collect()
}

#[test]
fn wobble_moves_an_edge_by_no_more_than_its_size() {
    let Some(ctx) = context() else { return };
    // 4 pixels.
    let wobble = Look {
        wobble: 0.125,
        waves: 2.0,
        ..Look::default()
    };
    let first = see(&ctx, wobble, &edge);
    let rows = edges_of_rows(&first);
    assert!(rows.iter().any(|&x| x != SIZE / 2), "{rows:?}");
    assert!(rows.iter().all(|&x| x.abs_diff(SIZE / 2) <= 4), "{rows:?}");
    let later = see(&ctx, Look { phase: 0.25, ..wobble }, &edge);
    assert!(edges_of_rows(&later) != rows);
}

#[test]
fn blur_spreads_an_edge_by_its_radius() {
    let Some(ctx) = context() else { return };
    // 4 pixels.
    let blur = Look {
        blur: 0.125,
        ..Look::default()
    };
    let after = see(&ctx, blur, &edge);
    let row: Vec<u8> = (0..SIZE).map(|x| at(&after, 0, x, 30)[0]).collect();
    assert!(row[..27].iter().all(|&v| v == 0), "{row:?}");
    assert!(row[37..].iter().all(|&v| v == 255), "{row:?}");
    assert!(row[30..34].iter().all(|&v| v > 0 && v < 255), "{row:?}");
    assert!(row.is_sorted(), "{row:?}");
    let flat = |_, _, _| [0.3, 0.5, 0.7];
    let before = render(&ctx, None, &[AHEAD], &flat);
    let after = see(&ctx, blur, &flat);
    assert!(before.iter().zip(&after).all(|(a, b)| a.abs_diff(*b) <= 1));
}

#[test]
fn blocks_are_one_colour_each() {
    let Some(ctx) = context() else { return };
    // 8 pixels.
    let blocks = Look {
        blocks: 0.25,
        ..Look::default()
    };
    let after = see(&ctx, blocks, &busy);
    for (x, y) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y))) {
        assert_eq!(at(&after, 0, x, y), at(&after, 0, x / 8 * 8, y / 8 * 8), "{x} {y}");
    }
    assert!(at(&after, 0, 0, 0) != at(&after, 0, 8, 0));
    assert!(at(&after, 0, 0, 0) != at(&after, 0, 0, 8));
}

#[test]
fn edges_darken_towards_the_rim_only() {
    let Some(ctx) = context() else { return };
    let edges = Look {
        edges: 0.8,
        ..Look::default()
    };
    let after = see(&ctx, edges, &|_, _, _| [1.0; 3]);
    let v = |x, y| at(&after, 0, x, y)[0];
    assert_eq!(v(32, 32), 255);
    assert!(v(63, 63) < 160, "{}", v(63, 63));
    for i in 32..63 {
        assert!(v(i + 1, i + 1) <= v(i, i), "diagonal {i}");
        assert!(v(i + 1, 32) <= v(i, 32), "row {i}");
    }
}

/// A colour that is a function of the direction an eye sees a pixel in.
fn world(layer: u32, x: u32, y: u32) -> [f32; 3] {
    let [l, r, u, d] = EYES[layer as usize];
    let at = |a: f32, b: f32, i: u32| a + (b - a) * (i as f32 + 0.5) / SIZE as f32;
    [0.5 + 0.35 * at(l, r, x), 0.5 + 0.45 * at(u, d, y), 0.5]
}

#[test]
fn both_eyes_get_the_same_effect_in_the_same_direction() {
    let Some(ctx) = context() else { return };
    let blocks = Look {
        blocks: 0.25,
        ..Look::default()
    };
    let edges = Look {
        edges: 1.0,
        ..Look::default()
    };
    let white = |_, _, _| [1.0; 3];
    for (look, paint) in [(blocks, &world as Paint), (edges, &white)] {
        let after = render(&ctx, Some(look), &EYES, paint);
        // Away from the images' rims, where the blocks' middles lie outside one of them.
        for (x, y) in (8..56).flat_map(|y| (APART + 8..56).map(move |x| (x, y))) {
            let (left, right) = (at(&after, 0, x, y), at(&after, 1, x - APART, y));
            assert!(near(left, right), "{look:?} at {x} {y}: {left:?} {right:?}");
        }
        assert!(!near(at(&after, 0, 12, 12), at(&after, 1, 12, 12)), "{look:?}");
    }
}
