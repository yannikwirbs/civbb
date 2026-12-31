//! Numbers out of pictures, for expectations (ADR 0316): how much of two differs, and how bright one is.

use image::{Rgba, RgbaImage};

/// How far a colour channel is off before a pixel differs, of 255.
const OFF: u8 = 8;

/// The pixels of `area`, x, y, width, height, or of the whole picture.
fn pixels(picture: &RgbaImage, area: Option<[u32; 4]>) -> Result<impl Iterator<Item = (u32, u32)> + use<>, String> {
    let (width, height) = picture.dimensions();
    let [x, y, w, h] = area.unwrap_or([0, 0, width, height]);
    let inside = |from: u32, size: u32, of: u32| size > 0 && from.checked_add(size).is_some_and(|end| end <= of);
    if !inside(x, w, width) || !inside(y, h, height) {
        return Err(format!(
            "`area` [{x}, {y}, {w}, {h}] is not inside a picture of {width} by {height}"
        ));
    }
    Ok((y..y + h).flat_map(move |y| (x..x + w).map(move |x| (x, y))))
}

/// Whether two pixels differ: a colour channel is more than [`OFF`] off.
pub(super) fn differs(a: &Rgba<u8>, b: &Rgba<u8>) -> bool {
    (0..3).any(|c| a.0[c].abs_diff(b.0[c]) > OFF)
}

/// The share, 0 to 1, of the pixels of `area` that differ between `a` and `b`.
pub(super) fn share(a: &RgbaImage, b: &RgbaImage, area: Option<[u32; 4]>) -> Result<f64, String> {
    if a.dimensions() != b.dimensions() {
        let (a, b) = (a.dimensions(), b.dimensions());
        return Err(format!(
            "pictures of {} by {} and {} by {} can't be compared",
            a.0, a.1, b.0, b.1
        ));
    }
    let (mut all, mut different) = (0u32, 0u32);
    for (x, y) in pixels(a, area)? {
        all += 1;
        different += u32::from(differs(a.get_pixel(x, y), b.get_pixel(x, y)));
    }
    Ok(f64::from(different) / f64::from(all))
}

/// How bright a pixel is, 0 to 255.
pub(super) fn brightness_of(pixel: &Rgba<u8>) -> f64 {
    let [r, g, b, _] = pixel.0;
    0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)
}

/// The mean brightness of `area`, 0 to 1.
pub(super) fn brightness(picture: &RgbaImage, area: Option<[u32; 4]>) -> Result<f64, String> {
    let (mut all, mut sum) = (0u32, 0.0);
    for (x, y) in pixels(picture, area)? {
        all += 1;
        sum += brightness_of(picture.get_pixel(x, y));
    }
    Ok(sum / f64::from(all) / 255.0)
}
