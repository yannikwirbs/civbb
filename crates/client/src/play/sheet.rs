//! A contact sheet (ADR 0317): small pictures in rows, at most 1600 x 900, the time above each.

use image::{Rgba, RgbaImage, imageops};

/// The most pictures of a sheet.
pub(super) const PICTURES: usize = 100;
/// The most pixels of a sheet.
const MOST: [u32; 2] = [1600, 900];
/// The height of the strip above each picture, for its time.
const STRIP: u32 = 18;
/// The least width of a place, for the text.
const LEAST: u32 = 90;
/// How many pictures a sheet without an end is reckoned with.
const RECKONED: usize = 25;
const BACK: Rgba<u8> = Rgba([24, 24, 24, 255]);
const TEXT: Rgba<u8> = Rgba([230, 230, 230, 255]);
/// `0` to `9` and `.`: rows of 5 pixels from the top, the left one the highest bit.
const GLYPHS: [[u8; 7]; 11] = [
    [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
    [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
    [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
    [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
    [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
    [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
    [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
    [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
    [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c],
];

/// Draws digits and dots, each pixel of a glyph 2 by 2, from `x`, `y` on; what is outside `picture` or past `width`
/// is left out.
fn write(picture: &mut RgbaImage, x: u32, y: u32, width: u32, text: &str) {
    for (at, c) in text.chars().enumerate() {
        let glyph = match c {
            '.' => 10,
            c => c.to_digit(10).map_or(10, |d| d as usize),
        };
        for (row, bits) in GLYPHS[glyph].iter().enumerate() {
            for column in (0..5).filter(|c| bits & (0x10 >> c) != 0) {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let left = at as u32 * 12 + column * 2 + dx;
                    let (px, py) = (x + left, y + row as u32 * 2 + dy);
                    if left < width && px < picture.width() && py < picture.height() {
                        picture.put_pixel(px, py, TEXT);
                    }
                }
            }
        }
    }
}

/// How large a picture of `size` is in a place of `place`: as it was, or smaller in its own shape.
fn fit(size: [u32; 2], place: [u32; 2]) -> [u32; 2] {
    let scale = (0..2)
        .map(|k| f64::from(place[k]) / f64::from(size[k]))
        .fold(1.0, f64::min);
    size.map(|s| ((f64::from(s) * scale + 1e-6) as u32).max(1))
}

/// The columns of `count` pictures of `size`, and the largest each can be: the square root of the count rounded up,
/// another number only where the pictures get larger by it.
fn layout(count: usize, size: [u32; 2]) -> (u32, [u32; 2]) {
    let count = count.max(1) as u32;
    let place = |columns: u32| {
        let rows = count.div_ceil(columns);
        let room = [MOST[0] / columns, (MOST[1] / rows).saturating_sub(STRIP)];
        let fits = columns * LEAST <= MOST[0] && room[1] > 0;
        fits.then(|| fit(size, room))
    };
    let mut columns = f64::from(count).sqrt().ceil() as u32;
    let mut best = place(columns).unwrap_or([1, 1]);
    for other in 1..=count.min(MOST[0] / LEAST) {
        if let Some(found) = place(other).filter(|p| p[0] > best[0]) {
            (columns, best) = (other, found);
        }
    }
    (columns, best)
}

/// `picture` made to fit `place`, the large one let go.
fn small(picture: &RgbaImage, place: [u32; 2]) -> RgbaImage {
    let [width, height] = fit(picture.dimensions().into(), place);
    if (width, height) == picture.dimensions() {
        return picture.clone();
    }
    imageops::thumbnail(picture, width, height)
}

/// A sheet that takes pictures.
pub(super) struct Sheet {
    /// How many it is reckoned to hold.
    count: usize,
    /// Places of the times after the dot.
    places: usize,
    /// Every picture, already small, with its time.
    cells: Vec<(RgbaImage, String)>,
}

impl Sheet {
    /// A sheet of `count` pictures, where that is known.
    pub fn new(count: Option<usize>, places: usize) -> Self {
        Self {
            count: count.unwrap_or(RECKONED),
            places,
            cells: Vec::new(),
        }
    }

    /// Takes the picture of `time`; false, and not taken, where it is full.
    pub fn add(&mut self, picture: &RgbaImage, time: f64) -> bool {
        if self.cells.len() >= PICTURES {
            return false;
        }
        let (_, place) = layout(self.count, picture.dimensions().into());
        let places = self.places;
        self.cells.push((small(picture, place), format!("{time:.places$}")));
        true
    }

    /// The sheet of what there is.
    pub fn picture(&self) -> RgbaImage {
        let size = self.cells.first().map_or([1, 1], |c| c.0.dimensions().into());
        let (columns, place) = layout(self.cells.len(), size);
        let columns = columns.min(self.cells.len().max(1) as u32);
        let rows = (self.cells.len() as u32).div_ceil(columns).max(1);
        let [width, height] = [place[0].max(LEAST), place[1] + STRIP];
        let mut sheet = RgbaImage::from_pixel(columns * width, rows * height, BACK);
        for (k, (picture, time)) in self.cells.iter().enumerate() {
            let (x, y) = (k as u32 % columns * width, k as u32 / columns * height);
            write(&mut sheet, x + 4, y + 2, width - 4, time);
            imageops::replace(&mut sheet, &small(picture, place), i64::from(x), i64::from(y + STRIP));
        }
        sheet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(width: u32, height: u32, grey: u8) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba([grey, grey, grey, 255]))
    }

    fn sheet(count: Option<usize>, pictures: usize, width: u32, height: u32) -> RgbaImage {
        let mut sheet = Sheet::new(count, 2);
        for k in 0..pictures {
            assert!(sheet.add(&plain(width, height, 200), k as f64 / 10.0));
        }
        sheet.picture()
    }

    #[test]
    fn a_sheet_has_every_picture_with_its_time() {
        let greys = [40u8, 80, 120, 160, 200];
        let mut sheet = Sheet::new(Some(5), 2);
        for (k, grey) in greys.into_iter().enumerate() {
            assert!(sheet.add(&plain(160, 90, grey), 14.0 + k as f64 / 10.0));
        }
        let picture = sheet.picture();
        assert_eq!(picture.dimensions(), (3 * 160, 2 * (90 + STRIP)));
        let mut strips = Vec::new();
        for (k, grey) in greys.into_iter().enumerate() {
            let (x, y) = (k as u32 % 3 * 160, k as u32 / 3 * (90 + STRIP));
            assert_eq!(picture.get_pixel(x + 80, y + STRIP + 45).0[0], grey, "{k}");
            let strip = imageops::crop_imm(&picture, x, y, 160, STRIP).to_image();
            assert!(strip.pixels().any(|&p| p == TEXT), "{k}");
            strips.push(strip);
        }
        assert_ne!(strips[1], strips[2], "14.10 and 14.20");
    }

    #[test]
    fn a_sheet_is_at_most_1600_by_900() {
        let within = |p: &RgbaImage| p.width() <= MOST[0] && p.height() <= MOST[1];
        for (count, pictures, width, height) in [
            (Some(100), 100, 640, 360),
            (Some(7), 7, 1440, 2560),
            (Some(1), 1, 2560, 1440),
            (None, 30, 640, 360),
        ] {
            let picture = sheet(count, pictures, width, height);
            assert!(within(&picture), "{pictures}: {:?}", picture.dimensions());
            let inside = picture.pixels().filter(|p| p.0[0] == 200).count();
            assert!(inside > 100 * pictures, "{pictures}");
        }
        assert_eq!(sheet(Some(1), 1, 2560, 1440).dimensions(), (1568, 900));
        assert_eq!(sheet(Some(1), 1, 100, 50).dimensions(), (100, 50 + STRIP));
        assert!(!{
            let mut full = Sheet::new(Some(100), 2);
            (0..101).all(|k| full.add(&plain(16, 16, 200), f64::from(k)))
        });
    }

    #[test]
    fn digits_can_be_read() {
        // Every second pixel of every second row: a glyph's own 5 by 7, a column between two.
        let drawing = [
            ".###.  ..#..  .###.  #####  ...#.  #####  ..##.  #####  .###.  .###.  .....",
            "#...#  .##..  #...#  ...#.  ..##.  #....  .#...  ....#  #...#  #...#  .....",
            "#..##  ..#..  ....#  ..#..  .#.#.  ####.  #....  ...#.  #...#  #...#  .....",
            "#.#.#  ..#..  ...#.  ...#.  #..#.  ....#  ####.  ..#..  .###.  .####  .....",
            "##..#  ..#..  ..#..  ....#  #####  ....#  #...#  .#...  #...#  ....#  .....",
            "#...#  ..#..  .#...  #...#  ...#.  #...#  #...#  .#...  #...#  ...#.  .##..",
            ".###.  .###.  #####  .###.  ...#.  .###.  .###.  .#...  .###.  .##..  .##..",
        ];
        let mut picture = plain(132, 14, 0);
        write(&mut picture, 0, 0, 132, "0123456789.");
        for (row, line) in drawing.iter().enumerate() {
            for (glyph, five) in line.split_whitespace().enumerate() {
                let read: String = (0..5)
                    .map(|c| {
                        let p = picture.get_pixel(glyph as u32 * 12 + c * 2 + 1, row as u32 * 2 + 1);
                        if *p == TEXT { '#' } else { '.' }
                    })
                    .collect();
                assert_eq!(read, five, "glyph {glyph}, row {row}");
            }
        }
    }
}
