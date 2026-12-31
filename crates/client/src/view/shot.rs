//! What a driven run can ask of its last frame (ADR 0314): pictures from several cameras, and which island, mesh and
//! material each pixel of them shows.

use civbb_render::{Error, Result};
use image::RgbaImage;

use crate::extract::Camera;

/// A picture to take of the last frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shot {
    /// From where, as another player would see it: the player with its head, without menu, names, marks, vignette and
    /// view effects. Its `clear` and `stage` are not read. `None` is the frame's own view, as drawn.
    pub camera: Option<Camera>,
    /// Whether to say what each pixel shows.
    pub mask: bool,
}

/// A [`Shot`] taken.
#[derive(Debug)]
pub struct Taken {
    /// The picture.
    pub picture: RgbaImage,
    /// What it shows, if the shot asked.
    pub mask: Option<Mask>,
}

/// What a pixel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Part {
    /// The island's place in [`crate::frame::Runtime::islands`], a world's included.
    pub island: usize,
    /// The mesh in the package's document.
    pub mesh: u32,
    /// The material there: the one an animated slot shows.
    pub material: u32,
}

/// The [`Part`] of every pixel of a picture.
#[derive(Debug)]
pub struct Mask {
    parts: Vec<Part>,
    /// Per pixel, rows from the top: 0 for none, else the part's place in `parts` plus one.
    pixels: Vec<u32>,
    width: u32,
}

impl Mask {
    /// The parts the picture shows, sorted, each once.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// What the pixel shows; `None` for the background, a mirror's surface with nothing behind it and outside the
    /// picture.
    pub fn at(&self, x: u32, y: u32) -> Option<Part> {
        if x >= self.width {
            return None;
        }
        let n = *self.pixels.get((y as usize) * (self.width as usize) + x as usize)?;
        self.parts.get((n as usize).checked_sub(1)?).copied()
    }

    /// The picture's width and height.
    pub fn size(&self) -> [u32; 2] {
        [self.width, self.pixels.len() as u32 / self.width.max(1)]
    }

    /// The mask of `raw`, `width` pixels wide, `place` giving each island's; what it has none for is none.
    pub(crate) fn new(raw: &Numbered, width: u32, place: impl Fn(u64) -> Option<usize>) -> Self {
        let named: Vec<Option<Part>> = (raw.parts.iter())
            .map(|&(key, mesh, material)| place(key).map(|island| Part { island, mesh, material }))
            .collect();
        let mut parts: Vec<Part> = named.iter().flatten().copied().collect();
        parts.sort_unstable();
        parts.dedup();
        let number = |p: Part| parts.binary_search(&p).map_or(0, |k| k as u32 + 1);
        let numbers: Vec<u32> = std::iter::once(0)
            .chain(named.iter().map(|p| p.map_or(0, number)))
            .collect();
        let pixels = raw.pixels.iter().map(|&n| numbers[n as usize]).collect();
        Mask { parts, pixels, width }
    }
}

/// A mask as the render thread has it, naming islands by their entries.
pub(crate) struct Numbered {
    /// An island's entity bits, a mesh and a material.
    pub(crate) parts: Vec<(u64, u32, u32)>,
    /// Per pixel: 0 for none, else the place in `parts` plus one.
    pub(crate) pixels: Vec<u32>,
}

/// The picture of `pixels` as the render target has them (BGRA), `width` by `height`.
pub(super) fn rgba(mut pixels: Vec<u8>, [width, height]: [u32; 2]) -> Result<RgbaImage> {
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        p[3] = 255;
    }
    RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| Error::Target("the picture has not the target's size".into()))
}
