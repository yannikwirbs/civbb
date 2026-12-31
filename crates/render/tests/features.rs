//! What a material shows over the whole view: textures and emission that move with time (ADR 0260), an emission's strength, and
//! rims, matcaps and outlines under the clamped light (ADR 0272). Skips without a Vulkan device.

use crate::common::cube;
use crate::common::{assert_near, context, material, pixel, quad, render, toon, unlit};
use civbb_format::material::{
    Accents, AlphaMode, Blink, Emission, LightClamp, Matcap, MatcapBlend, MaterialModel, Outline, Rim, TextureSlot,
    Toon,
};
use civbb_render::{Capacity, Scene, View};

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
            strength: 1.0,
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

/// A black toon under a light clamped to a half, `edit`ed.
fn dimmed(accents: Accents, edit: impl Fn(&mut Toon)) -> MaterialModel {
    let mut m = toon([0.0, 0.0, 0.0, 1.0], [0.0; 3], 0.0);
    if let MaterialModel::Toon(t) = &mut m {
        t.light_clamp = Some(LightClamp {
            min: 0.5,
            max: 0.5,
            accents,
        });
        edit(t);
    }
    m
}

/// lilToon's `_RimEnableLighting` and `_MatCapEnableLighting`: 0 shows them as they are, 1 times the light.
#[test]
fn rims_and_matcaps_take_the_light_as_far_as_their_accents_say() {
    let matcap = |blend| Matcap {
        tex: Some(moving(0.25, 0.0)),
        strength: 1.0,
        blend,
        color: [1.0; 3],
        mask_tex: None,
        emission: 0.0,
    };
    let add = |t: &mut Toon| t.matcaps = vec![matcap(MatcapBlend::Add)];
    let multiply = |t: &mut Toon| {
        (t.base_color, t.shade_color) = ([1.0; 4], [1.0; 3]);
        t.matcaps = vec![matcap(MatcapBlend::Multiply)];
    };
    // Border 0 and blur 0: the ramp is full wherever the fresnel term is above 0.
    let rim = |t: &mut Toon| {
        t.rim = Some(Rim {
            color: [1.0; 3],
            power: 0.01,
            border: 0.0,
            blur: 0.0,
            shadow_mask: 0.0,
            main_strength: 0.0,
        });
    };
    let of = |rim, matcap| Accents {
        rim,
        matcap,
        outline: 0.0,
    };
    type Edit<'a> = &'a dyn Fn(&mut Toon);
    let edits: [(&str, Edit, Accents, u8); 8] = [
        ("an unlit matcap", &add, of(1.0, 0.0), 255),
        ("a lit matcap", &add, of(0.0, 1.0), 128),
        ("a matcap lit by half", &add, of(0.0, 0.5), 191),
        ("a multiplying matcap", &multiply, of(1.0, 0.0), 128),
        ("a lit multiplying matcap", &multiply, of(0.0, 1.0), 64),
        ("no rim", &|_| {}, of(1.0, 1.0), 0),
        ("an unlit rim", &rim, of(0.0, 1.0), 255),
        ("a lit rim", &rim, of(1.0, 0.0), 128),
    ];
    for (what, edit, accents, want) in edits {
        let Some(shown) = at_times([255; 8], &dimmed(accents, edit), &[0.0]) else {
            return;
        };
        assert_near(shown[0], [want; 3], 1, what);
    }
}

#[test]
fn outlines_take_the_light_as_far_as_their_accent_says() {
    let Some(ctx) = context() else { return };
    for (outline, want) in [(0.0, 255), (1.0, 128)] {
        let accents = Accents {
            outline,
            ..Accents::default()
        };
        let model = dimmed(accents, |t| {
            t.outline = Some(Outline {
                width: 0.3,
                color: [1.0; 3],
                width_tex: None,
                tex: None,
            });
        });
        let capacity = Capacity {
            vertices: 8,
            indices: 36,
            deltas: 0,
            skinned: 8,
            materials: 1,
        };
        let mut scene = Scene::new(&ctx, capacity).unwrap();
        let m = scene
            .add_material(&ctx, &material(model, AlphaMode::Opaque), &[])
            .unwrap();
        let mut view = View::look_at([0.0, 0.0, 2.0], [0.0; 3], std::f32::consts::FRAC_PI_2, 1.0, 0.1);
        view.light_dir = [0.0, 0.0, 1.0];
        let pixels = render(&ctx, &mut scene, &[cube(0.5)], &[m], &[], &view);
        assert_near(pixel(&pixels, 46, 32), [want; 3], 1, "right of the cube's face");
        // SAFETY: `render` waited for the GPU to finish with the scene.
        unsafe { scene.destroy(&ctx) };
    }
    assert_eq!(ctx.validation_errors(), 0, "validation reported errors (see stderr)");
}

#[test]
fn an_emission_glows_by_its_strength() {
    for (strength, want) in [(0.0, 0), (0.5, 64), (1.0, 128)] {
        let mut m = emitting(0.5, None, None);
        if let MaterialModel::Toon(t) = &mut m {
            t.emission.as_mut().unwrap().strength = strength;
        }
        let Some(shown) = at_times([255; 8], &m, &[0.0]) else {
            return;
        };
        assert_near(shown[0], [want; 3], 1, "the emission");
    }
}
