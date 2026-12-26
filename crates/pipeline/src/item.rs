//! Items from plain models (ADR 0217): a creator's settings file beside the model says the item's name and how a hand holds it.

use civbb_core::math::{Pose, add, cross, dot, qnormalize, rotate, scale, sub, transform_point, unit, world_matrices};
use civbb_format::item::{Grip, Item};
use civbb_format::math::{Quat, Vec3};
use civbb_format::package::ContentKind;
use civbb_format::{Caps, Document, Role, validate};
use serde::Deserialize;

use crate::Imported;

/// Largest settings file.
pub const MAX_SETTINGS: usize = 64 << 10;
/// Characters of an item's name at most: it stands on a button of the menu.
const MAX_NAME: usize = 40;
/// An item with a side beyond these, in metres, was hardly meant so: a model in centimetres is 100 times too large.
const SIZES: std::ops::RangeInclusive<f32> = 0.01..=3.0;
/// The palm's middle from the wrist, along the fingers and out of the palm ([`Grip`]).
const PALM: [f32; 2] = [0.06, 0.02];

/// An item's settings file.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// What players read.
    name: String,
    /// How the right hand holds it; by default from its right side, thumb up, fingers forward.
    grip: Option<Hold>,
}

/// The right hand on the item, in the model's space: metres, +Y up, the model's front towards +Z. The left hand is its
/// mirror ([`Grip::left`]).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hold {
    /// Where the wrist is.
    wrist: Vec3,
    /// The direction in which the straight fingers point.
    fingers: Vec3,
    /// The direction in which the back of the hand looks, away from the palm.
    back: Vec3,
}

impl Settings {
    /// Reads and checks a settings file.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_SETTINGS {
            return Err(format!("more than {MAX_SETTINGS} bytes"));
        }
        let settings: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        let name = &settings.name;
        if name.trim().is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
            return Err(format!("name: 1 to {MAX_NAME} characters on one line"));
        }
        if let Some(hold) = &settings.grip {
            hold.grip()?;
        }
        Ok(settings)
    }
}

impl Hold {
    fn grip(&self) -> Result<Grip, String> {
        let direction = |v: Vec3| v.iter().all(|c| c.is_finite()).then(|| unit(v)).flatten();
        let fingers = direction(self.fingers).ok_or("grip.fingers: not a direction")?;
        let back = direction(self.back).ok_or("grip.back: not a direction")?;
        // Nobody measures a right angle by eye: the fingers count, and the back of the hand as far as it can follow them.
        let back = sub(back, scale(fingers, dot(back, fingers)));
        let back = (dot(back, back) > 0.01).then(|| unit(back)).flatten();
        let back = back.ok_or("grip.back: along the fingers, it has to look across them")?;
        if !self.wrist.iter().all(|c| c.abs() <= 10.0) {
            return Err("grip.wrist: more than 10 m away".into());
        }
        Ok(Grip {
            position: self.wrist,
            rotation: rotation(back, scale(fingers, -1.0)),
        })
    }
}

/// The rotation that takes +Y to `y` and +Z to `z`, which are at right angles.
fn rotation(y: Vec3, z: Vec3) -> Quat {
    let to_y = civbb_core::math::from_to([0.0, 1.0, 0.0], y);
    // What is left is a turn about `y`, by the angle between where +Z came to be and `z`.
    let now = rotate(to_y, [0.0, 0.0, 1.0]);
    let angle = dot(cross(now, z), y).atan2(dot(now, z)) / 2.0;
    let [ax, ay, az] = scale(y, angle.sin());
    qnormalize(civbb_core::math::mul([ax, ay, az, angle.cos()], to_y))
}

/// Makes an item of the import of a plain model; refuses a model that holds more than an item may.
pub fn item(imported: &mut Imported, settings: &Settings) -> Result<(), String> {
    let model = &mut imported.avatar;
    if model.avatar().is_none_or(|a| a.humanoid.is_some()) {
        return Err("the model is an avatar, with a humanoid skeleton: build it without --item".into());
    }
    let (lo, hi) = bounds(model).ok_or("the model has nothing to show")?;
    let size = sub(hi, lo);
    if size.iter().all(|s| s < SIZES.start()) || size.iter().any(|s| s > SIZES.end()) {
        let [x, y, z] = size;
        let warning = format!("the item is {x:.3} x {y:.3} x {z:.3} m large: is the model in metres?");
        imported.warnings.push(warning);
    }
    let grip = settings.grip.as_ref().map_or_else(|| Ok(beside(lo, hi)), Hold::grip)?;
    model.name = settings.name.trim().into();
    model.role = Role::Item(Item { grip });
    let blobs = &imported.blobs;
    validate(model, &Caps::of(ContentKind::Item), |id| blobs.contains_key(&id)).map_err(|errors| {
        let list: Vec<String> = errors.iter().map(ToString::to_string).collect();
        format!("too much for an item: {}", list.join("; "))
    })
}

/// The grip without any in the settings: the palm on the middle of the item's right side, thumb up and fingers forward, as
/// one takes a mug, or a stick, which the fingers then close around.
fn beside(lo: Vec3, hi: Vec3) -> Grip {
    let rotation = rotation([-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
    let touched = [lo[0], (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let palm = [0.0, -PALM[1], -PALM[0]];
    Grip {
        position: sub(touched, rotate(rotation, palm)),
        rotation,
    }
}

/// The lowest and the highest corner of all the vertices at rest, where they are drawn; `None` without any.
fn bounds(a: &Document) -> Option<(Vec3, Vec3)> {
    let nodes = &a.hierarchy.nodes;
    let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
    let locals: Vec<_> = nodes.iter().map(|n| n.rest).collect();
    let world = world_matrices(&parents, Pose::IDENTITY, &locals);
    let mut corners: Option<(Vec3, Vec3)> = None;
    let mut hold = |p: Vec3| {
        let (lo, hi) = corners.get_or_insert((p, p));
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    };
    for m in a.meshes.iter().filter(|m| !m.hidden) {
        match m.skin.as_ref().filter(|s| !s.joints.is_empty()) {
            None => (m.positions.iter()).for_each(|&p| hold(transform_point(&world[m.node as usize], p))),
            Some(s) => {
                for ((&p, joints), weights) in m.positions.iter().zip(&s.vertex_joints).zip(&s.vertex_weights) {
                    let mut at = [0.0; 3];
                    for (&j, &w) in joints.iter().zip(weights) {
                        let bound = transform_point(&s.inverse_bind[j as usize], p);
                        at = add(
                            at,
                            scale(transform_point(&world[s.joints[j as usize] as usize], bound), w),
                        );
                    }
                    hold(at);
                }
            }
        }
    }
    corners
}

#[cfg(test)]
mod tests {
    use civbb_core::math::conj;

    use super::*;

    const FINGERS: Vec3 = [0.0, 0.0, -1.0];
    const BACK: Vec3 = [0.0, 1.0, 0.0];

    fn near(a: Vec3, b: Vec3) -> bool {
        let d = sub(a, b);
        dot(d, d) < 1e-9
    }

    fn grip(text: &str) -> Grip {
        let settings = Settings::parse(&format!("name = \"x\"\n[grip]\n{text}")).unwrap();
        settings.grip.unwrap().grip().unwrap()
    }

    #[test]
    fn the_settings_turn_the_wrist_as_they_say() {
        let axes: Vec<Vec3> = (0..3)
            .flat_map(|k| [1.0, -1.0].map(|s| std::array::from_fn(|i| if i == k { s } else { 0.0 })))
            .collect();
        for &fingers in &axes {
            for &back in axes.iter().filter(|b| dot(**b, fingers) == 0.0) {
                let g = grip(&format!("wrist = [1, 2.5, 3]\nfingers = {fingers:?}\nback = {back:?}"));
                assert_eq!(g.position, [1.0, 2.5, 3.0]);
                assert!(
                    near(rotate(g.rotation, FINGERS), fingers),
                    "{fingers:?} {back:?}: {g:?}"
                );
                assert!(near(rotate(g.rotation, BACK), back), "{fingers:?} {back:?}: {g:?}");
            }
        }
        // By eye: the fingers count.
        let g = grip("wrist = [0, 0, 0]\nfingers = [0, 0, 7]\nback = [0, 3, 1]");
        assert!(near(rotate(g.rotation, FINGERS), [0.0, 0.0, 1.0]) && near(rotate(g.rotation, BACK), BACK));
    }

    #[test]
    fn hostile_settings_are_refused() {
        let hold = |wrist: &str, fingers: &str, back: &str| {
            format!("name = \"x\"\n[grip]\nwrist = {wrist}\nfingers = {fingers}\nback = {back}")
        };
        let cases = [
            ("name", String::new()),
            ("name", "name = \" \"".into()),
            ("name", format!("name = \"{}\"", "x".repeat(MAX_NAME + 1))),
            ("name", "name = \"two\\nlines\"".into()),
            ("name", "name = 5".into()),
            ("unknown field", "name = \"x\"\nprice = 5".into()),
            (
                "unknown field",
                format!("{}\nscale = 5", hold("[0, 0, 0]", "[0, 0, 1]", "[0, 1, 0]")),
            ),
            ("missing field", "name = \"x\"\n[grip]\nwrist = [0, 0, 0]".into()),
            ("invalid length", hold("[0, 0]", "[0, 0, 1]", "[0, 1, 0]")),
            ("wrist", hold("[0, 11, 0]", "[0, 0, 1]", "[0, 1, 0]")),
            ("wrist", hold("[nan, 0, 0]", "[0, 0, 1]", "[0, 1, 0]")),
            ("fingers", hold("[0, 0, 0]", "[0, 0, 0]", "[0, 1, 0]")),
            ("fingers", hold("[0, 0, 0]", "[0, inf, 0]", "[0, 1, 0]")),
            ("back", hold("[0, 0, 0]", "[0, 0, 1]", "[nan, 1, 0]")),
            ("back", hold("[0, 0, 0]", "[0, 0, 1]", "[0, 0.01, -5]")),
            ("bytes", format!("name = \"x\" #{}", " ".repeat(MAX_SETTINGS))),
        ];
        for (why, text) in cases {
            let error = Settings::parse(&text).expect_err(why);
            assert!(error.contains(why), "{why}: {error}");
        }
    }

    #[test]
    fn without_a_grip_the_palm_lies_on_the_items_right_side() {
        let g = beside([-0.1, 0.0, -0.2], [0.3, 0.4, 0.2]);
        let palm = add(g.position, rotate(g.rotation, [0.0, -PALM[1], -PALM[0]]));
        assert!(near(palm, [-0.1, 0.2, 0.0]), "{palm:?}");
        assert!(near(rotate(g.rotation, FINGERS), [0.0, 0.0, 1.0]));
        assert!(near(rotate(g.rotation, BACK), [-1.0, 0.0, 0.0]));
        // The right thumb is on the wrist's -X.
        assert!(near(rotate(g.rotation, [-1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]));
        // The item seen from the hand, as it will be drawn: the palm looks at it.
        let middle = rotate(conj(g.rotation), sub([0.1, 0.2, 0.0], g.position));
        assert!(near(middle, [0.0, -PALM[1] - 0.2, -PALM[0]]), "{middle:?}");
    }
}
