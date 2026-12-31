//! Other cameras of a driven run's last frame and what their pixels show (ADR 0314). Skips without a graphics device.

use civbb_client::Island;
use civbb_client::extract::Camera;
use civbb_client::player::View;
use civbb_client::scripts::test_world;
use civbb_client::view::{Mask, Shot, Stage, Taken};
use civbb_format::Document;

use crate::drive::{SIZE, avatar, config, driven};

type Vec3 = [f32; 3];

fn camera(eye: Vec3, target: Vec3) -> Camera {
    Camera {
        eye,
        target,
        fov_y: 1.0,
        ..Camera::default()
    }
}

fn shot(camera: Camera) -> Shot {
    Shot {
        camera: Some(camera),
        mask: true,
    }
}

/// The pixel of a shot from `camera` that the point `p` is seen in.
fn pixel(camera: &Camera, p: Vec3) -> [u32; 2] {
    let [width, height] = SIZE;
    let aspect = width as f32 / height as f32;
    let m = civbb_render::View::look_at(camera.eye, camera.target, camera.fov_y, aspect, 0.05).view_proj;
    let clip: [f32; 4] = std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]);
    let at = |k: usize, size: u32| ((clip[k] / clip[3] + 1.0) / 2.0 * size as f32) as u32;
    [at(0, width), at(1, height)]
}

fn take(stage: &mut Stage, shot: Shot) -> Taken {
    let mut taken = stage.shoot(&[shot]).unwrap().expect("offscreen, after a frame");
    taken.pop().expect("one shot")
}

/// A camera 1.5 m before the head of island `k`, and a point in that head: its bone is where the neck ends.
fn before_head(stage: &mut Stage, k: usize) -> (Camera, Vec3) {
    let head = stage
        .runtime()
        .islands()
        .get(k)
        .and_then(|i| Island::head(i))
        .expect("a head");
    let within = [head[0], head[1] + 0.12, head[2]];
    (camera([head[0], head[1], head[2] + 1.5], head), within)
}

/// Every part of island `k` is a mesh of `document` with one of its materials.
fn belong(mask: &Mask, k: usize, document: &Document) {
    for part in mask.parts().iter().filter(|p| p.island == k) {
        let submeshes = &document.meshes[part.mesh as usize].submeshes;
        assert!(submeshes.iter().any(|s| s.material == part.material), "{part:?}");
    }
}

#[test]
fn a_shot_is_of_the_frame_just_made() {
    let behind = shot(camera([0.0, 1.2, -3.0], [0.0, 1.0, 0.0]));
    let own = Shot::default();
    let run = |shoot: bool| {
        let mut next = None;
        let ran = driven(config(1, None), |stage| {
            if stage.frame() == 0 {
                assert!(stage.shoot(&[own]).unwrap().is_none(), "no frame yet");
            }
            if shoot && stage.frame() == 3 {
                let picture = stage.picture().unwrap().expect("a frame");
                let taken = stage.shoot(&[behind, own]).unwrap().expect("a frame");
                assert!(taken[0].picture != picture, "from behind");
                assert!(taken[1].picture == picture, "the frame's own view");
                assert!(taken[1].mask.is_none() && taken[0].mask.as_ref().is_some_and(|m| m.size() == SIZE));
                assert!(stage.picture().unwrap() == Some(picture), "after the shots");
            }
            if stage.frame() == 4 {
                next = stage.picture().unwrap();
            }
            stage.frame() < 4
        });
        ran.then(|| next.expect("frame 4"))
    };
    let Some(with) = run(true) else { return };
    assert!(Some(with) == run(false), "the shots changed the next frame");
}

#[test]
fn a_mask_names_avatar_mesh_and_material() {
    let lean = avatar(true);
    for world in [None, Some(test_world(None))] {
        // The first avatar's place among the islands: after the world's.
        let first = usize::from(world.is_some());
        driven(config(2, world.clone()), |stage| {
            if stage.frame() < 3 {
                return true;
            }
            for k in [first, first + 1] {
                let (camera, head) = before_head(stage, k);
                let mask = take(stage, shot(camera)).mask.expect("asked for");
                let [x, y] = pixel(&camera, head);
                assert_eq!(mask.at(x, y).map(|p| p.island), Some(k), "parts: {:?}", mask.parts());
                if world.is_none() {
                    assert_eq!(mask.at(0, 0), None);
                }
                assert!(mask.parts().is_sorted());
                belong(&mask, k, &lean.avatar);
            }
            if let Some(world) = &world {
                // Down at the ground before the first avatar.
                let (_, head) = before_head(stage, first);
                let ground = [head[0], 0.0, head[2] + 1.0];
                let above = camera([ground[0], 2.0, ground[2] + 0.5], ground);
                let mask = take(stage, shot(above)).mask.expect("asked for");
                let [x, y] = pixel(&above, ground);
                assert_eq!(mask.at(x, y).map(|p| p.island), Some(0), "parts: {:?}", mask.parts());
                belong(&mask, 0, &world.avatar);
            }
            false
        });
    }
}

#[test]
fn other_cameras_see_the_players_head() {
    driven(config(1, None), |stage| {
        if stage.frame() == 0 {
            stage.view(View::First);
        }
        if stage.frame() < 3 {
            return true;
        }
        let (camera, head) = before_head(stage, 0);
        let mask = take(stage, shot(camera)).mask.expect("asked for");
        let [x, y] = pixel(&camera, head);
        assert_eq!(mask.at(x, y).map(|p| p.island), Some(0), "parts: {:?}", mask.parts());
        // For the pictures looked at by hand.
        if let Ok(to) = std::env::var("CIVBB_SHOTS") {
            write(stage, camera, &to);
        }
        false
    });
}

/// The player from `camera` and as itself, each with its mask as colours.
fn write(stage: &mut Stage, camera: Camera, to: &str) {
    let own = Shot {
        camera: None,
        mask: true,
    };
    for (name, shot) in [("other", shot(camera)), ("own", own)] {
        let taken = take(stage, shot);
        taken.picture.save(format!("{to}/{name}.png")).unwrap();
        let mask = taken.mask.expect("asked for");
        let [width, height] = mask.size();
        let colours = image::RgbImage::from_fn(width, height, |x, y| {
            let part = mask.at(x, y);
            let n = part
                .and_then(|p| mask.parts().binary_search(&p).ok())
                .map_or(0, |k| k + 1);
            image::Rgb([(n * 97 % 256) as u8, (n * 57 % 256) as u8, (n * 151 % 256) as u8])
        });
        colours.save(format!("{to}/{name}-mask.png")).unwrap();
    }
}
