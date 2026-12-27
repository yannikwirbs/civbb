//! An item's image over the view (ADR 0257): which one is shown, how gently it comes and goes, how finely it may be sampled, and
//! its disc before the eyes.

use std::f32::consts::TAU;

use civbb_format::item;
use civbb_protocol::thing::ThingId;
use civbb_render::overlay::Vertex;
use civbb_texture::{Texels, TextureImage};

use super::effects::{EASE, MAX_STEP};
use crate::comfort::LENS;

// The most that a client shows: guesses at what is comfortable, to be tuned in a headset. Sizes are tangents.
/// The view always shows through.
const OPACITY: f32 = 0.5;
/// The radius: the tangent of 35°.
const SIZE: f32 = 0.7;
/// The share of the size that it swings by.
const ZOOM: f32 = 0.3;
/// Turns per second.
const SPIN: f32 = 0.02;
/// Swings per second.
const SPEED: f32 = 0.12;
/// The texels of the longer side at most of what an image that turns or zooms is sampled from. With [`SPIN`], [`ZOOM`] and
/// [`SPEED`] that keeps even the finest pattern below 3 changes a second at every point of the view.
const FINEST: u32 = 64;
/// Segments of the disc.
const SEGMENTS: usize = 48;
/// The share of the radius up to which it is as opaque as it gets; from there it fades to the rim.
const SOLID: f32 = 0.9;

/// What the overlay pass draws of an image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    /// The island (by key) whose package has the texture.
    pub island: u64,
    /// The index of the texture in that package.
    pub texture: u32,
    /// How opaque, in the middle.
    pub opacity: f32,
    /// Its radius, as a tangent of the angle off the eye's axis.
    pub radius: f32,
    /// How far it has turned, in turns.
    pub turn: f32,
    /// The finest mip level that may be sampled; 0: as usual.
    pub level: f32,
}

/// The finest mip level of `texture` that an image which turns or zooms may be sampled from, `None` where it has no such
/// level. It holds whatever the levels hold, for the level's size bounds how fine a pattern can be.
pub(super) fn coarse_level(texture: Option<&TextureImage>) -> Option<f32> {
    let texture = texture?;
    let longer = texture.width.max(texture.height);
    let level = (0..32).find(|&l| longer >> l <= FINEST)?;
    match &texture.texels {
        // The upload makes all the mips.
        Texels::Rgba8(_) => Some(level as f32),
        Texels::Bc7(levels) => ((level as usize) < levels.len()).then_some(level as f32),
    }
}

/// The one image that is shown.
#[derive(Debug)]
struct Current {
    thing: ThingId,
    image: item::Image,
    level: f32,
    opacity: f32,
    turn: f32,
    phase: f32,
}

/// Which image is shown, one at a time: it stays until its thing no longer counts and it has faded to none.
#[derive(Debug, Default)]
pub(super) struct Fade(Option<Current>);

impl Fade {
    /// Moves on by `dt` seconds. `active` are the things that count and have an image, each with its [`coarse_level`];
    /// `island` finds a thing's island, without which there is nothing to show of it.
    pub(super) fn step(
        &mut self,
        dt: f32,
        mut active: impl Iterator<Item = (ThingId, item::Image, Option<f32>)> + Clone,
        strength: f32,
        island: impl Fn(ThingId) -> Option<u64>,
    ) -> Option<Picture> {
        let dt = dt.clamp(0.0, MAX_STEP);
        let all = active.clone();
        let counts = |thing| all.clone().any(|a| a.0 == thing);
        let over = |c: &Current| island(c.thing).is_none() || (c.opacity <= 0.0 && !counts(c.thing));
        if self.0.as_ref().is_some_and(over) {
            self.0 = None;
        }
        if self.0.is_none() {
            let (thing, mut image, level) = active.next()?;
            let moves = image.spin > 0.0 || image.zoom > 0.0;
            // Without a level that is coarse enough it is held still.
            if moves && level.is_none() {
                (image.spin, image.zoom) = (0.0, 0.0);
            }
            self.0 = Some(Current {
                thing,
                image,
                level: level.filter(|_| moves).unwrap_or(0.0),
                opacity: 0.0,
                turn: 0.0,
                phase: 0.0,
            });
        }
        let to = |c: &Current| match counts(c.thing) {
            true => c.image.opacity * OPACITY * strength.clamp(0.0, 1.0),
            false => 0.0,
        };
        let to = self.0.as_ref().map(to)?;
        let c = self.0.as_mut()?;
        let most = OPACITY / EASE * dt;
        c.opacity += (to - c.opacity).clamp(-most, most);
        c.turn = (c.turn + c.image.spin * SPIN * dt).rem_euclid(1.0);
        c.phase = (c.phase + c.image.speed * SPEED * dt).rem_euclid(1.0);
        let swing = 0.5 - 0.5 * (TAU * c.phase).cos();
        let opacity = c.opacity * (1.0 - c.image.pulse * swing);
        Some(Picture {
            island: island(c.thing)?,
            texture: c.image.texture,
            opacity,
            radius: c.image.size * SIZE * (1.0 - ZOOM * c.image.zoom * swing),
            turn: c.turn,
            level: c.level,
        })
        .filter(|p| c.opacity > 0.0 && p.radius > 0.0)
    }
}

/// The image's texture coordinates under the point `p` of the view.
fn uv([x, y]: [f32; 2], radius: f32, turn: f32) -> [f32; 2] {
    let (s, c) = (-TAU * turn).sin_cos();
    let [x, y] = [x, y].map(|v| 0.5 * v / radius);
    [0.5 + c * x - s * y, 0.5 + s * x + c * y]
}

/// Appends the disc of `picture` with its texture in bindless slot `texture` to `out`, in tangents of the angle off the eye's
/// axis ([`LENS`]): the same for both eyes, so far away.
pub(crate) fn draw(picture: &Picture, texture: u32, out: &mut Vec<Vertex>) {
    let at = |share: f32, i: usize, opacity: f32| {
        let (s, c) = (TAU * i as f32 / SEGMENTS as f32).sin_cos();
        let pos = [c, s].map(|v| v * share * picture.radius);
        Vertex {
            pos,
            uv: uv(pos, picture.radius, picture.turn),
            color: [1.0, 1.0, 1.0, opacity],
            texture,
            space: LENS,
            depth: 0.0,
            level: picture.level,
        }
    };
    let solid = picture.opacity;
    for i in 0..SEGMENTS {
        let [a, b] = [at(SOLID, i, solid), at(SOLID, i + 1, solid)];
        let [c, d] = [at(1.0, i + 1, 0.0), at(1.0, i, 0.0)];
        out.extend([at(0.0, i, solid), a, b, a, b, c, a, c, d]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 90.0;

    /// The most that a package may ask for.
    fn most() -> item::Image {
        item::Image {
            texture: 0,
            opacity: 1.0,
            size: 1.0,
            spin: 1.0,
            pulse: 1.0,
            zoom: 1.0,
            speed: 1.0,
        }
    }

    /// One step with the things of these ids, each at its most, its island its id.
    fn step(fade: &mut Fade, things: &[u16], strength: f32) -> Option<Picture> {
        let active = things.iter().map(|&t| (ThingId(t), most(), Some(2.0)));
        fade.step(DT, active, strength, |id| Some(u64::from(id.0)))
    }

    #[test]
    fn opacity_stays_in_its_cap_and_changes_gently() {
        let mut fade = Fade::default();
        let mut last = 0.0;
        // What easing and the pulse may change in a step.
        let rate = (OPACITY / EASE + OPACITY * 0.5 * TAU * SPEED) * DT * 1.001;
        let mut highest = 0.0f32;
        for i in 0..3000u32 {
            // Taken and let go at every frame for a while, then at odd moments.
            let on = if i < 500 {
                i.is_multiple_of(2)
            } else {
                !(i / 701).is_multiple_of(2)
            };
            let things: &[u16] = if on { &[1] } else { &[] };
            let now = step(&mut fade, things, 1.0).map_or(0.0, |p| p.opacity);
            assert!((0.0..=OPACITY).contains(&now), "{i}: {now}");
            assert!((now - last).abs() <= rate, "{i}: {last} to {now}");
            (last, highest) = (now, highest.max(now));
        }
        assert!(highest > 0.9 * OPACITY, "{highest}");
    }

    #[test]
    fn a_turning_and_zooming_image_stays_below_3_changes_a_second() {
        let mut fade = Fade::default();
        let mut last: Option<Picture> = None;
        let mut fastest = 0.0f32;
        // Two full swings and more.
        for i in 0..(3.0 / SPEED / DT) as u32 {
            let Some(now) = step(&mut fade, &[1], 1.0) else {
                continue;
            };
            if let Some(was) = last {
                // Points of the view just inside the image at both moments, all round.
                let r = now.radius.min(was.radius);
                for k in 0..16 {
                    let (s, c) = (TAU * k as f32 / 16.0).sin_cos();
                    let p = [c * r, s * r];
                    let [a, b] = [was, now].map(|q| uv(p, q.radius, q.turn));
                    // Two texels are the finest pattern that the level holds, so one change per second.
                    let texels = (a[0] - b[0]).hypot(a[1] - b[1]) * FINEST as f32 / DT;
                    fastest = fastest.max(texels / 2.0);
                    assert!(texels / 2.0 < 3.0, "{i}: {} Hz", texels / 2.0);
                }
            }
            last = Some(now);
        }
        assert!(fastest > 2.5, "the bound was not reached for: {fastest}");
    }

    #[test]
    fn strength_0_is_none_and_one_image_at_a_time() {
        let mut fade = Fade::default();
        for _ in 0..300 {
            assert_eq!(step(&mut fade, &[1, 2], 0.0), None);
        }
        for _ in 0..300 {
            assert_eq!(step(&mut fade, &[1, 2], 1.0).map(|p| p.island), Some(1));
        }
        // Another before it in the order does not push it aside.
        assert_eq!(step(&mut fade, &[0, 1], 1.0).map(|p| p.island), Some(1));
        let mut seen = Vec::new();
        for _ in 0..600 {
            if let Some(p) = step(&mut fade, &[2], 1.0) {
                seen.push((p.island, fade.0.as_ref().expect("shown").opacity));
            }
        }
        let turn = seen.iter().position(|s| s.0 == 2).expect("the other comes");
        assert!(turn > 0 && seen[..turn].iter().all(|s| s.0 == 1));
        assert!(seen[turn - 1].1 < OPACITY / EASE * DT * 1.001, "{:?}", seen[turn - 1]);
        assert!(seen[turn].1 <= OPACITY / EASE * DT * 1.001, "it comes from none");
        // Without its island there is nothing to show at once.
        assert_eq!(fade.step(DT, [].into_iter(), 1.0, |_| None), None);
    }

    #[test]
    fn without_a_coarse_level_it_is_held_still() {
        let texture = |side: u32, levels: usize| TextureImage {
            width: side,
            height: side,
            texels: Texels::Bc7(vec![Vec::new(); levels]),
        };
        assert_eq!(coarse_level(Some(&texture(64, 1))), Some(0.0));
        assert_eq!(coarse_level(Some(&texture(100, 7))), Some(1.0));
        assert_eq!(coarse_level(Some(&texture(4096, 13))), Some(6.0));
        assert_eq!(coarse_level(Some(&texture(4096, 6))), None);
        assert_eq!(coarse_level(None), None);
        let mut fade = Fade::default();
        let mut shown = None;
        for _ in 0..300 {
            let active = [(ThingId(1), most(), None)].into_iter();
            shown = fade.step(DT, active, 1.0, |_| Some(1));
        }
        let p = shown.expect("shown");
        assert_eq!((p.turn, p.radius, p.level), (0.0, SIZE, 0.0));
    }
}
