//! The difference of two moments of a run (ADR 0317): which pixels changed and which parts of what they belong to.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::rc::Rc;

use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use super::cameras::Camera;
use super::measure::{brightness_of, differs};
use super::scenario::Step;
use crate::frame::Runtime;
use crate::view::{Part, Taken};

/// The file of the run folder that has a line for each difference.
pub(super) const FILE: &str = "diffs.jsonl";
/// The most differences.
const DIFFS: usize = 100;

/// A difference as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDiff {
    name: String,
    between: Vec<toml::Value>,
    camera: Option<String>,
}

/// One of the two moments of a difference.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Moment {
    /// Simulated seconds.
    Time(f32),
    /// The picture a step takes.
    Picture(String),
}

/// What differs between two moments of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Diff {
    pub(super) name: String,
    between: [Moment; 2],
    /// The place in the scenario's cameras; `None` is the run's own view.
    camera: Option<usize>,
}

/// Whether `name` can be a difference's or a film's: 1 to 32 letters, digits, `-` or `_`.
pub(super) fn plain_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    !name.is_empty() && name.len() <= 32 && name.chars().all(plain)
}

/// The place of the camera `name` in the scenario's.
pub(super) fn camera_place(name: &str, cameras: &[Camera]) -> Result<usize, String> {
    let place = cameras.iter().position(|c| c.name == name);
    place.ok_or_else(|| {
        let there: Vec<&str> = cameras.iter().map(|c| c.name.as_str()).collect();
        let there = if there.is_empty() {
            "none".into()
        } else {
            there.join(", ")
        };
        format!("there is no camera `{name}`; there are: {there}")
    })
}

impl RawDiff {
    fn checked(self, cameras: &[Camera], steps: &[Step]) -> Result<Diff, String> {
        if !plain_name(&self.name) {
            return Err("a difference's name is 1 to 32 letters, digits, `-` or `_`".into());
        }
        let moment = |value: &toml::Value| {
            let time = match value {
                toml::Value::String(name) => {
                    let takes = |s: &&Step| matches!(s, Step::Picture(n) if n == name);
                    return match steps.iter().filter(takes).count() {
                        0 => Err(format!("no step takes a picture `{name}`")),
                        1 => Ok(Moment::Picture(name.clone())),
                        n => Err(format!("{n} steps take a picture `{name}`")),
                    };
                }
                toml::Value::Integer(n) => *n as f32,
                toml::Value::Float(n) => *n as f32,
                _ => f32::NAN,
            };
            let good = time.is_finite() && time >= 0.0;
            good.then_some(Moment::Time(time))
                .ok_or_else(|| "a moment of `between` is seconds from 0, or a picture's name".to_owned())
        };
        let [a, b] = self.between.as_slice() else {
            return Err(format!("`between` is two moments, not {}", self.between.len()));
        };
        let between = [moment(a)?, moment(b)?];
        if between[0] == between[1] {
            return Err("`between` is the same moment twice".into());
        }
        let camera = self.camera.map(|name| camera_place(&name, cameras)).transpose()?;
        Ok(Diff {
            name: self.name,
            between,
            camera,
        })
    }
}

/// The differences of a scenario with these cameras and steps.
pub(super) fn read(values: Vec<toml::Value>, cameras: &[Camera], steps: &[Step]) -> Result<Vec<Diff>, String> {
    if values.len() > DIFFS {
        return Err(format!("`diffs` has more than {DIFFS}"));
    }
    let mut diffs: Vec<Diff> = Vec::new();
    for (k, value) in values.into_iter().enumerate() {
        let raw = RawDiff::deserialize(value).map_err(|e| e.to_string());
        let diff = raw.and_then(|r| r.checked(cameras, steps)).and_then(|d| {
            let new = diffs.iter().all(|o| o.name != d.name);
            new.then_some(d)
                .ok_or_else(|| "a second difference of this name".into())
        });
        diffs.push(diff.map_err(|e| format!("diff {}: {}", k + 1, e.trim_end()))?);
    }
    Ok(diffs)
}

/// What a pixel belongs to, by name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct Named {
    /// `world` or `avatar n`.
    pub who: String,
    pub mesh: String,
    pub material: String,
}

/// The name of entry `index`, with its number where another has the same.
fn name_of<'a>(mut names: impl Iterator<Item = &'a str> + Clone, index: u32) -> String {
    match names.clone().nth(index as usize) {
        None => format!("#{index}"),
        Some(name) if names.by_ref().filter(|&n| n == name).count() > 1 => format!("{name}#{index}"),
        Some(name) => name.into(),
    }
}

/// Whom the island at `place` is: `avatar n`, or `world`.
fn who_of(runtime: &Runtime, place: usize) -> String {
    let islands = runtime.islands();
    match islands.get(place) {
        Some(island) if island.id != u64::MAX => {
            let before = islands[..place].iter().filter(|i| i.id != u64::MAX).count();
            format!("avatar {}", before + 1)
        }
        _ => "world".into(),
    }
}

/// The names of the meshes and materials of `who`, as [`named`] says them; `None` where there is no such island.
pub(super) fn names_of(runtime: &Runtime, who: &str) -> Option<[Vec<String>; 2]> {
    let place = (0..runtime.islands().len()).find(|&k| who_of(runtime, k) == who)?;
    let document = runtime.package_at(place).map(|p| &p.avatar);
    let meshes = document.map_or(&[][..], |d| &d.meshes);
    let materials = document.map_or(&[][..], |d| &d.materials);
    let all = |names: Vec<&str>| {
        (0..names.len() as u32)
            .map(|k| name_of(names.iter().copied(), k))
            .collect()
    };
    Some([
        all(meshes.iter().map(|m| m.name.as_str()).collect()),
        all(materials.iter().map(|m| m.name.as_str()).collect()),
    ])
}

/// The names of `part`, in the frame it was seen in.
pub(super) fn named(runtime: &Runtime, part: Part) -> Named {
    let document = runtime.package_at(part.island).map(|p| &p.avatar);
    let meshes = document.map_or(&[][..], |d| &d.meshes);
    let materials = document.map_or(&[][..], |d| &d.materials);
    Named {
        who: who_of(runtime, part.island),
        mesh: name_of(meshes.iter().map(|m| m.name.as_str()), part.mesh),
        material: name_of(materials.iter().map(|m| m.name.as_str()), part.material),
    }
}

/// What a picture showed.
pub(super) struct Seen {
    pub frame: u32,
    pub picture: RgbaImage,
    pub parts: Vec<Named>,
    /// Per pixel, rows from the top: 0 for none, else the place in `parts` plus one. The menu, names and vignette of
    /// the own view are in no part: their pixels count for what is behind them.
    pub pixels: Vec<u32>,
}

impl Seen {
    /// What `taken` in `frame`, the runtime's last, shows.
    pub fn new(frame: u32, taken: &Taken, runtime: &Runtime) -> Result<Self, String> {
        let mask = taken.mask.as_ref().ok_or("the picture says nothing of its pixels")?;
        let listed = mask.parts();
        let [width, height] = mask.size();
        let at = |(x, y): (u32, u32)| {
            let place = mask.at(x, y).and_then(|p| listed.binary_search(&p).ok());
            place.map_or(0, |k| k as u32 + 1)
        };
        let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        Ok(Self {
            frame,
            picture: taken.picture.clone(),
            parts: listed.iter().map(|&p| named(runtime, p)).collect(),
            pixels: places.map(at).collect(),
        })
    }
}

/// A part of either picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Changed {
    #[serde(flatten)]
    pub named: Named,
    /// Pixels that show it in either picture.
    pub pixels: u32,
    /// Those of them that changed.
    pub changed: u32,
    pub share: f64,
}

/// What changed between two pictures.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Difference {
    /// Of the picture's pixels.
    pub share: f64,
    /// x, y, width, height of what changed.
    pub r#box: Option<[u32; 4]>,
    /// Every part either picture shows, the most changed first.
    pub parts: Vec<Changed>,
}

/// A line of [`FILE`].
#[derive(Serialize, Deserialize)]
pub(super) struct Line {
    pub diff: String,
    pub from: u32,
    pub to: u32,
    /// `None` is the run's own view.
    pub camera: Option<String>,
    #[serde(flatten)]
    pub found: Difference,
}

/// `changed` of `all`, to 4 places.
fn share(changed: u32, all: u32) -> f64 {
    (f64::from(changed) / f64::from(all.max(1)) * 1e4).round() / 1e4
}

/// What changed from `a` to `b`.
pub(super) fn compare(a: &Seen, b: &Seen) -> Result<Difference, String> {
    let (size, other) = (a.picture.dimensions(), b.picture.dimensions());
    if size != other {
        return Err(format!(
            "pictures of {} by {} and {} by {} can't be compared",
            size.0, size.1, other.0, other.1
        ));
    }
    let mut names: Vec<&Named> = a.parts.iter().chain(&b.parts).collect();
    names.sort_unstable();
    names.dedup();
    let places = |seen: &Seen| -> Vec<usize> {
        let place = |p| names.binary_search(&p).expect("listed");
        seen.parts.iter().map(place).collect()
    };
    let (in_a, in_b) = (places(a), places(b));
    let mut counts = vec![(0u32, 0u32); names.len()];
    let mut changed = 0;
    // Left, top, right, bottom, both ends in it.
    let mut bounds: Option<[u32; 4]> = None;
    let pixels = a.picture.enumerate_pixels().zip(b.picture.pixels());
    for (((x, y, p), q), (&first, &second)) in pixels.zip(a.pixels.iter().zip(&b.pixels)) {
        let differs = differs(p, q);
        if differs {
            changed += 1;
            let [left, top, right, bottom] = bounds.unwrap_or([x, y, x, y]);
            bounds = Some([left.min(x), top.min(y), right.max(x), bottom.max(y)]);
        }
        let first = first.checked_sub(1).map(|k| in_a[k as usize]);
        let second = second.checked_sub(1).map(|k| in_b[k as usize]);
        for part in [first, second.filter(|&s| Some(s) != first)].into_iter().flatten() {
            counts[part].0 += 1;
            counts[part].1 += u32::from(differs);
        }
    }
    let mut parts: Vec<Changed> = (names.into_iter().zip(counts))
        .filter(|(_, (pixels, _))| *pixels > 0)
        .map(|(named, (pixels, changed))| Changed {
            named: named.clone(),
            pixels,
            changed,
            share: share(changed, pixels),
        })
        .collect();
    // Stable: equals stay sorted by name.
    parts.sort_by_key(|p| std::cmp::Reverse(p.changed));
    Ok(Difference {
        share: share(changed, size.0 * size.1),
        r#box: bounds.map(|[left, top, right, bottom]| [left, top, right - left + 1, bottom - top + 1]),
        parts,
    })
}

/// Room for what a number loses as text.
const EPSILON: f64 = 1e-9;
/// The most parts a failure names.
const NAMED: usize = 5;

/// An expectation on a difference.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Test {
    pub name: String,
    /// Whose parts are meant; empty is anybody's.
    pub who: Vec<String>,
    pub mesh: Option<String>,
    pub material: Option<String>,
    pub least: Option<f64>,
    pub most: Option<f64>,
}

impl Test {
    /// Judges it by the folder's [`FILE`]: what is wrong, if anything, and the two frames that were compared. The inner
    /// `Err` says what the run doesn't have.
    #[allow(clippy::type_complexity)]
    pub fn judge(&self, folder: &Path) -> Result<Result<(Option<String>, [u32; 2]), String>, String> {
        let path = folder.join(FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let name = &self.name;
        for line in text.lines() {
            let line: Line = serde_json::from_str(line).map_err(|e| format!("{}: {e}", path.display()))?;
            if line.diff != *name {
                continue;
            }
            let frames = [line.from, line.to];
            return Ok(self.share(&line.found).map(|share| (self.wrong(share), frames)));
        }
        Ok(Err(format!("the run has no difference `{name}`")))
    }

    /// The share that changed of what is meant.
    fn share(&self, found: &Difference) -> Result<f64, String> {
        if self.who.is_empty() && self.mesh.is_none() && self.material.is_none() {
            return Ok(found.share);
        }
        let meant = |p: &&Changed| {
            (self.who.is_empty() || self.who.contains(&p.named.who))
                && self.mesh.as_ref().is_none_or(|m| *m == p.named.mesh)
                && self.material.as_ref().is_none_or(|m| *m == p.named.material)
        };
        let (pixels, changed) = (found.parts.iter().filter(meant))
            .fold((0, 0), |(pixels, changed), p| (pixels + p.pixels, changed + p.changed));
        if pixels > 0 {
            return Ok(f64::from(changed) / f64::from(pixels));
        }
        let there: Vec<String> = (found.parts.iter().take(NAMED))
            .map(|p| format!("{} {} {}", p.named.who, p.named.mesh, p.named.material))
            .collect();
        let there = if there.is_empty() {
            "none".into()
        } else {
            there.join(", ")
        };
        Err(format!("`{}` shows no {}; there are: {there}", self.name, self.meant()))
    }

    /// How a message names what is meant.
    fn meant(&self) -> String {
        let who = match self.who.as_slice() {
            [] => None,
            [one] => Some(one.as_str()),
            _ => Some("avatars"),
        };
        let words: Vec<&str> = [who, self.mesh.as_deref(), self.material.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        if words.is_empty() {
            "the picture".into()
        } else {
            words.join(" ")
        }
    }

    fn wrong(&self, share: f64) -> Option<String> {
        let least = self.least.is_none_or(|n| share >= n - EPSILON);
        let most = self.most.is_none_or(|n| share <= n + EPSILON);
        let bounds = [
            self.least.map(|n| format!("at least {n}")),
            self.most.map(|n| format!("at most {n}")),
        ];
        let expected: Vec<String> = bounds.into_iter().flatten().collect();
        (!least || !most).then(|| {
            format!(
                "`{}`: expected {} of {} to change, found {share:.4}",
                self.name,
                expected.join(" and "),
                self.meant()
            )
        })
    }
}

/// `b` in grey at a quarter of its brightness, what changed since `a` from dark red over yellow to white by how much.
pub(super) fn heat(a: &RgbaImage, b: &RgbaImage) -> RgbaImage {
    RgbaImage::from_fn(b.width(), b.height(), |x, y| {
        let (p, q) = (a.get_pixel(x, y), b.get_pixel(x, y));
        if !differs(p, q) {
            let grey = (brightness_of(q) / 4.0) as u8;
            return Rgba([grey, grey, grey, 255]);
        }
        let most = (0..3).map(|c| p.0[c].abs_diff(q.0[c])).max().unwrap_or(0);
        // 0 to 2: dark red to yellow, then to white.
        let t = f32::from(most) / 255.0 * 2.0;
        let to = |from: f32, to: f32, t: f32| (from + (to - from) * t.clamp(0.0, 1.0)) as u8;
        Rgba([to(128.0, 255.0, t), to(0.0, 255.0, t), to(0.0, 255.0, t - 1.0), 255])
    })
}

/// A difference whose moments a run has yet to come to.
pub(super) struct Waiting {
    pub diff: Diff,
    /// The camera's name.
    camera: Option<String>,
    /// The frames of the moments that are times.
    at: [Option<u32>; 2],
    taken: [bool; 2],
    /// Shared with the others that compare from the same view and frame.
    first: Option<Rc<Seen>>,
}

impl Waiting {
    /// `diff` in a scenario with `cameras`, `frame` giving a time's.
    pub fn new(diff: &Diff, cameras: &[Camera], frame: impl Fn(&f32) -> u32) -> Self {
        let at = |m: &Moment| match m {
            Moment::Time(t) => Some(frame(t)),
            Moment::Picture(_) => None,
        };
        Self {
            camera: diff.camera.map(|k| cameras[k].name.clone()),
            at: [at(&diff.between[0]), at(&diff.between[1])],
            diff: diff.clone(),
            taken: [false; 2],
            first: None,
        }
    }

    /// The place in the scenario's cameras of the one that looks.
    pub fn camera(&self) -> Option<usize> {
        self.diff.camera
    }

    /// Whether a moment is in `frame`: by its time, or because `step` takes a picture of this name.
    pub fn now(&mut self, frame: u32, step: Option<&str>) -> Result<bool, String> {
        let mut now = 0;
        for k in 0..2 {
            let here = match &self.diff.between[k] {
                Moment::Time(_) => self.at[k].is_some_and(|f| f <= frame),
                Moment::Picture(name) => step == Some(name.as_str()),
            };
            if here && !self.taken[k] {
                self.taken[k] = true;
                now += 1;
            }
        }
        if now > 1 {
            return Err(self.one_frame(frame));
        }
        Ok(now == 1)
    }

    fn one_frame(&self, frame: u32) -> String {
        format!("diff {}: both moments are in frame {frame}", self.diff.name)
    }

    /// Whether a time is still to come.
    pub fn pending(&self) -> bool {
        (0..2).any(|k| self.at[k].is_some() && !self.taken[k])
    }

    /// What the picture of a moment showed: at the second one the line and the heat image.
    pub fn seen(&mut self, seen: Rc<Seen>) -> Result<Option<(Line, RgbaImage)>, String> {
        let Some(first) = self.first.take() else {
            self.first = Some(seen);
            return Ok(None);
        };
        if first.frame == seen.frame {
            return Err(self.one_frame(seen.frame));
        }
        let found = compare(&first, &seen).map_err(|e| format!("diff {}: {e}", self.diff.name))?;
        let line = Line {
            diff: self.diff.name.clone(),
            from: first.frame,
            to: seen.frame,
            camera: self.camera.clone(),
            found,
        };
        Ok(Some((line, heat(&first.picture, &seen.picture))))
    }
}

/// Appends `line` to the folder's [`FILE`].
pub(super) fn append(folder: &Path, line: &Line) -> Result<(), String> {
    let path = folder.join(FILE);
    let at = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = OpenOptions::new().append(true).create(true).open(&path).map_err(at)?;
    let text = serde_json::to_string(line).map_err(|e| e.to_string())?;
    writeln!(file, "{text}").map_err(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part's number, a rectangle and its grey.
    type Painted = (u32, [u32; 4], u8);

    /// 10 by 4 pixels, black and of no part but for `rects`, later ones on top.
    fn seen(frame: u32, rects: &[Painted]) -> Seen {
        let mut picture = RgbaImage::from_pixel(10, 4, Rgba([0, 0, 0, 255]));
        let mut pixels = vec![0; 40];
        for &(part, [x, y, w, h], grey) in rects {
            for (x, y) in (y..y + h).flat_map(|y| (x..x + w).map(move |x| (x, y))) {
                picture.put_pixel(x, y, Rgba([grey, grey, grey, 255]));
                pixels[(y * 10 + x) as usize] = part;
            }
        }
        let parts = ["A", "B", "C"].map(|m| Named {
            who: "avatar 1".into(),
            mesh: "Body".into(),
            material: m.into(),
        });
        Seen {
            frame,
            picture,
            parts: parts.to_vec(),
            pixels,
        }
    }

    const B: Painted = (2, [4, 0, 4, 4], 100);
    const C: Painted = (3, [9, 0, 1, 1], 50);

    fn parts(found: &Difference) -> Vec<(&str, u32, u32)> {
        let of = |p: &Changed| (p.pixels, p.changed);
        let parts = found.parts.iter();
        parts.map(|p| (p.named.material.as_str(), of(p).0, of(p).1)).collect()
    }

    #[test]
    fn a_difference_is_counted_by_part() {
        let first = seen(1, &[B, C, (1, [0, 0, 2, 2], 200)]);
        // A moved over B. In no part, a pixel 8 off and one 9 off.
        let moved = [B, C, (1, [4, 0, 2, 2], 200), (0, [0, 3, 1, 1], 8), (0, [1, 3, 1, 1], 9)];
        let found = compare(&first, &seen(2, &moved)).expect("one size");
        assert_eq!(found.share, 0.225);
        assert_eq!(found.r#box, Some([0, 0, 6, 4]));
        assert_eq!(parts(&found), [("A", 8, 8), ("B", 16, 4), ("C", 1, 0)]);
        assert_eq!(found.parts[1].share, 0.25);
    }

    #[test]
    fn equal_pictures_have_no_box() {
        let (a, b) = (seen(1, &[B, C]), seen(2, &[B, C]));
        let found = compare(&a, &b).expect("one size");
        assert_eq!((found.share, found.r#box), (0.0, None));
        assert_eq!(parts(&found), [("B", 16, 0), ("C", 1, 0)]);
        let heat = heat(&a.picture, &b.picture);
        assert!(heat.pixels().all(|p| p.0[0] == p.0[1] && p.0[1] == p.0[2]));
        let small = Seen {
            picture: RgbaImage::new(5, 4),
            ..seen(2, &[])
        };
        let why = compare(&a, &small).expect_err("two sizes");
        assert!(why.contains("10 by 4") && why.contains("5 by 4"), "{why}");
    }
}
