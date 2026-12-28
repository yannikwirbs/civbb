//! Items from plain models (ADRs 0217, 0225): a creator's settings file beside the model says the item's name, how a hand holds it and
//! how a body wears it.

use civbb_core::math::{Pose, add, cross, dot, qnormalize, rotate, scale, sub, transform_point, unit, world_matrices};
use civbb_format::item::{Effects, Grip, Image, Item, Part, Wear};
use civbb_format::material::{ColorSpace, ImageFormat, Texture};
use civbb_format::math::{Quat, Vec3};
use civbb_format::package::ContentKind;
use civbb_format::{BlobId, Caps, Document, Role, validate};
use serde::Deserialize;

use crate::Imported;

/// Largest settings file.
pub const MAX_SETTINGS: usize = 64 << 10;
/// Characters of an item's or a world's name at most: it stands on a button of the menu.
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
    /// How it is worn; without, it is only held.
    wear: Option<Fit>,
    /// What it does to the view of who holds or wears it (ADR 0255).
    effects: Option<View>,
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

/// The part of a body in the item, in the model's space like [`Hold`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fit {
    /// Which part.
    on: Part,
    /// Where that part's point is ([`Part`]).
    at: Vec3,
    /// How wide the part is that it fits as it is.
    width: f32,
    /// The direction in which the part's up is, by default the model's.
    #[serde(default = "up")]
    up: Vec3,
    /// The direction in which its front is, by default the model's.
    #[serde(default = "front")]
    front: Vec3,
}

/// The name of an item or a world.
pub(crate) fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(format!("name: 1 to {MAX_NAME} characters on one line"));
    }
    Ok(())
}

/// [`Effects`] as a settings file says them: all that it leaves out is none.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct View {
    hue: f32,
    hue_speed: f32,
    grey: f32,
    wobble: f32,
    blur: f32,
    blocks: f32,
    edges: f32,
    waves: f32,
    wobble_speed: f32,
    /// An image over the view (ADR 0257).
    image: Option<Picture>,
}

/// [`Image`] as a settings file says it, with the file in place of the texture.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Picture {
    /// A square PNG or JPEG, beside the settings file.
    file: String,
    #[serde(default = "one")]
    opacity: f32,
    #[serde(default = "one")]
    size: f32,
    #[serde(default)]
    spin: f32,
    #[serde(default)]
    pulse: f32,
    #[serde(default)]
    zoom: f32,
    #[serde(default)]
    speed: f32,
}

fn one() -> f32 {
    1.0
}

impl Picture {
    /// The format's image, showing texture `texture`.
    fn image(&self, texture: u32) -> Result<Image, String> {
        let Picture {
            opacity,
            size,
            spin,
            pulse,
            zoom,
            speed,
            ..
        } = *self;
        for (name, share) in [
            ("opacity", opacity),
            ("size", size),
            ("spin", spin),
            ("pulse", pulse),
            ("zoom", zoom),
            ("speed", speed),
        ] {
            if !(0.0..=1.0).contains(&share) {
                return Err(format!("effects.image.{name}: 0 to 1"));
            }
        }
        Ok(Image {
            texture,
            opacity,
            size,
            spin,
            pulse,
            zoom,
            speed,
        })
    }

    /// Reads the file, which has to be a square image, and adds it to the item as a texture of its own.
    fn add(&self, imported: &mut Imported, resolve: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<u32, String> {
        let failed = |e: &str| format!("effects.image.file {:?}: {e}", self.file);
        let bytes = resolve(&self.file).ok_or_else(|| failed("no file of that name in the settings' folder"))?;
        let format = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            ImageFormat::Png
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            ImageFormat::Jpeg
        } else {
            return Err(failed("not PNG or JPEG"));
        };
        let texture = Texture {
            name: "effect image".into(),
            format,
            color_space: ColorSpace::Srgb,
            blob: BlobId::of(&bytes),
        };
        let image = crate::texture::decode(&bytes, format).map_err(|e| failed(&e))?;
        if image.width() != image.height() {
            let (w, h) = image.dimensions();
            return Err(failed(&format!("{w} x {h} texels, it has to be square")));
        }
        let index = imported.avatar.textures.len() as u32;
        imported.blobs.insert(texture.blob, bytes);
        imported.avatar.textures.push(texture);
        Ok(index)
    }
}

impl Default for View {
    fn default() -> Self {
        View {
            hue: 0.0,
            hue_speed: 0.0,
            grey: 0.0,
            wobble: 0.0,
            blur: 0.0,
            blocks: 0.0,
            edges: 0.0,
            waves: 4.0,
            wobble_speed: 0.0,
            image: None,
        }
    }
}

impl View {
    fn effects(&self) -> Result<Effects, String> {
        let View {
            hue,
            hue_speed,
            grey,
            wobble,
            blur,
            blocks,
            edges,
            waves,
            wobble_speed,
            ref image,
        } = *self;
        if let Some(picture) = image {
            picture.image(0)?;
        }
        for (name, share) in [
            ("hue", hue),
            ("hue_speed", hue_speed),
            ("grey", grey),
            ("wobble", wobble),
            ("blur", blur),
            ("blocks", blocks),
            ("edges", edges),
            ("wobble_speed", wobble_speed),
        ] {
            if !(0.0..=1.0).contains(&share) {
                return Err(format!("effects.{name}: 0 to 1"));
            }
        }
        if !(1.0..=10.0).contains(&waves) {
            return Err("effects.waves: 1 to 10".into());
        }
        Ok(Effects {
            hue,
            hue_speed,
            grey,
            wobble,
            blur,
            blocks,
            edges,
            waves,
            wobble_speed,
            image: None,
        })
    }
}

fn up() -> Vec3 {
    [0.0, 1.0, 0.0]
}

fn front() -> Vec3 {
    [0.0, 0.0, 1.0]
}

impl Settings {
    /// Reads and checks a settings file.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_SETTINGS {
            return Err(format!("more than {MAX_SETTINGS} bytes"));
        }
        let settings: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        check_name(&settings.name)?;
        if let Some(hold) = &settings.grip {
            hold.grip()?;
        }
        if let Some(fit) = &settings.wear {
            fit.wear()?;
        }
        if let Some(view) = &settings.effects {
            view.effects()?;
        }
        Ok(settings)
    }
}

/// `a` and `b` as unit vectors at right angles. Nobody measures a right angle by eye: `a` counts, and `b` as far as it can follow.
fn directions(a: (&str, Vec3), b: (&str, Vec3)) -> Result<[Vec3; 2], String> {
    let direction = |(name, v): (&str, Vec3)| {
        let v = v.iter().all(|c| c.is_finite()).then(|| unit(v)).flatten();
        v.ok_or(format!("{name}: not a direction"))
    };
    let (first, second) = (direction(a)?, direction(b)?);
    let across = sub(second, scale(first, dot(second, first)));
    let across = (dot(across, across) > 0.01).then(|| unit(across)).flatten();
    Ok([
        first,
        across.ok_or(format!("{}: along {}, it has to look across", b.0, a.0))?,
    ])
}

/// The furthest from the model's origin that a wrist or a worn part may be, in metres.
const FAR: f32 = 10.0;

impl Hold {
    fn grip(&self) -> Result<Grip, String> {
        let [fingers, back] = directions(("grip.fingers", self.fingers), ("grip.back", self.back))?;
        if !self.wrist.iter().all(|c| c.abs() <= FAR) {
            return Err(format!("grip.wrist: more than {FAR} m away"));
        }
        Ok(Grip {
            position: self.wrist,
            rotation: rotation(back, scale(fingers, -1.0)),
        })
    }
}

impl Fit {
    fn wear(&self) -> Result<Wear, String> {
        let [up, front] = directions(("wear.up", self.up), ("wear.front", self.front))?;
        if !self.at.iter().all(|c| c.abs() <= FAR) {
            return Err(format!("wear.at: more than {FAR} m away"));
        }
        if !(0.01..=10.0).contains(&self.width) {
            return Err("wear.width: 0.01 to 10 m".into());
        }
        Ok(Wear {
            part: self.on,
            position: self.at,
            rotation: rotation(up, front),
            width: self.width,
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

/// Makes an item of the import of a plain model; refuses a model that holds more than an item may. `resolve` reads the
/// files that the settings name.
pub fn item(
    imported: &mut Imported,
    settings: &Settings,
    resolve: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<(), String> {
    let mut effects = settings.effects.as_ref().map(View::effects).transpose()?;
    if let (Some(effects), Some(picture)) = (&mut effects, settings.effects.as_ref().and_then(|v| v.image.as_ref())) {
        let texture = picture.add(imported, resolve)?;
        effects.image = Some(picture.image(texture)?);
    }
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
    let wear = settings.wear.as_ref().map(Fit::wear).transpose()?;
    model.role = Role::Item(Item { grip, wear, effects });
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
    fn a_worn_item_says_where_the_body_is_in_it() {
        let wear = |text: &str| {
            let settings = Settings::parse(&format!("name = \"x\"\n[wear]\n{text}")).unwrap();
            settings.wear.unwrap().wear().unwrap()
        };
        let hat = wear("on = \"head\"\nat = [0, 0.06, 0]\nwidth = 0.17");
        assert_eq!(
            (hat.part, hat.position, hat.width),
            (Part::Head, [0.0, 0.06, 0.0], 0.17)
        );
        assert!(near(rotate(hat.rotation, up()), up()) && near(rotate(hat.rotation, front()), front()));
        // A backpack modelled with its front away from who wears it, leaning a little.
        let bag = wear("on = \"back\"\nat = [0, 0.4, -0.1]\nwidth = 0.3\nup = [0, 2, 0]\nfront = [0, 0.1, -1]");
        assert!(near(rotate(bag.rotation, up()), up()) && near(rotate(bag.rotation, front()), [0.0, 0.0, -1.0]));
    }

    #[test]
    fn effects_left_out_are_none() {
        let settings = Settings::parse("name = \"x\"\n[effects]\ngrey = 0.5\nhue_speed = 1").unwrap();
        let e = settings.effects.unwrap().effects().unwrap();
        assert_eq!((e.grey, e.hue_speed, e.waves), (0.5, 1.0, 4.0));
        assert_eq!([e.hue, e.wobble, e.blur, e.blocks, e.edges, e.wobble_speed], [0.0; 6]);
    }

    #[test]
    fn hostile_settings_are_refused() {
        let hold = |wrist: &str, fingers: &str, back: &str| {
            format!("name = \"x\"\n[grip]\nwrist = {wrist}\nfingers = {fingers}\nback = {back}")
        };
        let wear = |on: &str, at: &str, width: &str, more: &str| {
            format!("name = \"x\"\n[wear]\non = {on}\nat = {at}\nwidth = {width}\n{more}")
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
            ("unknown variant", wear("\"tail\"", "[0, 0, 0]", "0.2", "")),
            ("wear.at", wear("\"head\"", "[0, -11, 0]", "0.2", "")),
            ("wear.width", wear("\"head\"", "[0, 0, 0]", "0", "")),
            ("wear.width", wear("\"head\"", "[0, 0, 0]", "nan", "")),
            ("wear.front", wear("\"back\"", "[0, 0, 0]", "0.2", "front = [0, 5, 0]")),
            ("wear.up", wear("\"back\"", "[0, 0, 0]", "0.2", "up = [0, 0, 0]")),
            (
                "missing field",
                "name = \"x\"\n[wear]\non = \"head\"\nat = [0, 0, 0]".into(),
            ),
            ("effects.blur", "name = \"x\"\n[effects]\nblur = 1.5".into()),
            ("effects.hue", "name = \"x\"\n[effects]\nhue = -0.1".into()),
            (
                "effects.wobble_speed",
                "name = \"x\"\n[effects]\nwobble_speed = nan".into(),
            ),
            ("effects.waves", "name = \"x\"\n[effects]\nwaves = 0".into()),
            ("effects.waves", "name = \"x\"\n[effects]\nwaves = 11".into()),
            ("unknown field", "name = \"x\"\n[effects]\nstrobe = 1".into()),
            (
                "effects.image.opacity",
                "name = \"x\"\n[effects.image]\nfile = \"a.png\"\nopacity = 1.5".into(),
            ),
            (
                "effects.image.spin",
                "name = \"x\"\n[effects.image]\nfile = \"a.png\"\nspin = nan".into(),
            ),
            (
                "unknown field",
                "name = \"x\"\n[effects.image]\nfile = \"a.png\"\nflash = 1".into(),
            ),
            ("missing field", "name = \"x\"\n[effects.image]\nspin = 1".into()),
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
