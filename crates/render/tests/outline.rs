//! Toon outlines on avatars that are not at their size as built (ADR 0325).

use civbb_format::material::{AlphaMode, MaterialModel, Outline};
use civbb_render::{Capacity, Scene, View, vk};

use crate::common::{context, cube, material, render_shown, toon};

#[test]
fn an_outline_is_as_wide_as_its_avatar_is_large() {
    let Some(ctx) = context() else { return };
    let mut scene = Scene::new(
        &ctx,
        Capacity {
            // The cube is added anew for each picture.
            vertices: 8 * 3,
            indices: 36 * 3,
            deltas: 0,
            skinned: 8 * 3,
            materials: 1,
        },
    )
    .unwrap();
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
    // The cube, the eye's distance and the near plane, all `scale` times.
    let mut picture = |scale: f32| {
        let eye = [0.0, 0.0, 2.0 * scale];
        let mut view = View::look_at(eye, [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1 * scale);
        view.light_dir = [0.0, 0.0, 1.0];
        view.ambient = [0.0; 3];
        let (meshes, views) = ([cube(0.5)], [view]);
        let one = vk::SampleCountFlags::TYPE_1;
        render_shown(&ctx, &mut scene, &meshes, &[outlined], &[], &views, one, 0.0, scale)
    };
    let built = picture(1.0);
    for scale in [0.25, 4.0] {
        let other = picture(scale);
        let pairs = built.as_chunks::<4>().0.iter().zip(other.as_chunks::<4>().0);
        let differ = pairs.filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2));
        let (differ, all) = (differ.count(), built.len() / 4);
        assert!(differ * 100 <= all, "size {scale}: {differ} of {all} pixels differ");
    }
    // SAFETY: `render_shown` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}
