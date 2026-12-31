//! What the draw tests share: a device, quads and materials, and a frame drawn into an image and read back.

use civbb_format::material::{AlphaMode, Material, MaterialModel, TextureSlot, Toon, Unlit};
use civbb_format::math::Mat4;
use civbb_format::mesh::{Mesh, Submesh};
use civbb_render::material::MATERIAL_WORDS;
use civbb_render::skin::{Job, SkinnedMesh, Skinning};
use civbb_render::{
    Access, Batches, Context, Error, Forward, Graph, MaterialId, MemoryLocation, Output, Pass, Scene, Shown,
    Transients, Use, View, batch, vk,
};

pub const SIZE: u32 = 64;
pub const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
pub const IDENTITY: Mat4 = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

pub fn context() -> Option<Context> {
    match Context::headless(cfg!(debug_assertions)) {
        Ok(ctx) => Some(ctx),
        Err(e @ (Error::Load(_) | Error::NoDevice)) => {
            eprintln!("skipped: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

/// A quad facing +Z over `x` by `y` at depth `z`, counter-clockwise seen from the front, drawn with `material`.
pub fn quad(x: [f32; 2], y: [f32; 2], z: f32, material: u32) -> Mesh {
    Mesh {
        name: "quad".into(),
        positions: vec![[x[0], y[0], z], [x[1], y[0], z], [x[1], y[1], z], [x[0], y[1], z]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        tangents: vec![[1.0, 0.0, 0.0, 1.0]; 4],
        uv0: vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        indices: vec![0, 1, 2, 0, 2, 3],
        submeshes: vec![Submesh {
            first_index: 0,
            index_count: 6,
            material,
        }],
        ..Mesh::default()
    }
}

pub fn material(model: MaterialModel, alpha: AlphaMode) -> Material {
    Material {
        name: "m".into(),
        model,
        alpha,
        double_sided: false,
        order: 0,
    }
}

pub fn unlit(color: [f32; 4], color_tex: Option<TextureSlot>) -> MaterialModel {
    MaterialModel::Unlit(Unlit { color, color_tex })
}

pub fn toon(base_color: [f32; 4], shade_color: [f32; 3], shade_shift: f32) -> MaterialModel {
    MaterialModel::Toon(Toon {
        base_color,
        base_color_tex: None,
        shade_color,
        shade_tex: None,
        shade_shift,
        shade_toony: 0.9,
        light_clamp: None,
        normal: None,
        emission: None,
        matcaps: Vec::new(),
        rim: None,
        rim_shade: None,
        shade: None,
        color_adjust: None,
        outline: None,
    })
}

/// Skins every mesh with identity joints and draws them into a `SIZE` square image after rewriting `updates`;
/// returns its RGBA8 pixels.
pub fn render(
    ctx: &Context,
    scene: &mut Scene,
    meshes: &[Mesh],
    materials: &[MaterialId],
    updates: &[(u32, [u32; MATERIAL_WORDS])],
    view: &View,
) -> Vec<u8> {
    let one = vk::SampleCountFlags::TYPE_1;
    render_views(ctx, scene, meshes, materials, updates, std::slice::from_ref(view), one)
}

/// As [`render`], with `samples` per pixel and each of `views` into its own layer by multiview (ADR 0120); returns
/// the layers' pixels one after the other.
pub fn render_views(
    ctx: &Context,
    scene: &mut Scene,
    meshes: &[Mesh],
    materials: &[MaterialId],
    updates: &[(u32, [u32; MATERIAL_WORDS])],
    views: &[View],
    samples: vk::SampleCountFlags,
) -> Vec<u8> {
    render_faded(ctx, scene, meshes, materials, updates, views, samples, 0.0)
}

/// As [`render_views`], with that much of everything left out.
#[allow(clippy::too_many_arguments, reason = "as render_views, with one more")]
pub fn render_faded(
    ctx: &Context,
    scene: &mut Scene,
    meshes: &[Mesh],
    materials: &[MaterialId],
    updates: &[(u32, [u32; MATERIAL_WORDS])],
    views: &[View],
    samples: vk::SampleCountFlags,
    faded: f32,
) -> Vec<u8> {
    render_shown(ctx, scene, meshes, materials, updates, views, samples, faded, 1.0)
}

/// As [`render_faded`], the meshes `scale` times their size (ADR 0325).
#[allow(clippy::too_many_arguments, reason = "as render_faded, with one more")]
pub fn render_shown(
    ctx: &Context,
    scene: &mut Scene,
    meshes: &[Mesh],
    materials: &[MaterialId],
    updates: &[(u32, [u32; MATERIAL_WORDS])],
    views: &[View],
    samples: vk::SampleCountFlags,
    faded: f32,
    scale: f32,
) -> Vec<u8> {
    let layers = views.len() as u32;
    let data: Vec<_> = meshes.iter().map(|m| scene.add_mesh(ctx, m).unwrap()).collect();
    let instances: Vec<_> = data.iter().map(|d| SkinnedMesh::new(ctx, scene, d).unwrap()).collect();
    let mut joint = IDENTITY;
    [0, 5, 10].into_iter().for_each(|i| joint[i] = scale);
    let joints: Vec<Vec<Mat4>> = data.iter().map(|d| vec![joint; d.joint_count() as usize]).collect();
    let weights: Vec<Vec<f32>> = data.iter().map(|d| vec![0.0; d.shape_count()]).collect();
    let jobs: Vec<Job> = instances
        .iter()
        .zip(&joints)
        .zip(&weights)
        .map(|((mesh, joints), weights)| Job { mesh, joints, weights })
        .collect();
    let mut draws = Vec::new();
    for (d, i) in data.iter().zip(&instances) {
        let shown = Shown {
            distance: 1.0,
            faded,
            scale,
        };
        d.draws(i, materials, &[], shown, &mut draws);
    }
    let mut batches = Batches::default();
    batch(&mut draws, &mut batches);

    let skinning = Skinning::new(ctx).unwrap();
    let output = Output {
        color: FORMAT,
        samples,
        views: layers,
    };
    let forward = Forward::new(ctx, scene, output, 1024).unwrap();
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
    // SAFETY: `cmd` is recording on `ctx`'s device; the imported target, scene buffers and pool all belong to `ctx`,
    // and the target starts undefined.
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
        let skinned = graph.import_buffer(scene.skinned().handle, &[Access::VertexRead]);
        graph.add(
            Pass::new("skin")
                .buffer(skinned, Access::ComputeWrite)
                .record(|d, cmd| skinning.record(d, cmd, &*scene, &jobs)),
        );
        forward.add(
            &mut graph,
            &*scene,
            image,
            None,
            skinned,
            views,
            &batches,
            updates,
            [0.0, 0.0, 0.0, 1.0],
            None,
        );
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
    let multisampled = samples != vk::SampleCountFlags::TYPE_1;
    assert_eq!(
        pool.len(),
        1 + multisampled as usize,
        "a transient depth and multisampled colour"
    );
    // SAFETY: `one_shot` waited for the GPU to finish; nothing uses these any more.
    unsafe {
        pool.destroy(ctx);
        ctx.destroy_buffer(readback);
        ctx.destroy_image(target);
        forward.destroy(ctx);
        skinning.destroy(ctx.device());
        for i in instances {
            i.destroy(ctx, scene);
        }
    }
    pixels
}

pub fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    pixels[((y * SIZE + x) * 4) as usize..][..4].try_into().unwrap()
}

pub fn assert_near(got: [u8; 4], want: [u8; 3], tolerance: u8, what: &str) {
    assert!(
        got.iter().zip(&want).all(|(&g, &w)| g.abs_diff(w) <= tolerance),
        "{what}: got {got:?}, want about {want:?}"
    );
}

/// A cube of half-size `h` at the origin with normals pointing out of its corners (smooth, so a pushed-out hull
/// stays closed), drawn with material 0.
pub fn cube(h: f32) -> Mesh {
    let corners: Vec<[f32; 3]> = (0..8)
        .map(|i| [i & 1, (i >> 1) & 1, (i >> 2) & 1].map(|b| if b == 1 { h } else { -h }))
        .collect();
    let normals = corners.iter().map(|c| c.map(|v| v.signum() / 3f32.sqrt())).collect();
    // Two counter-clockwise triangles per face, seen from outside.
    let faces = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let indices: Vec<u32> = faces
        .iter()
        .flat_map(|f| [f[0], f[1], f[2], f[0], f[2], f[3]])
        .collect();
    Mesh {
        name: "cube".into(),
        tangents: vec![[1.0, 0.0, 0.0, 1.0]; 8],
        uv0: vec![[0.5, 0.5]; 8],
        submeshes: vec![Submesh {
            first_index: 0,
            index_count: indices.len() as u32,
            material: 0,
        }],
        positions: corners,
        normals,
        indices,
        ..Mesh::default()
    }
}
