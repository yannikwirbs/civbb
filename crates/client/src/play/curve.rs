//! A curve (ADR 0317): a csv with what each frame shows of a part, a row for each.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use image::RgbaImage;

use super::measure::brightness_of;

/// The first line.
const HEAD: &str = "frame,t,pixels,red,green,blue,brightness";

/// The row of `frame` at `time`: of the pixels of `picture` that are `of` the part, how many there are, their mean
/// colour and brightness, 0 to 1; where there are none, those four are empty.
fn row(frame: u32, time: f64, picture: &RgbaImage, of: impl Fn(u32, u32) -> bool) -> String {
    let (mut count, mut sum, mut light) = (0u32, [0u64; 3], 0.0);
    for (x, y, pixel) in picture.enumerate_pixels() {
        if of(x, y) {
            count += 1;
            for (sum, &c) in sum.iter_mut().zip(&pixel.0) {
                *sum += u64::from(c);
            }
            light += brightness_of(pixel);
        }
    }
    // As the log rounds it.
    let t = (time * 1e4).round() / 1e4;
    let mean = |sum: f64| match count {
        0 => String::new(),
        n => format!("{:.4}", sum / f64::from(n) / 255.0),
    };
    let [r, g, b] = sum.map(|s| mean(s as f64));
    format!("{frame},{t},{count},{r},{g},{b},{}", mean(light))
}

/// A curve's file as it is written.
pub(super) struct Curve {
    out: BufWriter<File>,
}

impl Curve {
    /// Begins the file `path`.
    pub fn create(path: &Path) -> io::Result<Self> {
        let mut out = BufWriter::new(File::create(path)?);
        writeln!(out, "{HEAD}")?;
        Ok(Self { out })
    }

    /// Writes the row of `frame`.
    pub fn row(&mut self, frame: u32, time: f64, picture: &RgbaImage, of: impl Fn(u32, u32) -> bool) -> io::Result<()> {
        writeln!(self.out, "{}", row(frame, time, picture, of))
    }

    /// Writes what is still held.
    pub fn finish(mut self) -> io::Result<()> {
        self.out.flush()
    }
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    #[test]
    fn a_curve_is_of_its_part_only() {
        let inside = |x: u32, y: u32| (2..6).contains(&x) && (1..4).contains(&y);
        let picture = RgbaImage::from_fn(8, 8, |x, y| {
            let other = if inside(x, y) { 0 } else { 255 };
            Rgba([255, other, other, 255])
        });
        let found = row(7, 7.0 / 30.0, &picture, inside);
        assert_eq!(found, "7,0.2333,12,1.0000,0.0000,0.0000,0.2126");
        assert_eq!(row(8, 0.25, &picture, |_, _| false), "8,0.25,0,,,,");
    }
}
