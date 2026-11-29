//! Face and eye tracking (ADR 0132): recorded XR_FB_face_tracking2 and XR_HTC_facial_tracking frames map to the
//! expected Unified Expressions shapes and VRCFaceTracking's simplified parameters, and on the frame schedule the
//! headset's face and gaze are written into an avatar's plain, prefixed and binary parameters.

use civbb_client::face::{Expressions, SHAPES, Shape};
use civbb_client::frame::Runtime;
use civbb_client::package::Package;
use civbb_client::player::{Input, Player};
use civbb_client::vr::{HeadsetPoses, Vr};
use civbb_format::state::{Entry, EntryKind};
use civbb_xr::xr::sys::{EyeExpressionHTC as E, FaceExpression2FB as F, LipExpressionHTC as L};
use civbb_xr::{FB_EXPRESSIONS, Face, HTC_EYES, HTC_LIPS, Poses, xr};

/// A Quest Pro frame: the jaw dropped, a smile on the right, a frown on the left, the left eye shut and looking left,
/// the right one wide, the mouth pulled left, the left cheek puffed, the right one sucked in.
fn fb(eyes: bool) -> Face {
    let mut weights = [0.0; FB_EXPRESSIONS];
    for (f, w) in [
        (F::JAW_DROP, 0.6),
        (F::LIP_CORNER_PULLER_R, 0.8),
        (F::LIP_CORNER_DEPRESSOR_L, 0.5),
        (F::EYES_CLOSED_L, 1.0),
        (F::EYES_LOOK_LEFT_L, 0.3),
        (F::UPPER_LID_RAISER_R, 0.4),
        (F::MOUTH_LEFT, 0.6),
        (F::CHEEK_PUFF_L, 0.7),
        (F::CHEEK_SUCK_R, 0.4),
    ] {
        weights[f.into_raw() as usize] = w;
    }
    Face::Fb { weights, eyes }
}

fn param(simplified: &[(&str, f32)], name: &str) -> f32 {
    simplified.iter().find(|(n, _)| *n == name).expect(name).1
}

fn close(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() < 1e-5, "{what}: {got}, want {want}");
}

#[test]
fn a_meta_frame_maps_to_unified_expressions() {
    let e = Expressions::new(&fb(true));
    assert!(e.eyes && e.lips);
    let s = |x: Shape| e.shapes[x as usize];
    close(s(Shape::JawOpen), 0.6, "JawOpen");
    close(s(Shape::MouthCornerPullRight), 0.8, "MouthCornerPullRight");
    close(s(Shape::EyeClosedLeft), 1.0, "EyeClosedLeft");
    close(s(Shape::EyeLookOutLeft), 0.3, "the left eye looking left looks out");
    close(s(Shape::EyeLookInRight), 0.0, "EyeLookInRight");
    close(
        s(Shape::MouthUpperLeft) + s(Shape::MouthLowerLeft),
        1.2,
        "MouthLeft feeds both halves",
    );
    let p = e.simplified();
    close(param(&p, "v2/EyeLidLeft"), 0.0, "shut");
    close(
        param(&p, "v2/EyeLidRight"),
        0.85,
        "open 0.75, widened by a quarter of 0.4",
    );
    close(param(&p, "v2/MouthSmileRight"), 0.8, "corner pull and slant");
    close(param(&p, "v2/SmileFrownLeft"), -0.5, "SmileFrownLeft");
    close(param(&p, "v2/SmileSadLeft"), -0.25, "frown and stretch averaged");
    close(param(&p, "v2/MouthX"), -0.6, "MouthX");
    close(param(&p, "v2/CheekPuffSuck"), 0.15, "puffed left, sucked right");
    // Without eye tracking the look weights are not the eyes'.
    let e = Expressions::new(&fb(false));
    assert!(!e.eyes);
    close(e.shapes[Shape::EyeLookOutLeft as usize], 0.0, "untracked look");
    close(
        e.shapes[Shape::EyeClosedLeft as usize],
        1.0,
        "the lids still follow the face",
    );
}

#[test]
fn an_htc_frame_maps_to_unified_expressions() {
    let mut lips = [0.0; HTC_LIPS];
    for (l, w) in [
        (L::JAW_OPEN, 0.3),
        (L::MOUTH_APE_SHAPE, 0.2),
        (L::TONGUE_LONGSTEP1, 1.0),
        (L::TONGUE_LONGSTEP2, 0.5),
        (L::MOUTH_SAD_LEFT, 0.4),
    ] {
        lips[l.into_raw() as usize] = w;
    }
    let e = Expressions::new(&Face::Htc {
        eyes: None,
        lips: Some(lips),
    });
    assert!(!e.eyes && e.lips);
    let s = |x: Shape| e.shapes[x as usize];
    close(s(Shape::JawOpen), 0.5, "the ape shape opens the jaw too");
    close(s(Shape::MouthClosed), 0.2, "MouthClosed");
    close(s(Shape::TongueOut), 0.75, "both steps");
    close(param(&e.simplified(), "v2/MouthSadLeft"), 0.4, "MouthSadLeft");
    let mut eyes = [0.0; HTC_EYES];
    eyes[E::LEFT_SQUEEZE.into_raw() as usize] = 0.6;
    eyes[E::RIGHT_IN.into_raw() as usize] = 0.2;
    let e = Expressions::new(&Face::Htc {
        eyes: Some(eyes),
        lips: None,
    });
    assert!(e.eyes && !e.lips);
    let p = e.simplified();
    close(param(&p, "v2/EyeSquint"), 0.3, "EyeSquint");
    close(param(&p, "v2/BrowDownLeft"), 0.6, "a squeeze lowers the brow");
    close(e.shapes[Shape::EyeLookInRight as usize], 0.2, "EyeLookInRight");
}

fn posef(rot: [f32; 4], pos: [f32; 3]) -> xr::Posef {
    xr::Posef {
        orientation: xr::Quaternionf {
            x: rot[0],
            y: rot[1],
            z: rot[2],
            w: rot[3],
        },
        position: xr::Vector3f {
            x: pos[0],
            y: pos[1],
            z: pos[2],
        },
    }
}

#[test]
fn the_headset_face_and_gaze_drive_the_avatars_parameters() {
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    let entry = |name: &str, kind, external| Entry {
        external,
        ..Entry::new(name, kind, 0.0)
    };
    let names = [
        ("FT/v2/JawOpen", EntryKind::Float, true),
        ("v2/EyeLidLeft", EntryKind::Float, true),
        ("v2/EyeX", EntryKind::Float, true),
        ("v2/MouthX1", EntryKind::Bool, true),
        ("v2/MouthX2", EntryKind::Bool, true),
        ("v2/MouthX4", EntryKind::Bool, true),
        ("v2/MouthXNegative", EntryKind::Bool, true),
        ("EyeTrackingActive", EntryKind::Bool, true),
        ("LipTrackingActive", EntryKind::Bool, true),
        // Only external entries take outside input.
        ("v2/JawX", EntryKind::Float, false),
        // Not a prefix boundary.
        ("xv2/MouthSmileRight", EntryKind::Float, true),
    ];
    let first = doc.state.entries.len();
    (doc.state.entries).extend(names.iter().map(|&(n, k, x)| entry(n, k, x)));
    let package = Package::new(doc, Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_headset(Vr::default());
    let e = runtime.spawn_package(&package, 0, true, civbb_core::math::Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    // The head ahead, the eyes turned 30 degrees to the right (a negative turn about +Y).
    let (s, c) = (-15.0f32).to_radians().sin_cos();
    let poses = Poses {
        head: Some(posef([0.0, 0.0, 0.0, 1.0], [0.0, 1.6, 0.0])),
        gaze: Some(posef([0.0, s, 0.0, c], [0.0, 1.6, 0.0])),
        face: Some(fb(true)),
        ..Poses::default()
    };
    let mut step = |poses: Poses| {
        let mut input = runtime.world.resource_mut::<Input>();
        (input.forward, input.right) = (0.0, 0.0);
        runtime.world.insert_resource(HeadsetPoses(poses));
        runtime.step(1.0 / 60.0);
        let island = runtime.island_mut(0);
        island.params()[first..].to_vec()
    };
    let got = step(poses);
    let want = [0.6, 0.0, 0.5, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0];
    for ((name, ..), (g, w)) in names.iter().zip(got.iter().zip(want)) {
        close(*g, w, name);
    }
    // Tracking lost: the values hold, the tracking bools drop.
    let got = step(Poses {
        head: poses.head,
        ..Poses::default()
    });
    close(got[0], 0.6, "held");
    close(got[7], 0.0, "EyeTrackingActive");
    close(got[8], 0.0, "LipTrackingActive");
    assert_eq!(SHAPES[Shape::JawOpen as usize], "v2/JawOpen");
}
