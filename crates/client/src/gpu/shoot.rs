//! Draws the last frame's snapshot again, once per shot, and reads back the picture and what each of its pixels shows
//! (ADR 0314).

use std::collections::HashMap;

use civbb_render::{Error, Renderer, Result, View};

use super::draw::{How, draw_with};
use super::{Gpu, NEAR, Scratch, draw};
use crate::extract::{Seen, Snapshot};
use crate::view::{Numbered, Shot};

/// A shot as the render thread took it.
pub(crate) struct Raw {
    /// As the target has them.
    pub(crate) pixels: Vec<u8>,
    pub(crate) mask: Option<Numbered>,
}

/// Takes `shots` of `snapshot`, the last one drawn, and then draws it as it was again, so that the target shows the
/// frame's own picture. Only for an offscreen renderer.
pub(crate) fn shoot(
    renderer: &mut Renderer,
    gpu: &mut Gpu,
    snapshot: &Snapshot,
    shots: &[Shot],
    s: &mut Scratch,
) -> Result<Vec<Raw>> {
    let skipped = || Error::Target("a shot's frame was skipped".into());
    let mut taken = Vec::with_capacity(shots.len());
    for shot in shots {
        let camera = shot.camera.unwrap_or(snapshot.camera);
        let extent = renderer.extent().unwrap_or_default();
        let aspect = extent.width.max(1) as f32 / extent.height.max(1) as f32;
        let view = View::look_at(camera.eye, camera.target, camera.fov_y, aspect, NEAR);
        let how = How {
            outside: shot.camera.is_some(),
            marks: shot.mask,
            ..How::default()
        };
        draw_with(renderer, gpu, snapshot, s, &[view], &how)?.ok_or_else(skipped)?;
        let pixels = renderer.read_last()?;
        // Read before the next draw: every shot uses the one image of numbers.
        let mask = shot.mask.then(|| numbered(renderer, gpu, snapshot, s)).transpose()?;
        taken.push(Raw { pixels, mask });
    }
    draw(renderer, gpu, snapshot, s)?.ok_or_else(skipped)?;
    Ok(taken)
}

/// What the numbers of the draw just made stand for: `n` is `s`'s draw `n - 1`.
fn numbered(renderer: &Renderer, gpu: &Gpu, snapshot: &Snapshot, s: &Scratch) -> Result<Numbered> {
    let b = gpu.built.as_ref().expect("just drawn");
    let marks = b.marks.as_ref().expect("made by the draw");
    let mut pixels = marks.read(renderer.context())?;
    // By a skinned mesh's first vertex, which no two share: its entry and which mesh it is.
    let mut meshes = HashMap::new();
    for entry in &snapshot.islands {
        if let Some(instance) = b.instances.get(&entry.key) {
            for (m, mesh) in instance.meshes.iter().enumerate() {
                meshes.insert(mesh.base(), (entry, instance, m));
            }
        }
    }
    let mut parts: Vec<(u64, u32, u32)> = Vec::new();
    // By draw, its part's number, once it is seen.
    let mut of_draw = vec![0; s.draws().len()];
    for pixel in pixels.iter_mut().filter(|p| **p != 0) {
        let k = *pixel as usize - 1;
        if of_draw[k] == 0 {
            let draw = &s.draws()[k];
            let &(entry, instance, m) = meshes.get(&draw.skinned).expect("a draw of an instance");
            let mesh = &b.uploads[&instance.package].meshes[m];
            let submesh = mesh.submesh_of(draw).expect("a draw of the mesh");
            let slot = entry.slots[m].get(submesh).copied();
            let material = slot.unwrap_or(mesh.submeshes()[submesh].material);
            // A mirror's second entry is under the complement of the island's key.
            let key = match entry.seen {
                Seen::InMirror => !entry.key,
                _ => entry.key,
            };
            let part = (key, m as u32, material);
            let at = parts.iter().position(|&p| p == part).unwrap_or_else(|| {
                parts.push(part);
                parts.len() - 1
            });
            of_draw[k] = at as u32 + 1;
        }
        *pixel = of_draw[k];
    }
    Ok(Numbered { parts, pixels })
}

#[cfg(test)]
mod tests {
    use civbb_render::Look;

    use super::super::tests::{at, end, package, renderer, runtime};
    use super::*;
    use crate::effects::Effects;
    use crate::extract::Camera;
    use crate::talking::Talker;

    /// One shot of `snapshot`.
    fn take(renderer: &mut Renderer, gpu: &mut Gpu, snapshot: &Snapshot, shot: Shot) -> Raw {
        let mut taken = shoot(renderer, gpu, snapshot, &[shot], &mut Scratch::default()).unwrap();
        taken.pop().expect("one shot")
    }

    /// The default camera, a little to the side.
    fn other() -> Camera {
        let mut camera = Camera::default();
        camera.eye[0] += 0.5;
        camera
    }

    #[test]
    fn other_cameras_see_no_marks_and_effects() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut runtime = runtime();
        runtime.spawn_package(&package(1), 0, true, at(0.0));
        runtime.step(0.0);
        let shot = |camera| Shot { camera, mask: false };
        let plain = |renderer: &mut Renderer, gpu: &mut Gpu, runtime: &crate::frame::Runtime, camera| {
            take(renderer, gpu, runtime.world.resource::<Snapshot>(), shot(camera)).pixels
        };
        let other_before = plain(&mut renderer, &mut gpu, &runtime, Some(other()));
        let own_before = plain(&mut renderer, &mut gpu, &runtime, None);

        let mut snapshot = runtime.world.resource_mut::<Snapshot>();
        let eye = snapshot.camera.eye;
        let ways = [eye, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        snapshot.overlay.talkers = vec![Talker::above([0.3, 1.0, 0.0], 1.0, ways, true)];
        snapshot.look = Effects(Look {
            grey: 1.0,
            ..Look::default()
        })
        .0;
        assert!(plain(&mut renderer, &mut gpu, &runtime, Some(other())) == other_before);
        assert!(plain(&mut renderer, &mut gpu, &runtime, None) != own_before);
        end(&renderer, gpu);
    }

    #[test]
    fn animated_slots_name_the_material_shown() {
        let Some(mut renderer) = renderer() else { return };
        let mut gpu = Gpu::new(&renderer, 1, 1);
        let mut runtime = runtime();
        let p = package(1);
        runtime.spawn_package(&p, 0, true, at(0.0));
        runtime.step(0.0);
        let shot = Shot {
            camera: None,
            mask: true,
        };
        let parts = |renderer: &mut Renderer, gpu: &mut Gpu, runtime: &crate::frame::Runtime| {
            let taken = take(renderer, gpu, runtime.world.resource::<Snapshot>(), shot);
            taken.mask.unwrap().parts
        };
        let before = parts(&mut renderer, &mut gpu, &runtime);
        // A mesh that is seen, its first submesh given another material.
        let (_, mesh, shown) = before[0];
        let other = (0..p.avatar.materials.len() as u32).find(|&m| m != shown).unwrap();
        let submeshes = p.avatar.meshes[mesh as usize].submeshes.len();
        let mut snapshot = runtime.world.resource_mut::<Snapshot>();
        snapshot.islands[0].slots[mesh as usize] = vec![other; submeshes];
        let after = parts(&mut renderer, &mut gpu, &runtime);
        let of_mesh =
            |parts: &[(u64, u32, u32)]| -> Vec<u32> { parts.iter().filter(|p| p.1 == mesh).map(|p| p.2).collect() };
        assert!(of_mesh(&before).contains(&shown));
        assert_eq!(of_mesh(&after), [other]);
        end(&renderer, gpu);
    }
}
