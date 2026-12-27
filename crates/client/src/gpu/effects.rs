//! The view effects' pass (ADR 0253), made for the target's size while the snapshots have a look, and gone with it.

use civbb_render::{Error, LookPass, Renderer, Result};

use super::{Built, Gpu, Retired};
use crate::extract::Snapshot;

/// Keeps `b`'s pass in step with `snapshot`'s look. Without memory for it the frames are drawn without effects (ADR
/// 0180), and it is not tried again before the look has been off.
pub(super) fn sync(b: &mut Built, renderer: &Renderer, snapshot: &Snapshot) -> Result<()> {
    let on = !snapshot.look.is_none();
    b.effects_short &= on;
    // Made for the target's size; the first frame of a window has none yet.
    let size = renderer.extent().filter(|_| on && !b.effects_short);
    if b.effects.as_ref().map(LookPass::target) == size {
        return Ok(());
    }
    let old = b.effects.take().map(|p| (renderer.submitted(), Retired::Effects(p)));
    b.retired.extend(old);
    let Some(size) = size else { return Ok(()) };
    match LookPass::new(renderer.context(), b.forward.output(), size) {
        Ok(p) => b.effects = Some(p),
        Err(Error::Memory(e)) => {
            eprintln!("no view effects: {e}");
            b.effects_short = true;
        }
        Err(e) => return Err(e),
    }
    Ok(())
}

impl Gpu {
    /// Whether it holds the effects' image.
    #[cfg(test)]
    pub(crate) fn effects(&self) -> bool {
        self.built.as_ref().is_some_and(|b| b.effects.is_some())
    }
}

#[cfg(test)]
mod tests {
    use civbb_render::Look;
    use civbb_ui::draw::{DrawList, Texture};

    use super::super::tests::{at, end, package, renderer, runtime};
    use super::super::{Scratch, draw};
    use super::*;
    use crate::effects::Effects;
    use crate::package::Package;
    use crate::toys::Picture;

    fn strong() -> Effects {
        Effects(Look {
            hue: 0.5,
            edges: 1.0,
            blocks: 0.1,
            ..Look::default()
        })
    }

    #[test]
    fn effects_change_the_scene_and_not_the_ui() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        runtime.spawn_package(&package(0), 0, true, at(0.0));
        // An opaque rectangle over the upper left corner, in window pixels.
        let mut list = DrawList::default();
        list.rect(
            [0.0; 2],
            [16.0; 2],
            [0.0; 2],
            [1.0; 2],
            [0.2, 0.6, 0.9, 1.0],
            Texture::None,
        );
        let images = [Effects::default(), strong()].map(|effects| {
            runtime.world.insert_resource(effects);
            runtime.step(0.0);
            let mut snapshot = runtime.world.resource_mut::<Snapshot>();
            snapshot.overlay.list.clone_from(&list);
            draw(&mut renderer, &mut gpu, &snapshot, &mut scratch).unwrap();
            renderer.read_last().unwrap()
        });
        let same = |x: usize, y: usize| images[0][(y * 64 + x) * 4..][..3] == images[1][(y * 64 + x) * 4..][..3];
        assert!((0..16).all(|y| (0..16).all(|x| same(x, y))), "the UI changed");
        let changed = (0..64 * 64).filter(|i| !same(i % 64, i / 64)).count();
        assert!(changed > 100, "{changed} pixels changed");
        end(&renderer, gpu);
    }

    #[test]
    fn an_items_image_lies_over_the_scene_and_under_the_ui() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        let textured = runtime.spawn_package(&package(0), 0, true, at(0.0));
        // Its texture is missing, so its slot is `NONE`.
        let bare = Package::new(package(0).avatar.clone(), vec![None]);
        let bare = runtime.spawn_package(&bare, 1, true, at(10.0));
        // An opaque rectangle in the middle, in window pixels.
        let mut list = DrawList::default();
        list.rect(
            [24.0; 2],
            [40.0; 2],
            [0.0; 2],
            [1.0; 2],
            [0.2, 0.6, 0.9, 1.0],
            Texture::None,
        );
        let picture = |island: u64, texture| Picture {
            island,
            texture,
            opacity: 0.5,
            radius: 0.4,
            turn: 0.25,
            level: 0.0,
        };
        let textured = textured.to_bits();
        let images = [
            None,
            Some(picture(textured, 0)),
            Some(picture(bare.to_bits(), 0)),
            Some(picture(textured, 1)),
            Some(picture(u64::MAX, 0)),
        ]
        .map(|image| {
            runtime.step(0.0);
            let mut snapshot = runtime.world.resource_mut::<Snapshot>();
            snapshot.overlay.list.clone_from(&list);
            snapshot.overlay.image = image;
            draw(&mut renderer, &mut gpu, &snapshot, &mut scratch).unwrap();
            renderer.read_last().unwrap()
        });
        let same =
            |i: usize, x: usize, y: usize| images[0][(y * 64 + x) * 4..][..3] == images[i][(y * 64 + x) * 4..][..3];
        assert!((24..40).all(|y| (24..40).all(|x| same(1, x, y))), "the UI is on top");
        let changed = (0..64 * 64).filter(|i| !same(1, i % 64, i / 64)).count();
        assert!(changed > 100, "{changed} pixels changed");
        for nothing in 2..5 {
            assert!(images[nothing] == images[0], "{nothing}");
        }
        end(&renderer, gpu);
    }

    #[test]
    fn without_a_look_nothing_is_made_for_it() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 4, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        runtime.spawn_package(&package(0), 0, true, at(0.0));
        let mut frame = |gpu: &mut Gpu, effects: Effects| {
            runtime.world.insert_resource(effects);
            runtime.step(0.0);
            let snapshot = runtime.world.resource::<Snapshot>();
            draw(&mut renderer, gpu, snapshot, &mut scratch).unwrap();
            renderer.read_last().unwrap()
        };
        let before = frame(&mut gpu, Effects::default());
        assert!(!gpu.effects());
        let with = frame(&mut gpu, strong());
        assert!(gpu.effects() && with != before);
        let after = frame(&mut gpu, Effects::default());
        assert!(!gpu.effects() && after == before);
        end(&renderer, gpu);
    }

    /// Without memory for the image the frame is drawn as without effects, and they come once they were off.
    #[test]
    fn without_memory_the_frame_is_drawn_without_effects() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut scratch = Scratch::default();
        let mut runtime = runtime();
        runtime.spawn_package(&package(0), 0, true, at(0.0));
        let mut frame = |gpu: &mut Gpu, effects: Effects, limit: bool| {
            runtime.world.insert_resource(effects);
            runtime.step(0.0);
            let snapshot = runtime.world.resource::<Snapshot>();
            let used = renderer.context().memory();
            renderer.context().limit_memory(if limit { used } else { u64::MAX });
            draw(&mut renderer, gpu, snapshot, &mut scratch).unwrap();
            renderer.context().limit_memory(u64::MAX);
            renderer.read_last().unwrap()
        };
        let before = frame(&mut gpu, Effects::default(), false);
        for limit in [true, false] {
            assert!(frame(&mut gpu, strong(), limit) == before);
            assert!(!gpu.effects());
        }
        frame(&mut gpu, Effects::default(), false);
        assert!(frame(&mut gpu, strong(), false) != before);
        assert!(gpu.effects());
        end(&renderer, gpu);
    }
}
