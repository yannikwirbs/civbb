//! The world's mirror (design doc §6, ADR 0174): one rectangle that the player switches on and off (M, or the menu's
//! locomotion page), handed to the renderer with each snapshot while it is on.

use bevy_ecs::prelude::*;
use civbb_render::Surface;
use serde::{Deserialize, Serialize};

use crate::view::Orbit;

/// A camera looking into the mirror.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Faced {
    /// From 3 m up behind the avatars, over their heads: it sees everyone twice.
    Over,
    /// A person 1.5 m before it, the avatars behind them: it fills the view.
    Near,
}

/// The world's mirror; the resource is there only where the world has one.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Mirror {
    /// Where it is.
    pub surface: Surface,
    /// Whether it shows anything; off, it is not there and costs nothing.
    pub on: bool,
    /// Where the viewer's camera starts for measuring what it costs; `None`: where it does without a mirror.
    pub faced: Option<Faced>,
}

/// The test world's mirror (ADR 0174), as `--mirror` asks for it.
pub fn test_mirror(asked: Option<(bool, Faced)>) -> Mirror {
    let [center, right, up] = civbb_corpus::world::MIRROR;
    Mirror {
        surface: Surface { center, right, up },
        on: asked.is_some_and(|(on, _)| on),
        faced: asked.map(|(_, from)| from),
    }
}

impl Mirror {
    /// Switches it on or off.
    pub fn toggle(&mut self) {
        self.on = !self.on;
    }

    /// The camera at `from`, with avatars standing from z 0 back to `last`.
    pub(crate) fn camera(&self, from: Faced, last: f32) -> Orbit {
        let [x, _, z] = self.surface.center;
        let (eye, target, distance) = match from {
            Faced::Over => (3.0, 1.2, z - last + 2.0),
            Faced::Near => (1.5, 1.5, 1.5),
        };
        Orbit {
            target: [x, target, z],
            yaw: std::f32::consts::PI,
            pitch: ((eye - target) / distance).asin(),
            distance,
        }
    }
}

#[cfg(test)]
mod tests {
    use civbb_core::math::Pose;
    use civbb_corpus::{generate, lean};
    use civbb_format::BlobId;
    use civbb_format::material::{
        AlphaMode, ColorSpace, ImageFormat, Matcap, MatcapBlend, MaterialModel, Outline, Rim, Texture, TextureSlot,
    };
    use civbb_format::math::Vec3;
    use civbb_render::{Error, External, HEADLESS_FORMAT, Renderer, Use, View, vk};

    use super::*;
    use crate::extract::{Camera, Seen, Snapshot};
    use crate::frame::Runtime;
    use crate::gpu::{Gpu, Scratch, draw, draw_views};
    use crate::package::{Handle, Package};
    use crate::view::{Texels, TextureImage};

    const SIZE: u32 = 512;
    /// The mirror's plane is z = 3 and it faces -Z; the avatar stands at the origin facing it.
    const Z: f32 = 3.0;

    /// A mirror `half` metres from its middle to each edge.
    fn mirror(half: [f32; 2]) -> Option<Mirror> {
        Some(Mirror {
            surface: Surface {
                center: [0.0, 1.0, Z],
                right: [-half[0], 0.0, 0.0],
                up: [0.0, half[1], 0.0],
            },
            on: true,
            faced: None,
        })
    }

    /// Larger than any view here.
    const WHOLE: [f32; 2] = [50.0, 50.0];

    /// The lean avatar with what depends on the eye or on the triangles' winding: a rim, a matcap that differs left
    /// from right and top from bottom, outlines, and one material half transparent.
    fn dressed() -> Handle {
        let mut avatar = generate(&lean());
        avatar.textures = vec![Texture {
            name: "matcap".into(),
            format: ImageFormat::Png,
            color_space: ColorSpace::Srgb,
            blob: BlobId([1; 32]),
        }];
        let count = avatar.materials.len();
        for (i, m) in avatar.materials.iter_mut().enumerate() {
            let MaterialModel::Toon(t) = &mut m.model else { continue };
            (t.base_color, t.shade_color) = ([0.05, 0.05, 0.05, 1.0], [0.0; 3]);
            t.rim = Some(Rim {
                color: [0.0, 0.0, 0.6],
                power: 2.0,
                border: 0.5,
                blur: 1.0,
                shadow_mask: 0.0,
                main_strength: 0.0,
            });
            t.matcaps = vec![Matcap {
                tex: Some(TextureSlot {
                    texture: 0,
                    uv_set: 0,
                    scale_offset: [1.0, 1.0, 0.0, 0.0],
                    scroll: [0.0; 2],
                }),
                strength: 1.0,
                blend: MatcapBlend::Add,
                color: [1.0; 3],
                mask_tex: None,
                emission: 0.0,
            }];
            t.outline = Some(Outline {
                width: 0.01,
                color: [1.0, 0.0, 0.0],
                width_tex: None,
                tex: None,
            });
            if i + 1 == count {
                m.alpha = AlphaMode::Blend { writes_depth: false };
                t.base_color[3] = 0.5;
            }
        }
        let rgba = (0..64u32).flat_map(|i| [(i % 8 * 36) as u8, (i / 8 * 36) as u8, 0, 255]);
        let image = TextureImage {
            width: 8,
            height: 8,
            texels: Texels::Rgba8(rgba.collect()),
        };
        Package::new(avatar, vec![Some(image)])
    }

    struct Rig {
        renderer: Renderer,
        gpu: Gpu,
        runtime: Runtime,
        package: Handle,
    }

    impl Rig {
        /// The avatar at `origin`, seen by `camera` (eye and target); `None` without a device.
        fn new(msaa: u32, camera: [Vec3; 2], origin: Pose) -> Option<Self> {
            let renderer = match Renderer::headless(cfg!(debug_assertions), SIZE, SIZE) {
                Ok(r) => r,
                Err(e @ (Error::Load(_) | Error::NoDevice)) => {
                    eprintln!("skipped: {e}");
                    return None;
                }
                Err(e) => panic!("{e}"),
            };
            let gpu = Gpu::new(&renderer, msaa, 1);
            let mut runtime = Runtime::default();
            runtime.extract_to_snapshot();
            let package = dressed();
            runtime.spawn_package(&package, 0, true, origin);
            let mut rig = Rig {
                renderer,
                gpu,
                runtime,
                package,
            };
            rig.look(camera);
            Some(rig)
        }

        fn look(&mut self, [eye, target]: [Vec3; 2]) {
            self.runtime.world.insert_resource(Camera {
                eye,
                target,
                fov_y: 0.9,
                ..Camera::default()
            });
        }

        /// A frame without time passing, with `mirror`: its BGRA pixels, draws and skinned meshes.
        fn frame(&mut self, mirror: Option<Mirror>) -> (Vec<u8>, (usize, usize)) {
            match mirror {
                Some(m) => self.runtime.world.insert_resource(m),
                None => _ = self.runtime.world.remove_resource::<Mirror>(),
            }
            self.runtime.step(0.0);
            let snapshot = self.runtime.world.resource::<Snapshot>();
            let counts = draw(&mut self.renderer, &mut self.gpu, snapshot, &mut Scratch::default());
            let counts = counts.unwrap().expect("offscreen frames are never skipped");
            (self.renderer.read_last().unwrap(), counts)
        }

        fn end(self) {
            // SAFETY: after the wait nothing is in flight.
            unsafe {
                self.renderer.context().device().device_wait_idle().unwrap();
                self.gpu.destroy(&self.renderer);
            }
            assert_eq!(self.renderer.context().validation_errors(), 0);
        }
    }

    /// `p` behind the mirror's plane.
    fn behind([x, y, z]: Vec3) -> Vec3 {
        [x, y, 2.0 * Z - z]
    }

    /// `image` with left and right swapped.
    fn flipped(image: &[u8]) -> Vec<u8> {
        let rows = image.chunks((SIZE * 4) as usize);
        rows.flat_map(|r| r.as_chunks::<4>().0.iter().rev().flatten().copied())
            .collect()
    }

    /// Pixels brighter than the black background.
    fn covered(image: &[u8]) -> usize {
        let bright = |p: &&[u8; 4]| p[..3].iter().any(|&c| c > 8);
        image.as_chunks::<4>().0.iter().filter(bright).count()
    }

    /// The median difference, of 255, over the blocks of 4 by 4 pixels that either image covers: blocks and the median,
    /// so that edges count for little.
    fn apart(a: &[u8], b: &[u8]) -> f64 {
        let blocks = |image: &[u8]| {
            let side = SIZE as usize / 4;
            let mut sums = vec![[0.0f64; 3]; side * side];
            for (i, p) in image.as_chunks::<4>().0.iter().enumerate() {
                let block = &mut sums[i / SIZE as usize / 4 * side + i % SIZE as usize / 4];
                (0..3).for_each(|k| block[k] += f64::from(p[k]) / 16.0);
            }
            sums
        };
        let mut all = Vec::new();
        for (p, q) in blocks(a).iter().zip(&blocks(b)) {
            if p.iter().chain(q).any(|&c| c > 8.0) {
                all.push((0..3).map(|k| (p[k] - q[k]).abs()).sum::<f64>() / 3.0);
            }
        }
        all.sort_by(f64::total_cmp);
        all[all.len() / 2]
    }

    /// From before the avatar, looking away from it into the mirror, off to one side.
    const AWAY: [Vec3; 2] = [[0.5, 1.2, 1.8], [0.2, 0.9, 2.0 * Z]];

    /// The avatar behind the viewer shows in the mirror as an ordinary camera at the mirrored eye sees it, left and
    /// right swapped: shape, winding, rim, matcap, outlines and blending. What stands behind the mirror does not show.
    #[test]
    fn the_mirror_shows_the_avatar_behind_the_viewer() {
        for msaa in [1, 4] {
            let Some(mut rig) = Rig::new(msaa, AWAY, Pose::IDENTITY) else {
                return;
            };
            let (nothing, counts) = rig.frame(None);
            assert_eq!(
                (covered(&nothing), counts),
                (0, (0, 0)),
                "the avatar is out of the view"
            );

            rig.look(AWAY.map(behind));
            let (reference, once) = rig.frame(None);
            let reference = flipped(&reference);
            assert!(covered(&reference) > 2000, "{}", covered(&reference));

            // Between the mirrored eye and the mirror: it would hide the avatar.
            let package = rig.package.clone();
            let place = Pose {
                pos: [0.4, 0.0, Z + 0.5],
                ..Pose::IDENTITY
            };
            let blocker = rig.runtime.spawn_package(&package, 1, false, place);
            rig.look(AWAY.map(behind));
            assert!(
                apart(&flipped(&rig.frame(None).0), &reference) > 20.0,
                "it is in the way"
            );
            rig.look(AWAY);
            assert!(covered(&rig.frame(None).0) > 0, "the viewer sees it without the mirror");
            let (image, _) = rig.frame(mirror(WHOLE));
            let (d, unflipped) = (apart(&image, &reference), apart(&image, &flipped(&reference)));
            // Shaded from the viewer's own eye instead, it is 13 and 12 apart.
            let most = if msaa == 1 { 10.0 } else { 8.0 };
            assert!(d < most && unflipped > 4.0 * d, "{msaa}x: {d} and {unflipped} of 255");

            // A smaller mirror is a window onto the same image.
            assert!(rig.runtime.despawn(blocker));
            let (whole, all) = rig.frame(mirror(WHOLE));
            let mut small = mirror([0.12, 0.2]);
            small.iter_mut().for_each(|m| m.surface.center = [0.38, 1.15, Z]);
            let (part, _) = rig.frame(small);
            let shown = |p: &[u8; 4]| p[..3].iter().any(|&c| c > 8);
            let (p, w) = (part.as_chunks::<4>().0, whole.as_chunks::<4>().0);
            let (mut same, mut cut) = (0, 0);
            for (p, w) in p.iter().zip(w).filter(|(_, w)| shown(w)) {
                same += usize::from(p == w);
                cut += usize::from(!shown(p));
            }
            let total = covered(&whole);
            assert!(
                same > total / 10 && cut > total / 10,
                "{same} same, {cut} cut of {total}"
            );
            assert!(total - same - cut < total / 20, "{} neither", total - same - cut);
            assert_eq!(all, once, "drawn and skinned for the mirror alone");
            rig.end();
        }
    }

    /// The mirror's image has the view's resolution (ADR 0325): pixel by pixel it is what the mirrored eye sees.
    #[test]
    fn the_mirror_is_as_sharp_as_the_view() {
        let Some(mut rig) = Rig::new(4, AWAY.map(behind), Pose::IDENTITY) else {
            return;
        };
        let reference = flipped(&rig.frame(None).0);
        rig.look(AWAY);
        let image = rig.frame(mirror(WHOLE)).0;
        rig.end();
        let (mut all, mut off) = (0, 0);
        for (p, q) in image.as_chunks::<4>().0.iter().zip(reference.as_chunks::<4>().0) {
            if p[..3].iter().chain(&q[..3]).all(|&c| c <= 8) {
                continue;
            }
            all += 1;
            off += usize::from((0..3).any(|k| p[k].abs_diff(q[k]) > 16));
        }
        assert!(all > 2000, "{all} covered");
        assert!(off * 50 <= all, "{off} of {all} pixels differ");
    }

    /// From behind the mirror, past it or with it switched off, the frame is the one without it: the same pixels,
    /// draws and skinned meshes; off, its image is gone too.
    #[test]
    fn a_mirror_nobody_sees_is_not_drawn() {
        let front = [[0.3, 1.2, 2.5], [0.0, 1.0, 0.0]];
        let Some(mut rig) = Rig::new(4, front, Pose::IDENTITY) else {
            return;
        };
        let (_, (once, _)) = rig.frame(None);
        for (camera, what) in [
            (front, "looking away from it"),
            ([[0.3, 1.2, 5.0], [0.0, 1.0, 0.0]], "from behind"),
            ([[0.3, 1.2, 2.5], [-9.0, 1.0, -2.0]], "past its edge"),
        ] {
            rig.look(camera);
            let without = rig.frame(None);
            assert!(!rig.gpu.mirrors());
            let with = rig.frame(mirror([1.0, 1.0]));
            assert!(rig.gpu.mirrors());
            assert!(with == without, "{what}: {:?}, {:?}", with.1, without.1);
        }
        // Someone who sees the avatar and the mirror has it twice, skinned once.
        rig.look([[1.0, 1.4, -2.5], [0.0, 1.0, Z]]);
        let off = rig.frame(mirror([2.0, 1.0]).map(|m| Mirror { on: false, ..m }));
        assert!(!rig.gpu.mirrors() && off.1.0 == once);
        let on = rig.frame(mirror([2.0, 1.0]));
        assert_eq!(on.1, (2 * off.1.0, off.1.1));
        assert!(on.0 != off.0);
        rig.end();
    }

    /// In first person the avatar has no head for its player's eyes and one in the mirror; switching the mirror off
    /// drops the second copy.
    #[test]
    fn the_players_head_is_in_the_mirror() {
        let Some(mut rig) = Rig::new(4, AWAY, Pose::IDENTITY) else {
            return;
        };
        let whole = rig.frame(mirror(WHOLE)).0;
        rig.runtime.island_mut(0).hide_head = true;
        let hidden = rig.frame(mirror(WHOLE)).0;
        assert!(whole == hidden, "{} of 255 apart", apart(&whole, &hidden));
        let seen: Vec<Seen> = (rig.runtime.world.resource::<Snapshot>().islands.iter())
            .map(|i| i.seen)
            .collect();
        assert_eq!(seen, [Seen::Directly, Seen::InMirror]);

        // Seen directly beside the mirror, the head stays hidden, as without one.
        rig.look([[0.0, 1.4, 2.0], [0.0, 1.2, 0.0]]);
        let headless = rig.frame(None).0;
        assert!(headless == rig.frame(mirror(WHOLE)).0);
        rig.runtime.island_mut(0).hide_head = false;
        assert!(
            covered(&rig.frame(None).0) > covered(&headless) + 100,
            "the head shows again"
        );
        assert_eq!(rig.runtime.world.resource::<Snapshot>().islands.len(), 1);
        rig.end();
    }

    #[test]
    fn outlines_follow_the_avatars_size() {
        let mut built = 0;
        for scale in [1.0, 0.25, 4.0] {
            let origin = Pose {
                scale,
                ..Pose::IDENTITY
            };
            let camera = [[0.0, 1.0, 2.5], [0.0, 1.0, 0.0]].map(|p: Vec3| p.map(|v| v * scale));
            let Some(mut rig) = Rig::new(1, camera, origin) else {
                return;
            };
            let image = rig.frame(None).0;
            rig.end();
            // The outline's own colour, unlit: red in BGRA.
            let red = (image.as_chunks::<4>().0.iter())
                .filter(|p| p[..3] == [0, 0, 255])
                .count();
            if scale == 1.0 {
                assert!(red > 500, "{red} outline pixels");
                built = red;
            }
            assert!(
                red.abs_diff(built) * 20 <= built,
                "size {scale}: {red} outline pixels, {built} as built"
            );
        }
    }

    /// By multiview, each eye has its own reflection: each layer is what that eye alone sees.
    #[test]
    fn each_eye_has_its_own_reflection() {
        for msaa in [1, 4] {
            let Some(mut rig) = Rig::new(msaa, AWAY, Pose::IDENTITY) else {
                return;
            };
            rig.frame(mirror([1.0, 0.8]));
            let snapshot = rig.runtime.world.resource::<Snapshot>();
            let eyes = [0.468, 0.532].map(|x| {
                // Turned round to the mirror, with the lopsided field of view of a headset's left or right eye.
                let out = if x < 0.5 { 0.9 } else { 0.7 };
                View::eye([x, 1.2, 1.5], [0.0, 1.0, 0.0, 0.0], [-out, 1.6 - out, 0.8, -0.7], 0.05)
            });
            let context = civbb_render::Context::headless(cfg!(debug_assertions)).unwrap();
            let mut renderer = Renderer::external(context, HEADLESS_FORMAT, SIZE, SIZE).unwrap();
            let mut show = |views: &[View]| {
                let layers = views.len() as u32;
                let info = vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(HEADLESS_FORMAT)
                    .extent(vk::Extent3D {
                        width: SIZE,
                        height: SIZE,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(layers)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC);
                let ctx = renderer.context();
                let image = (ctx.create_image("eyes", &info, vk::ImageAspectFlags::COLOR)).unwrap();
                let into = External {
                    image: image.handle,
                    view: image.view,
                    layers,
                    last: Use::TransferSrc,
                };
                let mut gpu = Gpu::new(&renderer, msaa, layers);
                let scratch = &mut Scratch::default();
                draw_views(&mut renderer, &mut gpu, snapshot, scratch, views, Some(into), None).unwrap();
                let ctx = renderer.context();
                let texels = ctx.read_image(image.handle, SIZE, SIZE, layers).unwrap();
                // SAFETY: after the wait nothing is in flight.
                unsafe {
                    ctx.device().device_wait_idle().unwrap();
                    gpu.destroy(&renderer);
                    ctx.destroy_image(image);
                }
                texels
            };
            let both = show(&eyes);
            let (left, right) = both.split_at((SIZE * SIZE * 4) as usize);
            assert!(covered(left) > 300 && covered(right) > 300);
            assert!(apart(left, right) > 5.0, "the eyes see it from different places");
            for (eye, layer) in eyes.iter().zip([left, right]) {
                let alone = show(std::slice::from_ref(eye));
                assert!(alone == layer, "{msaa}x: {} of 255 apart", apart(&alone, layer));
            }
            assert_eq!(renderer.context().validation_errors(), 0);
            rig.end();
        }
    }
}
