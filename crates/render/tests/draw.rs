//! The GPU-driven forward pass on a real device (ADR 0023): quads through skinning, shared buffers, bindless
//! textures, indirect multi-draws and a material rewritten in the frame (ADR 0025), checked pixel by pixel; toon
//! outlines around a cube (ADR 0034); and the bloated corpus avatar drawn without validation errors. Skips without a
//! Vulkan device.

use crate::common::{
    SIZE, assert_near, context, material, pixel, quad, render, render_faded, render_views, toon, unlit,
};
use civbb_format::Document;
use civbb_format::material::{
    AlphaMode, Blink, ColorAdjust, Emission, LightClamp, Matcap, MatcapBlend, MaterialModel, Outline, Pbr, Rim,
    RimShade, Shade, TextureSlot, Toon,
};
use civbb_format::mesh::{Mesh, Submesh};
use civbb_render::material::pack;
use civbb_render::{Capacity, Context, MaterialId, Scene, View, vk};

#[test]
fn draws_quads_with_each_shader_depth_textures_and_blending() {
    let Some(ctx) = context() else { return };
    let mut scene = Scene::new(
        &ctx,
        Capacity {
            vertices: 20,
            indices: 30,
            deltas: 0,
            skinned: 20,
            materials: 5,
        },
    )
    .unwrap();
    let white = scene.add_texture(&ctx, 1, 1, &[255; 4], true).unwrap();
    let green = scene
        .add_texture(&ctx, 2, 2, &[0, 255, 0, 255].repeat(4), true)
        .unwrap();
    assert_eq!((white, green), (0, 1));
    let tex = Some(TextureSlot {
        texture: 0,
        uv_set: 0,
        scale_offset: [1.0, 1.0, 0.0, 0.0],
        scroll: [0.0; 2],
    });
    let mut add = |model, alpha| scene.add_material(&ctx, &material(model, alpha), &[green]).unwrap();
    let opaque = AlphaMode::Opaque;
    let green_unlit = add(unlit([1.0; 4], tex), opaque);
    let red = add(unlit([1.0, 0.0, 0.0, 1.0], None), opaque);
    // Shifted far into shadow: the shade colour shows although the light faces the quad.
    let toon_shaded = add(toon([1.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0], -1.5), opaque);
    let pbr = add(
        MaterialModel::Pbr(Pbr {
            base_color: [1.0; 4],
            base_color_tex: None,
            metallic: 0.0,
            roughness: 1.0,
            metallic_roughness_tex: None,
            normal_tex: None,
            normal_scale: 1.0,
            occlusion_tex: None,
            emissive: [0.0; 3],
            emissive_tex: None,
        }),
        opaque,
    );
    let half_white = add(unlit([1.0, 1.0, 1.0, 0.5], None), AlphaMode::Blend);
    let materials = [green_unlit, red, toon_shaded, pbr, half_white];
    let all = [-3.0, 3.0];
    let meshes = [
        // Nearer than the red quad behind it and drawn first: depth decides, not order.
        quad([-3.0, 0.0], all, 0.5, 0),
        quad(all, all, 0.0, 1),
        quad([0.875, 3.0], [0.0, 3.0], 0.25, 2),
        quad([0.875, 3.0], [-3.0, 0.0], 0.25, 3),
        quad([-3.0, 0.0], [0.0, 3.0], 0.75, 4),
    ];
    let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    view.light_dir = [0.0, 0.0, 1.0];
    view.ambient = [0.0; 3];
    // The red material is rewritten to blue in the frame that draws it.
    let blue = pack(&material(unlit([0.0, 0.0, 1.0, 1.0], None), opaque), &[]);
    let pixels = render(&ctx, &mut scene, &meshes, &materials, &[(red.index, blue)], &view);
    // Screen left is world -X and screen top world +Y.
    assert_near(pixel(&pixels, 16, 48), [0, 255, 0], 0, "textured unlit, bottom left");
    assert_near(
        pixel(&pixels, 40, 32),
        [0, 0, 255],
        0,
        "rewritten unlit behind, middle right",
    );
    assert_near(pixel(&pixels, 56, 16), [0, 0, 255], 1, "toon in shade, top right");
    assert_near(pixel(&pixels, 56, 48), [242, 242, 242], 12, "lit PBR, bottom right");
    assert_near(
        pixel(&pixels, 16, 16),
        [128, 255, 128],
        2,
        "blended over textured, top left",
    );
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

#[test]
fn toon_light_limits_bound_the_clamped_light() {
    let Some(ctx) = context() else { return };
    let mut scene = Scene::new(
        &ctx,
        Capacity {
            vertices: 8,
            indices: 12,
            deltas: 0,
            skinned: 8,
            materials: 2,
        },
    )
    .unwrap();
    let grey = |light_min, light_max| {
        let mut m = toon([0.5, 0.5, 0.5, 1.0], [0.5; 3], 0.0);
        if let MaterialModel::Toon(t) = &mut m {
            t.light_clamp = Some(LightClamp {
                min: light_min,
                max: light_max,
            });
        }
        material(m, AlphaMode::Opaque)
    };
    let dimmed = scene.add_material(&ctx, &grey(0.0, 0.5), &[]).unwrap();
    let raised = scene.add_material(&ctx, &grey(2.0, 3.0), &[]).unwrap();
    let meshes = [
        quad([-3.0, 0.0], [-3.0, 3.0], 0.0, 0),
        quad([0.0, 3.0], [-3.0, 3.0], 0.0, 1),
    ];
    let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    view.light_dir = [0.0, 0.0, 1.0];
    view.light_color = [1.0; 3];
    view.ambient = [0.3; 3];
    let pixels = render(&ctx, &mut scene, &meshes, &[dimmed, raised], &[], &view);
    // Light plus ambient 1.3 bounded to 0.5 (lilToon's `_LightMaxLimit` lowered) and raised to 2.
    assert_near(pixel(&pixels, 16, 32), [64, 64, 64], 1, "upper bound");
    assert_near(pixel(&pixels, 48, 32), [255, 255, 255], 1, "lower bound");
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

#[test]
fn toon_light_models_add_or_clamp_the_ambient() {
    let Some(ctx) = context() else { return };
    let mut scene = Scene::new(
        &ctx,
        Capacity {
            vertices: 8,
            indices: 12,
            deltas: 0,
            skinned: 8,
            materials: 2,
        },
    )
    .unwrap();
    let grey = |light| {
        let mut m = toon([0.5, 0.5, 0.5, 1.0], [0.0; 3], 0.0);
        if let MaterialModel::Toon(t) = &mut m {
            t.light_clamp = light;
        }
        material(m, AlphaMode::Opaque)
    };
    let additive = scene.add_material(&ctx, &grey(None), &[]).unwrap();
    let clamped = scene
        .add_material(&ctx, &grey(Some(LightClamp { min: 0.0, max: 1.0 })), &[])
        .unwrap();
    let meshes = [
        quad([-3.0, 0.0], [-3.0, 3.0], 0.0, 0),
        quad([0.0, 3.0], [-3.0, 3.0], 0.0, 1),
    ];
    let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    view.light_dir = [0.0, 0.0, 1.0];
    view.light_color = [1.0; 3];
    view.ambient = [0.3; 3];
    let pixels = render(&ctx, &mut scene, &meshes, &[additive, clamped], &[], &view);
    // Fully lit (facing the light, no shift). MToon adds the ambient on the lit colour: 0.5 + 0.5 * 0.3 = 0.65; the
    // Unity toon families clamp light plus ambient to 1, so the surface shows its own 0.5.
    assert_near(pixel(&pixels, 16, 32), [166, 166, 166], 1, "additive (MToon)");
    assert_near(
        pixel(&pixels, 48, 32),
        [128, 128, 128],
        1,
        "clamped (lilToon and others)",
    );
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

#[test]
fn matcaps_add_or_multiply() {
    let Some(ctx) = context() else { return };
    let mut scene = Scene::new(
        &ctx,
        Capacity {
            vertices: 8,
            indices: 12,
            deltas: 0,
            skinned: 8,
            materials: 2,
        },
    )
    .unwrap();
    // A uniform half-grey matcap (linear 128 / 255) and a mask of 64 / 255.
    let half = scene.add_texture(&ctx, 1, 1, &[128, 128, 128, 255], false).unwrap();
    let quarter = scene.add_texture(&ctx, 1, 1, &[64, 64, 64, 255], false).unwrap();
    let slot = |texture| {
        Some(TextureSlot {
            texture,
            uv_set: 0,
            scale_offset: [1.0, 1.0, 0.0, 0.0],
            scroll: [0.0; 2],
        })
    };
    let grey = |blend, matcap_color, matcap_mask_tex| {
        let mut m = toon([0.5, 0.5, 0.5, 1.0], [0.5; 3], 0.0);
        if let MaterialModel::Toon(t) = &mut m {
            t.light_clamp = Some(LightClamp { min: 0.0, max: 1.0 });
            t.matcaps = vec![Matcap {
                tex: slot(0),
                strength: 1.0,
                blend,
                color: matcap_color,
                mask_tex: matcap_mask_tex,
                emission: 0.0,
            }];
        }
        material(m, AlphaMode::Opaque)
    };
    // Added at a quarter by the mask; multiplied with a half tint.
    let add = grey(MatcapBlend::Add, [1.0; 3], slot(1));
    let add = scene.add_material(&ctx, &add, &[half, quarter]).unwrap();
    let multiply = grey(MatcapBlend::Multiply, [0.5; 3], None);
    let multiply = scene.add_material(&ctx, &multiply, &[half, quarter]).unwrap();
    let meshes = [
        quad([-3.0, 0.0], [-3.0, 3.0], 0.0, 0),
        quad([0.0, 3.0], [-3.0, 3.0], 0.0, 1),
    ];
    let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    view.light_dir = [0.0, 0.0, 1.0];
    view.light_color = [1.0; 3];
    view.ambient = [0.0; 3];
    let pixels = render(&ctx, &mut scene, &meshes, &[add, multiply], &[], &view);
    // 0.5 lit: plus the matcap times the mask 0.5 + 0.502 * 0.251 = 0.626; times the tinted matcap
    // 0.5 * 0.502 * 0.5 = 0.1255.
    assert_near(
        pixel(&pixels, 16, 32),
        [160, 160, 160],
        1,
        "add (MToon, lilToon), masked",
    );
    assert_near(
        pixel(&pixels, 48, 32),
        [32, 32, 32],
        1,
        "multiply (VRChat MatCap Lit), tinted",
    );
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

#[test]
fn matcaps_replace_lit_and_emit_unlit() {
    // Poiyomi (#106): replace turns the colour before lighting towards the matcap; the matcap emission adds after. The
    // emitting one is a second matcap after a first that does nothing.
    let Some(ctx) = context() else { return };
    let capacity = Capacity {
        vertices: 8,
        indices: 12,
        deltas: 0,
        skinned: 8,
        materials: 2,
    };
    let mut scene = Scene::new(&ctx, capacity).unwrap();
    let half = scene.add_texture(&ctx, 1, 1, &[128, 128, 128, 255], false).unwrap();
    let tex = Some(TextureSlot {
        texture: 0,
        uv_set: 0,
        scale_offset: [1.0, 1.0, 0.0, 0.0],
        scroll: [0.0; 2],
    });
    let grey = |strength, emission, second: bool| {
        let mut m = toon([0.5, 0.5, 0.5, 1.0], [0.5; 3], 0.0);
        if let MaterialModel::Toon(t) = &mut m {
            t.light_clamp = Some(LightClamp { min: 0.0, max: 1.0 });
            let red = Matcap {
                tex,
                strength,
                blend: MatcapBlend::Replace,
                color: [1.0, 0.0, 0.0],
                mask_tex: None,
                emission,
            };
            let first = Matcap {
                tex,
                strength: 0.0,
                blend: MatcapBlend::Add,
                color: [1.0; 3],
                mask_tex: None,
                emission: 0.0,
            };
            t.matcaps = if second { vec![first, red] } else { vec![red] };
        }
        material(m, AlphaMode::Opaque)
    };
    let emitting = scene.add_material(&ctx, &grey(1.0, 0.5, true), &[half]).unwrap();
    let halfway = scene.add_material(&ctx, &grey(0.5, 0.0, false), &[half]).unwrap();
    let meshes = [
        quad([-3.0, 0.0], [-3.0, 3.0], 0.0, 0),
        quad([0.0, 3.0], [-3.0, 3.0], 0.0, 1),
    ];
    let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    view.light_dir = [0.0, 0.0, 1.0];
    view.light_color = [0.5; 3];
    view.ambient = [0.0; 3];
    let pixels = render(&ctx, &mut scene, &meshes, &[emitting, halfway], &[], &view);
    // The red matcap 0.502 lit by 0.5, plus half of it unlit: 0.251 + 0.251. Halfway from the lit grey 0.25 to the
    // lit matcap (0.251, 0, 0): (0.2505, 0.125, 0.125).
    assert_near(pixel(&pixels, 16, 32), [128, 0, 0], 1, "replaced and emitting");
    assert_near(pixel(&pixels, 48, 32), [64, 32, 32], 1, "half replaced");
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

#[test]
fn a_mesh_without_uv1_reads_uv0_in_its_place() {
    // As Unity does (KohzieBoi's Poiyomi slots on UV1 over a mesh with one UV set, #106).
    let Some(ctx) = context() else { return };
    let capacity = Capacity {
        vertices: 4,
        indices: 6,
        deltas: 0,
        skinned: 4,
        materials: 1,
    };
    let mut scene = Scene::new(&ctx, capacity).unwrap();
    let red_green = scene
        .add_texture(&ctx, 2, 1, &[255, 0, 0, 255, 0, 255, 0, 255], false)
        .unwrap();
    let tex = Some(TextureSlot {
        texture: 0,
        uv_set: 1,
        scale_offset: [1.0, 1.0, 0.0, 0.0],
        scroll: [0.0; 2],
    });
    let m = scene
        .add_material(&ctx, &material(unlit([1.0; 4], tex), AlphaMode::Opaque), &[red_green])
        .unwrap();
    let view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    let pixels = render(
        &ctx,
        &mut scene,
        &[quad([-2.0, 2.0], [-2.0, 2.0], 0.0, 0)],
        &[m],
        &[],
        &view,
    );
    // u runs 0 to 1 across the screen: the first texel's centre a quarter in, the second's three quarters.
    assert_near(pixel(&pixels, 16, 32), [255, 0, 0], 8, "left texel");
    assert_near(pixel(&pixels, 48, 32), [0, 255, 0], 8, "right texel");
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

#[test]
fn rim_shade_darkens_away_from_the_view_direction() {
    let Some(ctx) = context() else { return };
    let mut scene = Scene::new(
        &ctx,
        Capacity {
            vertices: 8,
            indices: 12,
            deltas: 0,
            skinned: 8,
            materials: 2,
        },
    )
    .unwrap();
    let grey = |rim_shade| {
        let mut m = toon([0.5, 0.5, 0.5, 1.0], [0.5; 3], 0.0);
        if let MaterialModel::Toon(t) = &mut m {
            t.light_clamp = Some(LightClamp { min: 0.0, max: 1.0 });
            t.rim_shade = rim_shade;
        }
        material(m, AlphaMode::Opaque)
    };
    // A zero-width ramp at 0: a surface not facing the eye exactly is fully shaded, halfway to black.
    let shade = RimShade {
        color: [0.0; 3],
        strength: 0.5,
        power: 1.0,
        border: 0.0,
        blur: 0.0,
    };
    let shaded = scene.add_material(&ctx, &grey(Some(shade)), &[]).unwrap();
    let plain = scene.add_material(&ctx, &grey(None), &[]).unwrap();
    let meshes = [
        quad([-3.0, 0.0], [-3.0, 3.0], 0.0, 0),
        quad([0.0, 3.0], [-3.0, 3.0], 0.0, 1),
    ];
    let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    view.light_dir = [0.0, 0.0, 1.0];
    view.light_color = [1.0; 3];
    view.ambient = [0.0; 3];
    let pixels = render(&ctx, &mut scene, &meshes, &[shaded, plain], &[], &view);
    assert_near(pixel(&pixels, 16, 32), [64, 64, 64], 1, "rim shaded");
    assert_near(pixel(&pixels, 48, 32), [128, 128, 128], 1, "no rim shade");
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

/// Draws two grey toon quads (left, right) with the clamped light model, a white light along `light_dir` and no
/// ambient, after `edit` changes each; returns the left and right pixels.
fn two_grey_toons(edit: [&dyn Fn(&mut Toon); 2], light_dir: [f32; 3]) -> Option<([u8; 4], [u8; 4])> {
    let ctx = context()?;
    let mut scene = Scene::new(
        &ctx,
        Capacity {
            vertices: 8,
            indices: 12,
            deltas: 0,
            skinned: 8,
            materials: 2,
        },
    )
    .unwrap();
    let ids = edit.map(|edit| {
        let mut m = toon([0.5, 0.5, 0.5, 1.0], [0.5; 3], 0.0);
        if let MaterialModel::Toon(t) = &mut m {
            t.light_clamp = Some(LightClamp { min: 0.0, max: 1.0 });
            edit(t);
        }
        scene.add_material(&ctx, &material(m, AlphaMode::Opaque), &[]).unwrap()
    });
    let meshes = [
        quad([-3.0, 0.0], [-3.0, 3.0], 0.0, 0),
        quad([0.0, 3.0], [-3.0, 3.0], 0.0, 1),
    ];
    let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    view.light_dir = light_dir;
    view.light_color = [1.0; 3];
    view.ambient = [0.0; 3];
    let pixels = render(&ctx, &mut scene, &meshes, &ids, &[], &view);
    let got = (pixel(&pixels, 16, 32), pixel(&pixels, 48, 32));
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
    Some(got)
}

#[test]
fn shade_bands_mix_the_second_shadow_the_albedo_and_the_strength() {
    let bands = Shade {
        strength: 1.0,
        main_strength: 0.0,
        second_color: [0.5; 3],
        second_strength: 0.0,
        second_border: 0.5,
        second_blur: 0.0,
        border_color: [0.0; 3],
        border_range: 0.0,
    };
    // Lit from behind: fully in shadow, half-Lambert 0, below the second band's ramp.
    let Some((left, right)) = two_grey_toons(
        [
            &|t| {
                t.shade = Some(Shade {
                    strength: 0.5,
                    main_strength: 1.0,
                    second_strength: 1.0,
                    ..bands
                })
            },
            &|t| {
                t.shade_color = [1.0; 3];
                t.shade = Some(bands);
            },
        ],
        [0.0, 0.0, -1.0],
    ) else {
        return;
    };
    // The second shadow 0.5 * 0.5, times the albedo 0.125, half strength: 0.3125.
    assert_near(left, [80, 80, 80], 1, "second shadow, main strength, strength");
    assert_near(
        right,
        [128, 128, 128],
        1,
        "a shadow brighter than lit stays at the lit colour",
    );
}

#[test]
fn rim_ramp_gates_and_tints_the_rim_and_emission_takes_the_albedo() {
    let rim = Rim {
        color: [0.5; 3],
        power: 1.0,
        border: 0.0,
        blur: 0.0,
        shadow_mask: 1.0,
        main_strength: 1.0,
    };
    // Lit from the front; a zero-width ramp at 0 turns the rim fully on off-axis, at 1 off.
    let Some((left, right)) = two_grey_toons(
        [&|t| t.rim = Some(rim), &|t| {
            t.rim = Some(Rim { border: 1.0, ..rim });
            t.emission = Some(Emission {
                color: [0.2; 3],
                tex: None,
                main_strength: 1.0,
                gradient: None,
                blink: None,
            });
        }],
        [0.0, 0.0, 1.0],
    ) else {
        return;
    };
    // 0.5 lit plus the rim 0.5 times the albedo 0.5.
    assert_near(left, [191, 191, 191], 1, "rim on, tinted by the albedo");
    // 0.5 lit plus the emission 0.2 times the albedo.
    assert_near(right, [153, 153, 153], 1, "rim ramped off; emission times the albedo");
}

#[test]
fn tone_correction_scales_the_base_texture() {
    // No texture samples white; value 0.5 halves it before the base colour 0.5.
    let adjust = ColorAdjust {
        hue: 0.0,
        saturation: 1.0,
        value: 0.5,
        gamma: 1.0,
    };
    let Some((left, right)) = two_grey_toons([&|t| t.color_adjust = Some(adjust), &|_| {}], [0.0, 0.0, 1.0]) else {
        return;
    };
    assert_near(left, [64, 64, 64], 1, "value halved");
    assert_near(right, [128, 128, 128], 1, "no tone correction");
}

#[test]
fn draws_the_bloated_avatar() {
    let Some(ctx) = context() else { return };
    let avatar: Document = civbb_corpus::generate(&civbb_corpus::bloated());
    let mut scene = Scene::new(
        &ctx,
        Capacity::for_meshes(&avatar.meshes, 1, avatar.materials.len() as u32),
    )
    .unwrap();
    let materials: Vec<MaterialId> = avatar
        .materials
        .iter()
        .map(|m| scene.add_material(&ctx, m, &[]).unwrap())
        .collect();
    let view = View::look_at([0.0, 1.0, 3.0], [0.0, 1.0, 0.0], 0.8, 1.0, 0.1);
    let pixels = render(&ctx, &mut scene, &avatar.meshes, &materials, &[], &view);
    let covered = pixels.chunks(4).filter(|p| p[..3] != [0, 0, 0]).count();
    assert!(covered > 100, "only {covered} pixels drawn");
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

/// A cube of half-size `h` at the origin with normals pointing out of its corners (smooth, so a pushed-out hull
/// stays closed), drawn with material 0.
fn cube(h: f32) -> Mesh {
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

#[test]
fn draws_toon_outlines_around_the_silhouette() {
    let Some(ctx) = context() else { return };
    let mut scene = Scene::new(
        &ctx,
        Capacity {
            vertices: 8,
            indices: 36,
            deltas: 0,
            skinned: 8,
            materials: 1,
        },
    )
    .unwrap();
    // A white width texture: sampled in the vertex shader, it keeps the full width.
    let white = scene.add_texture(&ctx, 1, 1, &[255; 4], false).unwrap();
    // The outline texture multiplies the outline colour: yellow times magenta is red.
    let magenta = scene.add_texture(&ctx, 1, 1, &[255, 0, 255, 255], false).unwrap();
    let mut model = toon([1.0, 1.0, 0.0, 1.0], [1.0, 1.0, 0.0], 0.0);
    if let MaterialModel::Toon(t) = &mut model {
        let slot = |texture| TextureSlot {
            texture,
            uv_set: 0,
            scale_offset: [1.0, 1.0, 0.0, 0.0],
            scroll: [0.0; 2],
        };
        t.outline = Some(Outline {
            width: 0.3,
            color: [1.0, 1.0, 0.0],
            width_tex: Some(slot(0)),
            tex: Some(slot(1)),
        });
    }
    let outlined = scene
        .add_material(&ctx, &material(model, AlphaMode::Opaque), &[white, magenta])
        .unwrap();
    assert!(outlined.outline.is_some());
    let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    view.light_dir = [0.0, 0.0, 1.0];
    view.ambient = [0.0; 3];
    let pixels = render(&ctx, &mut scene, &[cube(0.5)], &[outlined], &[], &view);
    // The front face spans 32 +- 10.7 pixels; the hull's sides, pushed out by 0.3 / sqrt(3) per axis, reach 48.
    assert_near(pixel(&pixels, 32, 32), [255, 255, 0], 1, "the cube's front face");
    assert_near(pixel(&pixels, 46, 32), [255, 0, 0], 0, "outline right of the face");
    assert_near(pixel(&pixels, 32, 18), [255, 0, 0], 0, "outline above the face");
    assert_near(pixel(&pixels, 56, 32), [0, 0, 0], 0, "background past the outline");
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

/// A faded draw leaves out that part of its pixels, the same ones each time and more of them the more it is faded, and the rest
/// as they were (ADR 0248).
#[test]
fn a_faded_draw_leaves_out_part_of_its_pixels() {
    let Some(ctx) = context() else { return };
    let mut scene = Scene::new(
        &ctx,
        Capacity {
            // The cube is added anew for each picture.
            vertices: 8 * 5,
            indices: 36 * 5,
            deltas: 0,
            skinned: 8 * 5,
            materials: 1,
        },
    )
    .unwrap();
    let white = material(unlit([1.0; 4], None), AlphaMode::Opaque);
    let white = scene.add_material(&ctx, &white, &[]).unwrap();
    let view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    let one = vk::SampleCountFlags::TYPE_1;
    let mut last: Option<Vec<bool>> = None;
    let mut whole = 0;
    for faded in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
        let views = std::slice::from_ref(&view);
        let pixels = render_faded(&ctx, &mut scene, &[cube(0.5)], &[white], &[], views, one, faded);
        let drawn: Vec<bool> = pixels.chunks(4).map(|p| p[0] > 0).collect();
        assert!(pixels.chunks(4).all(|p| p[..3] == [0; 3] || p[..3] == [255; 3]));
        let count = drawn.iter().filter(|d| **d).count();
        whole = whole.max(count);
        let want = (1.0 - faded) * whole as f32;
        assert!(
            (count as f32 - want).abs() <= 0.03 * whole as f32,
            "{faded}: {count} of {whole}"
        );
        if let Some(last) = last.replace(drawn.clone()) {
            assert!(drawn.iter().zip(&last).all(|(now, before)| *before || !now));
        }
    }
    assert!(whole > 300);
    // SAFETY: `render_faded` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

#[test]
fn msaa_resolves_partly_covered_pixels_along_edges() {
    let Some(ctx) = context() else { return };
    let four = ctx.samples(4);
    if four == vk::SampleCountFlags::TYPE_1 {
        return eprintln!("skipped: no multisampling");
    }
    let capacity = Capacity {
        vertices: 8,
        indices: 12,
        deltas: 0,
        skinned: 8,
        materials: 1,
    };
    let mut scene = Scene::new(&ctx, capacity).unwrap();
    let red = material(unlit([1.0, 0.0, 0.0, 1.0], None), AlphaMode::Opaque);
    let red = scene.add_material(&ctx, &red, &[]).unwrap();
    // The top right corner moved left: the right edge slants across 32 rows of pixels.
    let mut slanted = quad([-1.0, 1.0], [-1.0, 1.0], 0.0, 0);
    slanted.positions[2][0] = 0.3;
    let view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    let mut partly = |samples| {
        let meshes = std::slice::from_ref(&slanted);
        let pixels = render_views(&ctx, &mut scene, meshes, &[red], &[], &[view], samples);
        let partial = pixels.chunks(4).filter(|p| p[0] != 0 && p[0] != 255).count();
        (pixel(&pixels, 32, 32), partial)
    };
    let (centre, single) = partly(vk::SampleCountFlags::TYPE_1);
    assert_eq!(
        (centre, single),
        ([255, 0, 0, 255], 0),
        "single-sampled: covered or not"
    );
    let (centre, multi) = partly(four);
    assert_eq!(centre, [255, 0, 0, 255], "resolved inside");
    assert!(multi >= 16, "{multi} partly covered pixels along the slanted edge");
    // SAFETY: `render_views` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

#[test]
fn multiview_draws_each_view_into_its_own_layer() {
    let Some(ctx) = context() else { return };
    // Two quads per render, six renders.
    let capacity = Capacity {
        vertices: 48,
        indices: 72,
        deltas: 0,
        skinned: 48,
        materials: 2,
    };
    let mut scene = Scene::new(&ctx, capacity).unwrap();
    let shiny = MaterialModel::Pbr(Pbr {
        base_color: [1.0; 4],
        base_color_tex: None,
        metallic: 0.0,
        roughness: 0.3,
        metallic_roughness_tex: None,
        normal_tex: None,
        normal_scale: 1.0,
        occlusion_tex: None,
        emissive: [0.0; 3],
        emissive_tex: None,
    });
    let opaque = AlphaMode::Opaque;
    let shiny = scene.add_material(&ctx, &material(shiny, opaque), &[]).unwrap();
    let red = scene
        .add_material(&ctx, &material(unlit([1.0, 0.0, 0.0, 1.0], None), opaque), &[])
        .unwrap();
    // A small quad in front of a shiny one: it shifts between the eyes, and so does the highlight.
    let meshes = [
        quad([-1.5, 1.5], [-1.5, 1.5], 0.0, 0),
        quad([-0.25, 0.25], [-0.25, 0.25], 0.5, 1),
    ];
    let eye = |x: f32| {
        let mut v = View::look_at([x, 0.0, 2.0], [x, 0.0, 0.0], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
        v.light_dir = [0.0, 0.0, 1.0];
        v
    };
    let views = [eye(-0.3), eye(0.3)];
    let layer = (SIZE * SIZE * 4) as usize;
    for samples in [vk::SampleCountFlags::TYPE_1, ctx.samples(4)] {
        let mut draw = |views: &[View]| render_views(&ctx, &mut scene, &meshes, &[shiny, red], &[], views, samples);
        let (left, right, both) = (draw(&views[..1]), draw(&views[1..]), draw(&views));
        assert_ne!(left, right, "the eyes see different images");
        for (i, mono) in [left, right].iter().enumerate() {
            let stereo = &both[i * layer..][..layer];
            let worst = stereo.iter().zip(mono).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(
                worst <= Some(1),
                "{samples:?} layer {i} differs from its view alone by {worst:?}"
            );
        }
    }
    // SAFETY: `render_views` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(&ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

/// The middle pixel of a quad facing +Z (or +X), lit and seen from the front, whose normal map turns the normal 53 degrees
/// towards the tangent; without `map`, unmapped. Half the light is ambient.
fn normal_mapped(ctx: &Context, map: bool, facing_x: bool, edit: impl Fn(&mut Mesh)) -> [u8; 4] {
    let capacity = Capacity {
        vertices: 4,
        indices: 6,
        deltas: 0,
        skinned: 4,
        materials: 1,
    };
    let mut scene = Scene::new(ctx, capacity).unwrap();
    let texture = scene.add_texture(ctx, 1, 1, &[230, 128, 204, 255], false).unwrap();
    let slot = TextureSlot {
        texture: 0,
        uv_set: 0,
        scale_offset: [1.0, 1.0, 0.0, 0.0],
        scroll: [0.0; 2],
    };
    let pbr = Pbr {
        base_color: [1.0; 4],
        base_color_tex: None,
        metallic: 0.0,
        roughness: 1.0,
        metallic_roughness_tex: None,
        normal_tex: map.then_some(slot),
        normal_scale: 1.0,
        occlusion_tex: None,
        emissive: [0.0; 3],
        emissive_tex: None,
    };
    let m = material(MaterialModel::Pbr(pbr), AlphaMode::Opaque);
    let m = scene.add_material(ctx, &m, &[texture]).unwrap();
    let mut mesh = quad([-3.0, 3.0], [-3.0, 3.0], 0.0, 0);
    let mut light = [0.0, 0.0, 1.0];
    if facing_x {
        mesh.positions.iter_mut().for_each(|p| *p = [p[2], p[1], -p[0]]);
        mesh.normals = vec![[1.0, 0.0, 0.0]; 4];
        light = [1.0, 0.0, 0.0];
    }
    edit(&mut mesh);
    let eye = light.map(|x| 2.0 * x);
    let mut view = View::look_at(eye, [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
    view.light_dir = light;
    view.light_color = [0.5; 3];
    view.ambient = [0.5; 3];
    let pixels = render(ctx, &mut scene, &[mesh], &[m], &[], &view);
    // SAFETY: `render` waited for the GPU to finish with the scene.
    unsafe { scene.destroy(ctx) };
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
    pixel(&pixels, SIZE / 2, SIZE / 2)
}

/// A normal map needs a tangent across the normal; without one the surface keeps its own normal. A zero normal gets the
/// ambient light. All of these divided by 0 (#251).
#[test]
fn normal_maps_need_a_tangent_across_the_normal() {
    let Some(ctx) = context() else { return };
    let rgb = |p: [u8; 4]| [p[0], p[1], p[2]];
    let plain = normal_mapped(&ctx, false, false, |_| {});
    let mapped = normal_mapped(&ctx, true, false, |_| {});
    assert!(
        mapped[0] + 30 < plain[0],
        "the map shows: {mapped:?}, without {plain:?}"
    );
    for (what, tangent) in [("no", [0.0, 0.0, 0.0, 1.0]), ("the normal as", [1.0, 0.0, 0.0, 1.0])] {
        let got = normal_mapped(&ctx, true, true, |m| m.tangents = vec![tangent; 4]);
        assert_near(got, rgb(plain), 2, &format!("{what} tangent"));
    }
    let zero = normal_mapped(&ctx, false, false, |m| m.normals = vec![[0.0; 3]; 4]);
    assert_near(zero, [128; 3], 2, "a zero normal");
}

/// The middle pixel of a quad over the whole view, at each of `times`, of `model` with a 2x1 texture of `texels` as texture 0.
fn at_times(texels: [u8; 8], model: &MaterialModel, times: &[f32]) -> Option<Vec<[u8; 4]>> {
    let ctx = context()?;
    let capacity = Capacity {
        vertices: 4,
        indices: 6,
        deltas: 0,
        skinned: 4,
        materials: 1,
    };
    let shown = times.iter().map(|&time| {
        let mut scene = Scene::new(&ctx, capacity).unwrap();
        let texture = scene.add_texture(&ctx, 2, 1, &texels, false).unwrap();
        let m = material(model.clone(), AlphaMode::Opaque);
        let m = scene.add_material(&ctx, &m, &[texture]).unwrap();
        let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
        view.light_dir = [0.0, 0.0, 1.0];
        view.time = time;
        let meshes = [quad([-3.0, 3.0], [-3.0, 3.0], 0.0, 0)];
        let pixels = render(&ctx, &mut scene, &meshes, &[m], &[], &view);
        // SAFETY: `render` waited for the GPU to finish with the scene.
        unsafe { scene.destroy(&ctx) };
        pixel(&pixels, 32, 32)
    });
    let shown = shown.collect();
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
    Some(shown)
}

/// A slot that samples one point of texture 0, whatever the surface's UV, and moves along u.
fn moving(u: f32, speed: f32) -> TextureSlot {
    TextureSlot {
        texture: 0,
        uv_set: 0,
        scale_offset: [0.0, 0.0, u, 0.5],
        scroll: [speed, 0.0],
    }
}

/// A black toon that emits `color`.
fn emitting(color: f32, gradient: Option<TextureSlot>, blink: Option<Blink>) -> MaterialModel {
    let mut m = toon([0.0, 0.0, 0.0, 1.0], [0.0; 3], 0.0);
    if let MaterialModel::Toon(t) = &mut m {
        t.emission = Some(Emission {
            color: [color; 3],
            tex: None,
            main_strength: 0.0,
            gradient,
            blink,
        });
    }
    m
}

#[test]
fn a_scrolling_texture_moves_with_time() {
    let texels = [255, 0, 0, 255, 0, 0, 255, 255];
    let m = unlit([1.0; 4], Some(moving(0.25, 0.5)));
    let Some(shown) = at_times(texels, &m, &[0.0, 1.0, 2.0]) else {
        return;
    };
    assert_near(shown[0], [255, 0, 0], 1, "at rest");
    assert_near(shown[1], [0, 0, 255], 1, "half a texture on");
    assert_near(shown[2], [255, 0, 0], 1, "a whole texture on");
}

#[test]
fn an_emission_gradient_runs_with_time() {
    // The second texel's alpha halves it.
    let texels = [200, 200, 200, 255, 200, 200, 200, 128];
    let m = emitting(1.0, Some(moving(0.0, 1.0)), None);
    let Some(shown) = at_times(texels, &m, &[0.25, 0.75, 1.25]) else {
        return;
    };
    assert_near(shown[0], [200; 3], 1, "first texel");
    assert_near(shown[1], [100; 3], 1, "second texel");
    assert_near(shown[2], [200; 3], 1, "around again");
}

#[test]
fn emission_blinks() {
    use std::f32::consts::PI;
    // The sine's top at time 0, its bottom at pi.
    let blink = |strength, hard| {
        let b = Blink {
            strength,
            hard,
            speed: 1.0,
            phase: PI / 2.0,
        };
        emitting(0.8, None, Some(b))
    };
    let white = [255; 8];
    let Some(soft) = at_times(white, &blink(0.5, false), &[0.0, PI / 2.0, PI]) else {
        return;
    };
    assert_near(soft[0], [204; 3], 1, "top");
    assert_near(soft[1], [153; 3], 1, "halfway");
    assert_near(soft[2], [102; 3], 1, "bottom, half strength");
    // At a third of pi the sine gives 0.75, which hard rounds up.
    let hard = at_times(white, &blink(1.0, true), &[PI / 3.0, PI]).unwrap();
    assert_near(hard[0], [204; 3], 1, "on");
    assert_near(hard[1], [0; 3], 1, "off");
    let still = at_times(white, &blink(0.0, false), &[PI]).unwrap();
    assert_near(still[0], [204; 3], 1, "no strength, no blink");
}
