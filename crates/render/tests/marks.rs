//! The object mask (ADR 0314) on a real device: which draw each pixel shows, and that the picture drawn in the same
//! frame stays as it was. Skips without a Vulkan device.

use crate::common::cube;
use crate::common::{FORMAT, IDENTITY, SIZE, context, material, quad, toon, unlit};
use civbb_format::material::{AlphaMode, MaterialModel, Outline};
use civbb_format::math::Mat4;
use civbb_format::mesh::{Mesh, Submesh};
use civbb_render::Shown;
use civbb_render::material::Shader;
use civbb_render::skin::{Job, SkinnedMesh, Skinning};
use civbb_render::{
    Access, Batches, Capacity, Context, Draw, Forward, Graph, Marks, MaterialId, MeshData, Output, Pass, Scene,
    Transients, Use, View, batch, vk,
};

const WHOLE: vk::Extent2D = vk::Extent2D {
    width: SIZE,
    height: SIZE,
};

/// One frame of meshes, with what its pixels show.
struct Frame {
    picture: Vec<u8>,
    /// Empty without marks.
    marks: Vec<u32>,
    /// Sorted, as the numbers in `marks` count them.
    draws: Vec<Draw>,
    data: Vec<MeshData>,
    /// Per mesh, its first skinned vertex.
    bases: Vec<u32>,
}

impl Frame {
    /// The mesh and submesh in front at a pixel, and whether by its outline.
    fn at(&self, x: u32, y: u32) -> Option<(usize, usize, bool)> {
        let n = self.marks[(y * SIZE + x) as usize];
        let draw = self
            .draws
            .get((n as usize).checked_sub(1)?)
            .expect("a draw of the frame");
        let mesh = self.bases.iter().position(|&b| b == draw.skinned).unwrap();
        let submesh = self.data[mesh].submesh_of(draw).unwrap();
        Some((mesh, submesh, draw.material.key.shader == Shader::Outline))
    }
}

/// Draws `meshes` once, with or without the mask.
fn frame(ctx: &Context, scene: &mut Scene, meshes: &[Mesh], materials: &[MaterialId], mark: bool) -> Frame {
    let data: Vec<_> = meshes.iter().map(|m| scene.add_mesh(ctx, m).unwrap()).collect();
    let instances: Vec<_> = data.iter().map(|d| SkinnedMesh::new(ctx, scene, d).unwrap()).collect();
    let joints: Vec<Vec<Mat4>> = data.iter().map(|d| vec![IDENTITY; d.joint_count() as usize]).collect();
    let jobs: Vec<Job> = (instances.iter().zip(&joints))
        .map(|(mesh, joints)| Job {
            mesh,
            joints,
            weights: &[],
        })
        .collect();
    let mut draws = Vec::new();
    for (d, i) in data.iter().zip(&instances) {
        let shown = Shown {
            distance: 1.0,
            faded: 0.0,
            scale: 1.0,
        };
        d.draws(i, materials, &[], shown, &mut draws);
    }
    let mut batches = Batches::default();
    batch(&mut draws, &mut batches);
    let skinning = Skinning::new(ctx).unwrap();
    let forward = Forward::new(ctx, scene, Output::single(FORMAT), 64).unwrap();
    let marks = mark.then(|| Marks::new(ctx, &forward, WHOLE).unwrap());
    let info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(FORMAT)
        .extent(WHOLE.into())
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC);
    let target = ctx.create_image("target", &info, vk::ImageAspectFlags::COLOR).unwrap();
    let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    view.light_dir = [0.0, 0.0, 1.0];
    let views = [view];
    let mut pool = Transients::default();
    // SAFETY: `cmd` is recording on `ctx`'s device; what is imported and the pool belong to `ctx`, and the target starts
    // undefined.
    ctx.one_shot(|d, cmd| unsafe {
        let mut graph = Graph::new();
        let image = graph.import(target.handle, target.view, WHOLE, Use::Undefined, Use::TransferSrc);
        let skinned = graph.import_buffer(scene.skinned().handle, &[Access::VertexRead]);
        graph.add(
            Pass::new("skin")
                .buffer(skinned, Access::ComputeWrite)
                .record(|d, cmd| skinning.record(d, cmd, &*scene, &jobs)),
        );
        let black = [0.0, 0.0, 0.0, 1.0];
        let sent = forward.add(
            &mut graph,
            &*scene,
            image,
            None,
            skinned,
            &views,
            &batches,
            &[],
            black,
            None,
        );
        if let Some(marks) = &marks {
            forward.mark(&mut graph, &*scene, &sent, &batches, marks);
        }
        graph.record(ctx, &mut pool, cmd).unwrap();
        let _ = d;
    })
    .unwrap();
    let picture = ctx.read_image(target.handle, SIZE, SIZE, 1).unwrap();
    let read = marks.as_ref().map_or(Vec::new(), |m| m.read(ctx).unwrap());
    let bases = instances.iter().map(SkinnedMesh::base).collect();
    // SAFETY: the submissions above were waited for; nothing uses these any more.
    unsafe {
        pool.destroy(ctx);
        ctx.destroy_image(target);
        if let Some(m) = marks {
            m.destroy(ctx);
        }
        forward.destroy(ctx);
        skinning.destroy(ctx.device());
        for i in instances {
            i.destroy(ctx, scene);
        }
    }
    Frame {
        picture,
        marks: read,
        draws,
        data,
        bases,
    }
}

/// The frame with the mask, whose picture is that of the frame without.
fn marked(ctx: &Context, scene: &mut Scene, meshes: &[Mesh], materials: &[MaterialId]) -> Frame {
    let plain = frame(ctx, scene, meshes, materials, false);
    let marked = frame(ctx, scene, meshes, materials, true);
    assert!(marked.picture == plain.picture, "the mask changed the picture");
    marked
}

/// Room for a few frames of quads or cubes, each of which adds its meshes anew.
fn room(ctx: &Context) -> Scene {
    let capacity = Capacity {
        vertices: 256,
        indices: 512,
        deltas: 0,
        skinned: 256,
        materials: 8,
    };
    Scene::new(ctx, capacity).unwrap()
}

fn add(ctx: &Context, scene: &mut Scene, color: [f32; 4], alpha: AlphaMode) -> MaterialId {
    scene
        .add_material(ctx, &material(unlit(color, None), alpha), &[])
        .unwrap()
}

fn end(ctx: Context, scene: Scene) {
    // SAFETY: every frame was waited for.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

#[test]
fn each_pixel_has_the_draw_in_front() {
    let Some(ctx) = context() else { return };
    let mut scene = room(&ctx);
    let white = add(&ctx, &mut scene, [1.0; 4], AlphaMode::Opaque);
    let far = quad([-1.0, 0.5], [-0.5, 0.5], -0.5, 0);
    let near = quad([-0.5, 1.0], [-0.5, 0.5], 0.0, 0);
    for (meshes, front, back) in [([far.clone(), near.clone()], 1, 0), ([near, far], 0, 1)] {
        let f = marked(&ctx, &mut scene, &meshes, &[white]);
        assert_eq!(f.at(32, 32), Some((front, 0, false)), "where they overlap");
        assert_eq!(f.at(22, 32), Some((back, 0, false)));
        assert_eq!(f.at(44, 32), Some((front, 0, false)));
        assert_eq!(f.at(32, 4), None);
    }

    // Two submeshes of one mesh: left and right.
    let mut both = quad([-1.0, -0.2], [-0.5, 0.5], 0.0, 0);
    let right = quad([0.2, 1.0], [-0.5, 0.5], 0.0, 0);
    both.positions.extend(&right.positions);
    both.normals.extend(&right.normals);
    both.tangents.extend(&right.tangents);
    both.uv0.extend(&right.uv0);
    both.indices.extend(right.indices.iter().map(|i| i + 4));
    both.submeshes.push(Submesh {
        first_index: 6,
        index_count: 6,
        material: 0,
    });
    let f = marked(&ctx, &mut scene, &[both], &[white]);
    assert_eq!(f.at(20, 32), Some((0, 0, false)));
    assert_eq!(f.at(44, 32), Some((0, 1, false)));
    assert_eq!(f.at(32, 32), None);
    end(ctx, scene);
}

#[test]
fn what_is_not_drawn_is_not_marked() {
    let Some(ctx) = context() else { return };
    let mut scene = room(&ctx);
    let white = add(&ctx, &mut scene, [1.0; 4], AlphaMode::Opaque);
    let blend = AlphaMode::Blend { writes_depth: false };
    let cut = add(&ctx, &mut scene, [1.0, 0.0, 0.0, 0.2], AlphaMode::Mask { cutoff: 0.5 });
    let faint = add(&ctx, &mut scene, [1.0, 0.0, 0.0, 0.2], blend);
    let strong = add(&ctx, &mut scene, [1.0, 0.0, 0.0, 0.8], blend);
    let behind = quad([-1.0, 1.0], [-1.0, 1.0], -0.5, 0);
    let before = quad([-0.5, 0.5], [-0.5, 0.5], 0.0, 1);
    for (front, shown, what) in [(cut, 0, "cut out"), (faint, 0, "faint"), (strong, 1, "strong")] {
        let f = marked(&ctx, &mut scene, &[behind.clone(), before.clone()], &[white, front]);
        assert_eq!(f.at(32, 32), Some((shown, 0, false)), "{what}");
    }
    end(ctx, scene);
}

#[test]
fn an_outline_marks_its_mesh() {
    let Some(ctx) = context() else { return };
    let mut scene = room(&ctx);
    let mut model = toon([1.0, 1.0, 0.0, 1.0], [1.0, 1.0, 0.0], 0.0);
    if let MaterialModel::Toon(t) = &mut model {
        t.outline = Some(Outline {
            width: 0.3,
            color: [1.0, 0.0, 0.0],
            width_tex: None,
            tex: None,
        });
    }
    let outlined = scene
        .add_material(&ctx, &material(model, AlphaMode::Opaque), &[])
        .unwrap();
    let f = marked(&ctx, &mut scene, &[cube(0.5)], &[outlined]);
    assert_eq!(f.at(32, 32), Some((0, 0, false)), "the front face");
    assert_eq!(f.at(46, 32), Some((0, 0, true)), "outline right of the face");
    assert_eq!(f.at(32, 18), Some((0, 0, true)), "outline above the face");
    assert_eq!(f.at(56, 32), None, "background past the outline");
    end(ctx, scene);
}
