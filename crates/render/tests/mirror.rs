//! What views see in a mirror (ADR 0174), no device needed: places in its image, the near plane at the mirror, the part
//! that is drawn, and when nothing is. The client's `mirror` module draws it on a device.

use civbb_core::math::{add, normalize, scale, sub};
use civbb_format::math::{Mat4, Vec3};
use civbb_render::{Surface, View};

/// Leaning back a little and turned, 2 by 1.2 m.
fn surface() -> Surface {
    let (s, c) = 0.3f32.sin_cos();
    Surface {
        center: [0.5, 1.3, -2.0],
        right: [c, 0.0, s],
        up: [-0.36 * s, 0.48, 0.36 * c],
    }
}

/// `p` in clip space over w, and w.
fn clip(m: &Mat4, p: Vec3) -> ([f32; 3], f32) {
    let row = |r: usize| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r];
    let w = row(3);
    ([row(0) / w, row(1) / w, row(2) / w], w)
}

/// An ordinary camera and a headset's eye with a lopsided field of view, both looking at the mirror.
fn views() -> [View; 2] {
    [
        View::look_at([0.9, 1.6, 0.4], [0.5, 1.2, -2.0], 0.9, 1.5, 0.05),
        View::eye(
            [0.2, 1.7, 0.1],
            [0.0, -0.05, 0.0, 0.99875],
            [-0.9, 0.7, 0.8, -0.8],
            0.05,
        ),
    ]
}

#[test]
fn the_image_is_the_view_from_behind_with_the_mirror_as_its_near_plane() {
    let s = surface();
    let (n, d) = s.plane();
    assert!(d + n[2] * 5.0 > 0.0, "it faces the viewers at +Z");
    for view in views() {
        let r = s.reflect(std::slice::from_ref(&view)).expect("in view");
        let m = &r.views[0].view_proj;
        let close = |a: f32, b: f32| (a - b).abs() < 2e-4;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (0.3, 0.9), (-0.7, 0.2)] {
            // On the mirror: the same place, left and right swapped, at the near plane.
            let p = add(s.center, add(scale(s.right, x), scale(s.up, y)));
            let (([u, v, _], _), ([ru, rv, z], _)) = (clip(&view.view_proj, p), clip(m, p));
            assert!(
                close(ru, -u) && close(rv, v) && close(z, 1.0),
                "{ru} {rv} {z} for {u} {v}"
            );
            // What the eye sees there is on the line from behind the mirror through that place, at a depth falling with
            // the distance; on the same line behind the mirror, it is clipped.
            let line = normalize(sub(p, r.views[0].eye));
            let mut last = z;
            for far in [0.01, 1.0, 10.0, 1000.0] {
                let ([ru, rv, z], _) = clip(m, add(p, scale(line, far)));
                assert!(close(ru, -u) && close(rv, v), "{ru} {rv} for {u} {v}");
                assert!(z < last && z > 0.0, "depth {z} after {last}");
                last = z;
            }
            assert!(clip(m, sub(p, scale(line, 0.01))).0[2] > 1.0);
        }
        // Nothing in view is cut off by the far side, however far away it is.
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (0.0, 0.0)] {
            let [l, r_, u, b] = r.views[0].tangents;
            let (tx, ty) = (l + (x + 1.0) / 2.0 * (r_ - l), u + (y + 1.0) / 2.0 * (b - u));
            // The direction through that place, from the rows of clip x, y and w (the look).
            let dir = |r: usize| [m[r], m[4 + r], m[8 + r]];
            let look = dir(3);
            let across = |r: usize, t0: f32, t1: f32| {
                let k = 2.0 / (t1 - t0);
                scale(add(dir(r), scale(look, (t1 + t0) / (t1 - t0))), 1.0 / k)
            };
            let ray = add(look, add(scale(across(0, l, r_), tx), scale(across(1, u, b), ty)));
            let ([cx, cy, z], w) = clip(m, add(r.views[0].eye, scale(ray, 1e5)));
            assert!(close(cx, x) && close(cy, y) && w > 0.0 && z > 0.0, "{cx} {cy} {z}");
        }
    }
}

#[test]
fn only_what_the_mirrors_edges_let_through_is_drawn() {
    let s = surface();
    let [a, b] = views();
    let r = s.reflect(&[a, b]).expect("in view");
    assert_eq!((r.views.len(), r.crops.len()), (2, 2));
    // The crop's edges are the mirror's: its corners reach both ends of each axis and none is outside.
    for (crop, view) in r.crops.iter().zip(&r.views) {
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| add(s.center, add(scale(s.right, x), scale(s.up, y))));
        let (inside, whole) = (
            corners.map(|p| clip(crop, p).0),
            corners.map(|p| clip(&view.view_proj, p).0),
        );
        for k in 0..2 {
            let ends = |c: &[[f32; 3]; 4]| {
                let at = c.iter().map(|c| c[k]);
                (at.clone().fold(f32::MAX, f32::min), at.fold(f32::MIN, f32::max))
            };
            let ((lo, hi), (wl, wh)) = (ends(&inside), ends(&whole));
            assert!((lo + 1.0).abs() < 1e-3 && (hi - 1.0).abs() < 1e-3, "{lo} to {hi}");
            assert!(r.area[2 * k] <= wl + 1e-5 && r.area[2 * k + 1] >= wh - 1e-5);
        }
    }
}

#[test]
fn a_mirror_out_of_sight_is_not_reflected() {
    let s = surface();
    let [front, _] = views();
    let at = |eye, target| View::look_at(eye, target, 0.9, 1.5, 0.05);
    assert!(
        s.reflect(&[at([0.9, 1.6, 0.4], [0.9, 1.6, 3.0])]).is_none(),
        "looking away"
    );
    assert!(s.reflect(&[at([0.9, 1.6, 0.4], [-3.0, 1.6, 0.0])]).is_none(), "past it");
    let behind = at([0.5, 1.3, -4.0], [0.5, 1.3, 0.0]);
    assert!(s.reflect(&[behind]).is_none(), "from behind");
    // One eye is enough, and then both have a view.
    let r = s.reflect(&[behind, front]).expect("one eye sees it");
    assert_eq!((r.views.len(), r.crops.len()), (2, 1));
    assert_eq!(r.area, s.reflect(&[front]).unwrap().area);
    // Right before a large one, its corners are behind the eye: all of the view.
    let wall = Surface {
        right: scale(s.right, 20.0),
        up: scale(s.up, 20.0),
        ..s
    };
    assert_eq!(wall.reflect(&[front]).unwrap().area, [-1.0, 1.0, -1.0, 1.0]);
}
