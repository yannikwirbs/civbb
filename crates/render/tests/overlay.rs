//! The overlay pass on a real device (ADR 0117): plain and textured triangles in window pixels, blended over the
//! frame, and a mip-less texture slot replaced between frames (ADR 0116); two views by multiview, each placed by its
//! own matrix (ADR 0130), vertices placed by a second set of matrices (ADR 0131) and off their plane by depth (ADR
//! 0145). Skips without a Vulkan device.

use civbb_render::overlay::{NO_TEXTURE, Vertex, lens, pixels};
use civbb_render::{Capacity, Context, Error, Graph, Load, MemoryLocation, Overlay, Pass, Scene, Transients, Use, vk};

const SIZE: u32 = 64;
const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;

/// Two triangles over `min` to `max` with texture coordinates 0 to 1.
fn rect(min: [f32; 2], max: [f32; 2], color: [f32; 4], texture: u32) -> Vec<Vertex> {
    let v = |x: usize, y: usize| Vertex {
        pos: [[min[0], max[0]][x], [min[1], max[1]][y]],
        uv: [x as f32, y as f32],
        color,
        texture,
        space: 0,
        depth: 0.0,
        level: 0.0,
    };
    vec![v(0, 0), v(1, 0), v(1, 1), v(0, 0), v(1, 1), v(0, 1)]
}

/// Clears a target of one layer per matrix to dark grey, draws `vertices` over it placed by `matrices` and reads its
/// layers back, one after the other.
fn render(ctx: &Context, scene: &Scene, overlay: &Overlay, matrices: &[[f32; 16]], vertices: &[Vertex]) -> Vec<u8> {
    let layers = matrices.len() as u32;
    let info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(FORMAT)
        .extent(vk::Extent3D {
            width: SIZE,
            height: SIZE,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(layers)
        .samples(vk::SampleCountFlags::TYPE_1)
        .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC);
    let target = ctx.create_image("target", &info, vk::ImageAspectFlags::COLOR).unwrap();
    let readback = ctx
        .create_buffer(
            "readback",
            u64::from(SIZE * SIZE * 4 * layers),
            vk::BufferUsageFlags::TRANSFER_DST,
            MemoryLocation::GpuToCpu,
        )
        .unwrap();
    let mut pool = Transients::default();
    // SAFETY: `cmd` is recording on `ctx`'s device; the target, scene and overlay belong to `ctx`, and the target
    // starts undefined.
    ctx.one_shot(|d, cmd| unsafe {
        let mut graph = Graph::new();
        let extent = vk::Extent2D {
            width: SIZE,
            height: SIZE,
        };
        let image = graph.import_layers(
            target.handle,
            target.view,
            extent,
            layers,
            Use::Undefined,
            Use::TransferSrc,
        );
        graph.add(
            Pass::new("clear")
                .views(layers)
                .color(image, Load::Clear([0.2, 0.2, 0.2, 1.0]))
                .record(|_, _| {}),
        );
        overlay.add(&mut graph, scene, image, matrices, vertices);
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
    let pixels = readback.mapped().unwrap()[..(SIZE * SIZE * 4 * layers) as usize].to_vec();
    // SAFETY: `one_shot` waited for the GPU to finish.
    unsafe {
        pool.destroy(ctx);
        ctx.destroy_buffer(readback);
        ctx.destroy_image(target);
    }
    pixels
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 3] {
    pixels[((y * SIZE + x) * 4) as usize..][..3].try_into().unwrap()
}

/// A device, or `None` (skipped) without one.
fn device() -> Option<Context> {
    match Context::headless(cfg!(debug_assertions)) {
        Ok(ctx) => Some(ctx),
        Err(e @ (Error::Load(_) | Error::NoDevice)) => {
            eprintln!("skipped: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

const ONE: Capacity = Capacity {
    vertices: 1,
    indices: 1,
    deltas: 1,
    skinned: 1,
    materials: 1,
};

fn near(got: [u8; 3], want: [u8; 3]) -> bool {
    got.iter().zip(&want).all(|(&g, &w)| g.abs_diff(w) <= 2)
}

#[test]
fn draws_plain_and_textured_triangles_and_replaces_a_flat_texture() {
    let Some(ctx) = device() else { return };
    let mut scene = Scene::new(&ctx, ONE).unwrap();
    // The left two texels green, the right two blue: the sampled points sit between two of the same colour.
    let texels = [[0, 255, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0, 0, 255, 255]].concat();
    // SAFETY: a new slot.
    let slot = unsafe { scene.put_flat_texture(&ctx, None, 4, 1, &texels) }.unwrap();
    let overlay = Overlay::new(&ctx, &scene, FORMAT, 1, 64).unwrap();
    let mut vertices = rect([0.0, 0.0], [32.0, 16.0], [1.0, 0.0, 0.0, 1.0], NO_TEXTURE);
    vertices.extend(rect([0.0, 32.0], [64.0, 64.0], [1.0, 1.0, 1.0, 0.5], slot));
    let screen = [pixels(SIZE, SIZE)];
    let pixels = render(&ctx, &scene, &overlay, &screen, &vertices);
    assert!(
        near(pixel(&pixels, 8, 8), [255, 0, 0]),
        "red at the top left: {:?}",
        pixel(&pixels, 8, 8)
    );
    assert!(
        near(pixel(&pixels, 48, 8), [51, 51, 51]),
        "background: {:?}",
        pixel(&pixels, 48, 8)
    );
    let half = |c: u8| ((f32::from(c) + 51.0) / 2.0).round() as u8;
    assert!(
        near(pixel(&pixels, 16, 48), [half(0), half(255), half(0)]),
        "green, half: {:?}",
        pixel(&pixels, 16, 48)
    );
    assert!(
        near(pixel(&pixels, 48, 48), [half(0), half(0), half(255)]),
        "blue, half: {:?}",
        pixel(&pixels, 48, 48)
    );

    let white = [255; 16];
    // SAFETY: `one_shot` in `render` waited for the GPU.
    let again = unsafe { scene.put_flat_texture(&ctx, Some(slot), 4, 1, &white) }.unwrap();
    assert_eq!(again, slot);
    let pixels = render(&ctx, &scene, &overlay, &screen, &vertices[6..]);
    assert!(
        near(pixel(&pixels, 16, 48), [half(255); 3]),
        "replaced: {:?}",
        pixel(&pixels, 16, 48)
    );
    assert!(
        near(pixel(&pixels, 8, 8), [51, 51, 51]),
        "only what was asked for is drawn"
    );
    // SAFETY: nothing is in flight.
    unsafe {
        overlay.destroy(&ctx);
        scene.destroy(&ctx);
    }
    assert_eq!(ctx.validation_errors(), 0);
}

/// Each view's matrix places the same triangles: here the second view's shifts them 32 pixels right.
#[test]
fn each_view_draws_with_its_own_matrix() {
    let Some(ctx) = device() else { return };
    let scene = Scene::new(&ctx, ONE).unwrap();
    let overlay = Overlay::new(&ctx, &scene, FORMAT, 2, 64).unwrap();
    let left = pixels(SIZE, SIZE);
    let mut right = left;
    right[12] += 1.0;
    let vertices = rect([0.0, 0.0], [16.0, 16.0], [1.0, 0.0, 0.0, 1.0], NO_TEXTURE);
    let both = render(&ctx, &scene, &overlay, &[left, right], &vertices);
    let (first, second) = both.split_at((SIZE * SIZE * 4) as usize);
    let red = [255, 0, 0];
    assert!(near(pixel(first, 8, 8), red) && !near(pixel(first, 40, 8), red));
    assert!(near(pixel(second, 40, 8), red) && !near(pixel(second, 8, 8), red));
    // SAFETY: nothing is in flight.
    unsafe {
        overlay.destroy(&ctx);
        scene.destroy(&ctx);
    }
    assert_eq!(ctx.validation_errors(), 0);
}

/// Each vertex picks its set of matrices (ADR 0131): here the second set is a lens of 45° to each side, so a square
/// from tangents -1 to 0 fills the top left quarter, beside pixels placed by the first.
#[test]
fn vertices_pick_their_set_of_matrices() {
    let Some(ctx) = device() else { return };
    let scene = Scene::new(&ctx, ONE).unwrap();
    let overlay = Overlay::new(&ctx, &scene, FORMAT, 1, 64).unwrap();
    let mut vertices = rect([-1.0, -1.0], [0.0, 0.0], [1.0, 0.0, 0.0, 1.0], NO_TEXTURE);
    vertices.iter_mut().for_each(|v| v.space = 1);
    vertices.extend(rect([48.0, 48.0], [64.0, 64.0], [0.0, 0.0, 1.0, 1.0], NO_TEXTURE));
    let matrices = [pixels(SIZE, SIZE), lens([-1.0, 1.0, 1.0, -1.0])];
    let pixels = render(&ctx, &scene, &overlay, &matrices, &vertices);
    let (red, blue, grey) = ([255, 0, 0], [0, 0, 255], [51, 51, 51]);
    assert!(near(pixel(&pixels, 4, 4), red) && near(pixel(&pixels, 28, 28), red));
    assert!(near(pixel(&pixels, 36, 4), grey) && near(pixel(&pixels, 4, 36), grey));
    assert!(near(pixel(&pixels, 56, 56), blue));
    // SAFETY: nothing is in flight.
    unsafe {
        overlay.destroy(&ctx);
        scene.destroy(&ctx);
    }
    assert_eq!(ctx.validation_errors(), 0);
}

/// A vertex's depth moves it along its matrix's third column (ADR 0145): here that column shifts a unit of depth 32
/// pixels right, so a square at depth 1 lands beside the same square at depth 0.
#[test]
fn depth_moves_vertices_along_the_third_column() {
    let Some(ctx) = device() else { return };
    let scene = Scene::new(&ctx, ONE).unwrap();
    let overlay = Overlay::new(&ctx, &scene, FORMAT, 1, 64).unwrap();
    let mut matrix = pixels(SIZE, SIZE);
    matrix[8] = 1.0;
    let mut vertices = rect([0.0, 0.0], [16.0, 16.0], [1.0, 0.0, 0.0, 1.0], NO_TEXTURE);
    let mut moved = rect([0.0, 0.0], [16.0, 16.0], [0.0, 0.0, 1.0, 1.0], NO_TEXTURE);
    moved.iter_mut().for_each(|v| v.depth = 1.0);
    vertices.extend(moved);
    let pixels = render(&ctx, &scene, &overlay, &[matrix], &vertices);
    let (red, blue, grey) = ([255, 0, 0], [0, 0, 255], [51, 51, 51]);
    assert!(near(pixel(&pixels, 8, 8), red) && near(pixel(&pixels, 40, 8), blue));
    assert!(near(pixel(&pixels, 24, 8), grey));
    // SAFETY: nothing is in flight.
    unsafe {
        overlay.destroy(&ctx);
        scene.destroy(&ctx);
    }
    assert_eq!(ctx.validation_errors(), 0);
}

/// A vertex's level keeps finer mips out (ADR 0257): stripes of one texel are grey from level 2, which holds 4 of them
/// each.
#[test]
fn a_vertexs_level_is_the_finest_mip_sampled() {
    let Some(ctx) = device() else { return };
    let mut scene = Scene::new(&ctx, ONE).unwrap();
    let texels: Vec<u8> = (0..SIZE * SIZE)
        .flat_map(|i| {
            let c = if i % 2 == 0 { 0 } else { 255 };
            [c, c, c, 255]
        })
        .collect();
    let slot = scene.add_texture(&ctx, SIZE, SIZE, &texels, false).unwrap();
    let overlay = Overlay::new(&ctx, &scene, FORMAT, 1, 64).unwrap();
    let screen = [pixels(SIZE, SIZE)];
    let full = [SIZE as f32; 2];
    let mut vertices = rect([0.0; 2], full, [1.0; 4], slot);
    let plain = render(&ctx, &scene, &overlay, &screen, &vertices);
    vertices.iter_mut().for_each(|v| v.level = 2.0);
    let coarse = render(&ctx, &scene, &overlay, &screen, &vertices);
    for x in 8..56 {
        let striped = if x % 2 == 0 { [0; 3] } else { [255; 3] };
        assert!(near(pixel(&plain, x, 32), striped), "{x}: {:?}", pixel(&plain, x, 32));
        let got = pixel(&coarse, x, 32);
        assert!(got[0].abs_diff(128) <= 4, "{x}: {got:?}");
    }
    // SAFETY: nothing is in flight.
    unsafe {
        overlay.destroy(&ctx);
        scene.destroy(&ctx);
    }
    assert_eq!(ctx.validation_errors(), 0);
}
