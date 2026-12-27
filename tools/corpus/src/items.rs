//! The example items of the toy box (ADR 0217), CC0: plain models of a duck, a hammer, a flag, a hat, glasses that
//! change the view (ADR 0255) and a wand with an image over it (ADR 0257), each with its settings file.
//!
//! Metres, +Y up, the front towards +Z. The duck, the hammer, the hat, the glasses and the wand are red on their left (+X) and green on their right,
//! as a ship is, and the flag flies to its left, so that one sees which way round somebody holds them.

use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::item::{Grip, Item};
use civbb_format::math::{Transform, Vec3};
use civbb_format::{Document, Role};

use crate::world::{Part, pbr};

/// One example: a model and what `civbb build --item` needs beside it.
pub struct Example {
    /// The name of its files.
    pub file: &'static str,
    /// The model, for [`crate::gltf::to_glb`].
    pub model: Document,
    /// The settings file.
    pub settings: &'static str,
    /// The image that the settings name, as a PNG file.
    pub image: Option<(&'static str, Vec<u8>)>,
}

/// Sides of what is round.
const SIDES: usize = 20;

const RED: Vec3 = [0.75, 0.04, 0.04];
const GREEN: Vec3 = [0.03, 0.5, 0.1];
const YELLOW: Vec3 = [1.0, 0.68, 0.03];
const ORANGE: Vec3 = [1.0, 0.25, 0.02];
const BLUE: Vec3 = [0.05, 0.2, 0.75];
const WHITE: Vec3 = [0.85, 0.85, 0.82];
const GREY: Vec3 = [0.3, 0.3, 0.32];
const BLACK: Vec3 = [0.01, 0.01, 0.01];

/// All examples.
pub fn items() -> Vec<Example> {
    vec![duck(), hammer(), flag(), hat(), glasses(), wand()]
}

/// What stands in for an item whose package is not here: a grey box, held by its right side with the thumb up.
pub fn unknown() -> Document {
    let half = 0.05;
    // Around the upright axis, its corners in the diagonals.
    let out = half * std::f32::consts::SQRT_2;
    let corners = [1.0f32, 3.0, 5.0, 7.0].map(|k| (k * std::f32::consts::FRAC_PI_4).sin_cos());
    let at = |k: usize, y: f32| {
        let (sin, cos) = corners[k % 4];
        [out * sin, y, out * cos]
    };
    let mut faces: Faces = (0..4)
        .map(|k| vec![at(k, 0.0), at(k + 1, 0.0), at(k + 1, 2.0 * half), at(k, 2.0 * half)])
        .collect();
    faces.push((0..4).map(|k| at(k, 2.0 * half)).collect());
    faces.push((0..4).rev().map(|k| at(k, 0.0)).collect());
    let mut item = model(vec![("Box", GREY, faces)]);
    let turn = std::f32::consts::FRAC_1_SQRT_2;
    item.role = Role::Item(Item {
        grip: Grip {
            position: [-half - 0.02, half, -0.06],
            // The fingers forward, the back of the hand to the right.
            rotation: [turn, -turn, 0.0, 0.0],
        },
        wear: None,
        effects: None,
    });
    item
}

/// Lies on the open hand.
fn duck() -> Example {
    let mut yellow = ellipsoid([0.0, 0.035, 0.0], [0.04, 0.035, 0.055]);
    yellow.extend(ellipsoid([0.0, 0.088, 0.028], [0.028; 3]));
    // The tail points up.
    yellow.extend(turned(&[(0.022, 0.0), (0.0, 0.045)], |[x, y, z]| {
        [x, 0.04 + y, z - 0.035 - 0.8 * y]
    }));
    let mut black = ellipsoid([0.014, 0.098, 0.05], [0.005; 3]);
    black.extend(ellipsoid([-0.014, 0.098, 0.05], [0.005; 3]));
    Example {
        file: "rubber-duck",
        model: model(vec![
            ("Body", YELLOW, yellow),
            ("Beak", ORANGE, ellipsoid([0.0, 0.082, 0.059], [0.014, 0.006, 0.016])),
            ("Eyes", BLACK, black),
            ("Left wing", RED, ellipsoid([0.037, 0.042, -0.004], [0.01, 0.017, 0.03])),
            (
                "Right wing",
                GREEN,
                ellipsoid([-0.037, 0.042, -0.004], [0.01, 0.017, 0.03]),
            ),
        ]),
        settings: "name = \"Rubber duck\"

[grip]  # on the open hand, palm up
wrist = [0.0, -0.02, -0.06]
fingers = [0.0, 0.0, 1.0]
back = [0.0, -1.0, 0.0]
",
        image: None,
    }
}

/// Strikes with its front.
fn hammer() -> Example {
    // Along the model's front instead of up, at the handle's end.
    let head = |[x, y, z]: Vec3| [x, 0.26 - z, y];
    let dot = |side: f32| ellipsoid([side * 0.034, 0.26, 0.0], [0.008, 0.018, 0.018]);
    Example {
        file: "toy-hammer",
        model: model(vec![
            (
                "Handle",
                YELLOW,
                turned(&[(0.0, 0.0), (0.015, 0.0), (0.012, 0.24), (0.0, 0.24)], |p| p),
            ),
            (
                "Head",
                BLUE,
                turned(&[(0.0, -0.05), (0.036, -0.05), (0.036, 0.05), (0.0, 0.05)], head),
            ),
            (
                "Front",
                ORANGE,
                turned(&[(0.0, 0.05), (0.044, 0.05), (0.044, 0.068), (0.0, 0.074)], head),
            ),
            (
                "Rear",
                WHITE,
                turned(&[(0.0, -0.068), (0.044, -0.068), (0.044, -0.05), (0.0, -0.05)], head),
            ),
            ("Left dot", RED, dot(1.0)),
            ("Right dot", GREEN, dot(-1.0)),
        ]),
        settings: "name = \"Toy hammer\"

[grip]  # the fist around the handle, thumb up
wrist = [-0.035, 0.06, -0.06]
fingers = [0.0, 0.0, 1.0]
back = [-1.0, 0.0, 0.0]
",
        image: None,
    }
}

/// Flies to its left; orange from the front and blue from behind.
fn flag() -> Example {
    let cloth = |z: f32, mut corners: Vec<Vec3>| {
        corners.iter_mut().for_each(|c| c[2] = z);
        vec![corners]
    };
    let (low, tip, high) = ([0.0, 0.33, 0.0], [0.24, 0.41, 0.0], [0.0, 0.49, 0.0]);
    Example {
        file: "party-flag",
        model: model(vec![
            (
                "Pole",
                WHITE,
                turned(&[(0.0, 0.0), (0.009, 0.0), (0.009, 0.5), (0.0, 0.5)], |p| p),
            ),
            ("Knob", YELLOW, ellipsoid([0.0, 0.51, 0.0], [0.016; 3])),
            ("Front", ORANGE, cloth(0.001, vec![low, tip, high])),
            ("Rear", BLUE, cloth(-0.001, vec![low, high, tip])),
        ]),
        settings: "name = \"Party flag\"

[grip]  # the fist around the pole, thumb up
wrist = [-0.029, 0.05, -0.06]
fingers = [0.0, 0.0, 1.0]
back = [-1.0, 0.0, 0.0]
",
        image: None,
    }
}

/// A cone with a brim; its dot looks forward.
fn hat() -> Example {
    let dot = |at: Vec3| ellipsoid(at, [0.013; 3]);
    // As far from the axis as the cone is there.
    let (low, high) = (0.062, 0.043);
    Example {
        file: "party-hat",
        model: model(vec![
            // Open below, so with an inside of its own.
            (
                "Cone",
                BLUE,
                turned(&[(0.0, 0.03), (0.085, 0.004), (0.085, 0.0), (0.0, 0.2)], |p| p),
            ),
            (
                "Brim",
                WHITE,
                turned(
                    &[
                        (0.085, 0.0),
                        (0.098, 0.0),
                        (0.098, 0.006),
                        (0.0825, 0.006),
                        (0.085, 0.0),
                    ],
                    |p| p,
                ),
            ),
            ("Tip", YELLOW, ellipsoid([0.0, 0.205, 0.0], [0.022; 3])),
            ("Front dot", ORANGE, dot([0.0, 0.055, low])),
            ("Left dot", RED, dot([high, 0.1, 0.0])),
            ("Right dot", GREEN, dot([-high, 0.1, 0.0])),
        ]),
        settings: "name = \"Party hat\"

[grip]  # the hand around the cone from the right, thumb up
wrist = [-0.075, 0.09, -0.06]
fingers = [0.0, 0.0, 1.0]
back = [-1.0, 0.0, 0.0]

[wear]  # the brim a little below the top of a head as wide as that
on = \"head\"
at = [0.0, 0.035, 0.0]
width = 0.18
",
        image: None,
    }
}

/// Two rings before the eyes, and the view through them swims.
fn glasses() -> Example {
    // A lens's frame, its axis turned to look forward.
    let ring = |x: f32| {
        let profile = [
            (0.022, -0.003),
            (0.029, -0.003),
            (0.029, 0.003),
            (0.022, 0.003),
            (0.022, -0.003),
        ];
        turned(&profile, move |[px, py, pz]| [x + px, -pz, py])
    };
    let temple = |side: f32| ellipsoid([side * 0.067, 0.005, -0.05], [0.004, 0.004, 0.055]);
    Example {
        file: "dream-glasses",
        model: model(vec![
            ("Left ring", RED, ring(0.036)),
            ("Right ring", GREEN, ring(-0.036)),
            ("Bridge", YELLOW, ellipsoid([0.0, 0.008, 0.0], [0.011, 0.003, 0.003])),
            ("Left temple", RED, temple(1.0)),
            ("Right temple", GREEN, temple(-1.0)),
        ]),
        settings: "name = \"Dream glasses\"

[grip]  # the hand at the right temple, thumb up
wrist = [-0.095, -0.02, -0.08]
fingers = [0.0, 0.0, 1.0]
back = [-1.0, 0.0, 0.0]

[wear]  # the skin between the eyes a little behind the rings
on = \"face\"
at = [0.0, 0.0, -0.015]
width = 0.145

[effects]  # shares of the most that a client shows
hue = 0.25
hue_speed = 0.3
wobble = 0.25
waves = 4
wobble_speed = 0.3
edges = 0.3
",
        image: None,
    }
}

/// Turns and pulses a ring of stars before the eyes of who holds it.
fn wand() -> Example {
    let dot = |side: f32| ellipsoid([side * 0.02, 0.27, 0.018], [0.006; 3]);
    Example {
        file: "star-wand",
        model: model(vec![
            (
                "Stick",
                WHITE,
                turned(&[(0.0, 0.0), (0.009, 0.0), (0.009, 0.23), (0.0, 0.23)], |p| p),
            ),
            ("Star", YELLOW, ellipsoid([0.0, 0.265, 0.0], [0.04, 0.04, 0.02])),
            ("Left dot", RED, dot(1.0)),
            ("Right dot", GREEN, dot(-1.0)),
        ]),
        settings: "name = \"Star wand\"

[grip]  # the fist around the stick, thumb up
wrist = [-0.035, 0.06, -0.06]
fingers = [0.0, 0.0, 1.0]
back = [-1.0, 0.0, 0.0]

[effects.image]  # shares of the most that a client shows
file = \"star-wand.png\"
spin = 1
pulse = 0.5
zoom = 0.5
speed = 1
",
        image: Some(("star-wand.png", stars())),
    }
}

/// Eight soft dots of as many colours in a ring, on nothing.
fn stars() -> Vec<u8> {
    const SIDE: u32 = 256;
    const COLOURS: [[u8; 3]; 8] = [
        [255, 80, 80],
        [255, 170, 40],
        [255, 235, 60],
        [90, 220, 90],
        [60, 220, 220],
        [80, 130, 255],
        [170, 100, 255],
        [255, 100, 200],
    ];
    let image = image::RgbaImage::from_fn(SIDE, SIDE, |x, y| {
        let mut texel = image::Rgba([0; 4]);
        for (k, [r, g, b]) in COLOURS.into_iter().enumerate() {
            let (sin, cos) = (std::f32::consts::TAU * k as f32 / 8.0).sin_cos();
            let [dx, dy] = [(x as f32, cos), (y as f32, sin)].map(|(v, c)| v + 0.5 - SIDE as f32 * (0.5 + 0.34 * c));
            // Solid in the middle, gone at 24 texels.
            let alpha = (2.0 - dx.hypot(dy) / 12.0).clamp(0.0, 1.0);
            if alpha > 0.0 {
                texel = image::Rgba([r, g, b, (alpha * 255.0) as u8]);
            }
        }
        texel
    });
    let mut png = std::io::Cursor::new(Vec::new());
    (image.write_to(&mut png, image::ImageFormat::Png)).expect("a PNG into memory");
    png.into_inner()
}

/// Flat polygons, their corners counter-clockwise seen from outside.
pub(crate) type Faces = Vec<Vec<Vec3>>;

/// A `profile` of radii and heights, from below to above, turned about the upright axis, then moved by `place`.
fn turned(profile: &[(f32, f32)], place: impl Fn(Vec3) -> Vec3) -> Faces {
    let at = |side: usize, (radius, height): (f32, f32)| {
        let (sin, cos) = (std::f32::consts::TAU * (side % SIDES) as f32 / SIDES as f32).sin_cos();
        [radius * cos, height, radius * sin]
    };
    let mut faces = Vec::new();
    for ring in profile.windows(2) {
        for side in 0..SIDES {
            let mut corners = vec![
                at(side, ring[0]),
                at(side, ring[1]),
                at(side + 1, ring[1]),
                at(side + 1, ring[0]),
            ];
            // On the axis two corners are one.
            corners.dedup();
            if corners.first() == corners.last() {
                corners.pop();
            }
            if corners.len() > 2 {
                faces.push(corners.into_iter().map(&place).collect());
            }
        }
    }
    faces
}

pub(crate) fn ellipsoid(at: Vec3, radii: Vec3) -> Faces {
    let rings = SIDES / 2;
    let profile: Vec<(f32, f32)> = (0..=rings)
        .map(|k| {
            let (sin, cos) = (std::f32::consts::PI * k as f32 / rings as f32).sin_cos();
            // Exactly on the axis at both ends.
            (if k % rings == 0 { 0.0 } else { sin }, -cos)
        })
        .collect();
    turned(&profile, |p| std::array::from_fn(|k| at[k] + radii[k] * p[k]))
}

/// A model of parts of one colour each, every one on a node of its own.
fn model(parts: Vec<(&str, Vec3, Faces)>) -> Document {
    let node = |name: &str, parent| Node {
        name: name.into(),
        parent,
        rest: Transform::IDENTITY,
        active: true,
    };
    let mut a = Document {
        name: "Item".into(),
        hierarchy: Hierarchy {
            nodes: vec![node("Item", None)],
        },
        ..Document::default()
    };
    for (i, (name, color, faces)) in parts.into_iter().enumerate() {
        let mut part = Part::default();
        faces.iter().for_each(|corners| part.face(corners));
        let mut mesh = part.mesh(name, i as u32);
        mesh.node = i as u32 + 1;
        a.hierarchy.nodes.push(node(name, Some(0)));
        a.meshes.push(mesh);
        a.materials.push(pbr(name, color));
    }
    a
}

#[cfg(test)]
mod tests {
    use civbb_format::package::ContentKind;
    use civbb_format::{Caps, validate};

    use super::*;

    #[test]
    fn the_examples_are_small_and_look_outwards() {
        let box_ = Example {
            file: "box",
            model: unknown(),
            settings: "",
            image: None,
        };
        for e in items().into_iter().chain([box_]) {
            let a = &e.model;
            validate(a, &Caps::of(ContentKind::Item), |_| true).unwrap_or_else(|x| panic!("{}: {x:?}", e.file));
            for m in &a.meshes {
                assert!(
                    m.positions.iter().flatten().all(|c| c.abs() < 0.6),
                    "{} {}",
                    e.file,
                    m.name
                );
                assert!(m.normals.iter().flatten().all(|c| c.is_finite()));
                // The volume by the divergence theorem: positive only if the faces look outwards.
                let volume: f32 = (m.indices.as_chunks::<3>().0.iter())
                    .map(|t| {
                        let [a, b, c] = t.map(|i| m.positions[i as usize]);
                        let n = crate::cross(b, c);
                        a[0] * n[0] + a[1] * n[1] + a[2] * n[2]
                    })
                    .sum();
                let flat = e.file == "party-flag" && ["Front", "Rear"].contains(&m.name.as_str());
                assert!(flat || volume > 1e-9, "{} {}: {volume}", e.file, m.name);
            }
        }
    }
}
