//! The contact sheets, videos and curves of a scenario (ADR 0317): reading them and taking their frames.

use std::path::Path;

use image::RgbaImage;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::cameras::Camera;
use super::clock::Clock;
use super::curve::Curve;
use super::diff::{camera_place, named, names_of, plain_name};
use super::sheet::{self, Sheet};
use super::video::Video;
use crate::frame::Runtime;
use crate::view::{Part, Taken};

/// The most films of all kinds.
const FILMS: usize = 20;
/// The most videos: each is a program of its own, a third of a gigabyte at 2560 x 1440.
const VIDEOS: usize = 4;
/// The most names an error lists.
const NAMES: usize = 20;

/// A contact sheet as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSheet {
    name: String,
    camera: Option<String>,
    from: Option<f32>,
    to: Option<f32>,
    every: Option<f32>,
}

/// A video as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVideo {
    name: String,
    camera: Option<String>,
    from: Option<f32>,
    to: Option<f32>,
}

/// A curve as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCurve {
    name: String,
    camera: Option<String>,
    from: Option<f32>,
    to: Option<f32>,
    who: Option<String>,
    mesh: Option<String>,
    material: Option<String>,
}

/// What a film is made of.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// Small pictures, one every so many seconds.
    Sheet { every: f32 },
    /// Every frame.
    Video,
    /// A row for each frame, of the pixels of `who`, or of a mesh and a material of it.
    Curve {
        who: String,
        mesh: Option<String>,
        material: Option<String>,
    },
}

/// What is made of the frames between two times of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Film {
    name: String,
    /// The place in the scenario's cameras; `None` is the run's own view.
    camera: Option<usize>,
    from: f32,
    /// `None` is the end of the run.
    to: Option<f32>,
    kind: Kind,
}

impl Film {
    /// Its file in the run folder.
    pub(super) fn file(&self) -> String {
        match self.kind {
            Kind::Sheet { .. } => format!("sheet-{}.png", self.name),
            Kind::Video => format!("{}.mp4", self.name),
            Kind::Curve { .. } => format!("{}.csv", self.name),
        }
    }
}

/// What the log says of a film that has ended: its file as `file`, which the next run deletes (ADR 0317), only where
/// it was written, else as `unwritten`.
pub(super) type Ended = (&'static str, String);

/// What every kind has.
struct Common {
    name: String,
    camera: Option<String>,
    from: Option<f32>,
    to: Option<f32>,
}

impl Common {
    fn checked(self, kind: Kind, cameras: &[Camera]) -> Result<Film, String> {
        if !plain_name(&self.name) {
            return Err("a name is 1 to 32 letters, digits, `-` or `_`".into());
        }
        let from = self.from.unwrap_or(0.0);
        if [Some(from), self.to]
            .into_iter()
            .flatten()
            .any(|t| !t.is_finite() || t < 0.0)
        {
            return Err("`from` and `to` are seconds from 0".into());
        }
        if self.to.is_some_and(|to| from > to) {
            return Err("`from` is after `to`".into());
        }
        let camera = self.camera.map(|name| camera_place(&name, cameras)).transpose()?;
        Ok(Film {
            name: self.name,
            camera,
            from,
            to: self.to,
            kind,
        })
    }
}

impl RawSheet {
    fn checked(self, cameras: &[Camera]) -> Result<Film, String> {
        let every = self.every.unwrap_or(f32::NAN);
        if !every.is_finite() || every <= 0.0 {
            return Err("`every` is the seconds between two pictures, more than 0".into());
        }
        let common = Common {
            name: self.name,
            camera: self.camera,
            from: self.from,
            to: self.to,
        };
        let film = common.checked(Kind::Sheet { every }, cameras)?;
        let span = film.to.map(|to| f64::from(to) - f64::from(film.from));
        if span.is_some_and(|s| (s / f64::from(every) + 1e-3).floor() >= sheet::PICTURES as f64) {
            return Err(format!("that is more than {} pictures", sheet::PICTURES));
        }
        Ok(film)
    }
}

impl RawVideo {
    fn checked(self, cameras: &[Camera]) -> Result<Film, String> {
        let common = Common {
            name: self.name,
            camera: self.camera,
            from: self.from,
            to: self.to,
        };
        common.checked(Kind::Video, cameras)
    }
}

impl RawCurve {
    fn checked(self, cameras: &[Camera], avatars: usize) -> Result<Film, String> {
        let avatar = |who: &str| {
            let n = who.strip_prefix("avatar ").and_then(|n| n.parse::<usize>().ok());
            n.is_some_and(|n| (1..=avatars).contains(&n) && who == format!("avatar {n}"))
        };
        let Some(who) = self.who.filter(|w| w == "world" || avatar(w)) else {
            return Err(format!("`who` is `world` or `avatar n`, n from 1 to {avatars}"));
        };
        let common = Common {
            name: self.name,
            camera: self.camera,
            from: self.from,
            to: self.to,
        };
        let kind = Kind::Curve {
            who,
            mesh: self.mesh,
            material: self.material,
        };
        common.checked(kind, cameras)
    }
}

/// Reads the list of one kind, `what`, onto `films`.
fn add<T: DeserializeOwned>(
    films: &mut Vec<Film>,
    what: &str,
    values: Vec<toml::Value>,
    checked: impl Fn(T) -> Result<Film, String>,
) -> Result<(), String> {
    for (k, value) in values.into_iter().enumerate() {
        let raw = T::deserialize(value).map_err(|e| e.to_string());
        let film = raw.and_then(&checked).and_then(|f| {
            // Files are named after them, and Windows takes `Walk` for `walk`.
            let new = films.iter().all(|o| !o.name.eq_ignore_ascii_case(&f.name));
            new.then_some(f)
                .ok_or_else(|| "a second sheet, video or curve of this name".into())
        });
        films.push(film.map_err(|e| format!("{what} {}: {}", k + 1, e.trim_end()))?);
    }
    Ok(())
}

/// The films of a scenario with these cameras and this many avatars.
pub(super) fn read(
    sheets: Vec<toml::Value>,
    videos: Vec<toml::Value>,
    curves: Vec<toml::Value>,
    cameras: &[Camera],
    avatars: usize,
) -> Result<Vec<Film>, String> {
    if sheets.len() + videos.len() + curves.len() > FILMS {
        return Err(format!("there are more than {FILMS} sheets, videos and curves"));
    }
    if videos.len() > VIDEOS {
        return Err(format!("`videos` has more than {VIDEOS}"));
    }
    let mut films = Vec::new();
    add(&mut films, "sheet", sheets, |r: RawSheet| r.checked(cameras))?;
    add(&mut films, "video", videos, |r: RawVideo| r.checked(cameras))?;
    add(&mut films, "curve", curves, |r: RawCurve| r.checked(cameras, avatars))?;
    Ok(films)
}

/// The next of a sheet's times after its `k`-th has been taken in `frame`, as a number of `every`s after `from`.
fn following(clock: &Clock, from: f64, every: f64, k: f64, frame: u32) -> f64 {
    let next = (((clock.time(frame) - from) / every + 1e-6).floor() + 1.0).max(k + 1.0);
    let past = clock.frame(from + next * every) <= frame;
    if past { next + 1.0 } else { next }
}

/// What a film that has begun holds.
enum Open {
    Sheet(Sheet),
    /// `None` where `ffmpeg` can't be started. The size is its first picture's: with one or without, a change of it
    /// ends the film, so that the log is the same.
    Video(Option<Video>, [u32; 2]),
    Curve(Curve),
}

/// A film in a run.
pub(super) struct Rolling {
    film: Film,
    clock: Clock,
    /// Its first frame, and its last where it has one.
    first: u32,
    last: Option<u32>,
    /// A sheet's next picture is at `from + k * every`.
    k: f64,
    open: Option<Open>,
    done: bool,
}

impl Rolling {
    /// `film` in a run on `clock`.
    pub fn new(film: &Film, clock: Clock) -> Self {
        // Frame 0 draws nothing.
        let frame = |t: f32| clock.frame(f64::from(t)).max(1);
        Self {
            first: frame(film.from),
            last: film.to.map(frame),
            film: film.clone(),
            clock,
            k: 0.0,
            open: None,
            done: false,
        }
    }

    /// The place in the scenario's cameras of the one that looks.
    pub fn camera(&self) -> Option<usize> {
        self.film.camera
    }

    /// Its kind and name, as errors say it.
    pub fn what(&self) -> String {
        let kind = match self.film.kind {
            Kind::Sheet { .. } => "sheet",
            Kind::Video => "video",
            Kind::Curve { .. } => "curve",
        };
        format!("{kind} {}", self.film.name)
    }

    /// Whether it takes `frame`.
    pub fn wants(&self, frame: u32) -> bool {
        let due = match self.film.kind {
            Kind::Sheet { every } => {
                let time = f64::from(self.film.from) + self.k * f64::from(every);
                self.clock.frame(time) <= frame
            }
            Kind::Video | Kind::Curve { .. } => self.last.is_none_or(|last| frame <= last),
        };
        !self.done && frame >= self.first && due
    }

    /// Whether the run has to go on after `frame` for it: to its end where it has one, else until it has begun.
    /// Whether it takes frames has no say: a run in a window is as long as one without.
    pub fn pending(&self, frame: u32) -> bool {
        frame < self.last.unwrap_or(self.first)
    }

    /// Whether it needs to know what each pixel shows.
    pub fn mask(&self) -> bool {
        matches!(self.film.kind, Kind::Curve { .. })
    }

    /// That `who` of a curve is there, and has the mesh and material it names.
    pub fn check(&self, runtime: &Runtime) -> Result<(), String> {
        let Kind::Curve { who, mesh, material } = &self.film.kind else {
            return Ok(());
        };
        let what = self.what();
        let [meshes, materials] = names_of(runtime, who).ok_or_else(|| format!("{what}: there is no {who}"))?;
        for (kind, wanted, there) in [("mesh", mesh, meshes), ("material", material, materials)] {
            if let Some(wanted) = wanted.as_ref().filter(|w| !there.contains(w)) {
                let list = there.iter().take(NAMES).cloned().collect::<Vec<_>>().join(", ");
                let list = if list.is_empty() { "none".into() } else { list };
                return Err(format!("{what}: {who} has no {kind} `{wanted}`; there are: {list}"));
            }
        }
        Ok(())
    }

    /// Takes no frame any more, and makes no file if it has none yet.
    pub fn drop_out(&mut self) {
        self.done = true;
    }

    /// How many pictures a sheet with an end takes.
    fn count(&self, every: f32) -> Option<usize> {
        let last = self.last?;
        let (from, every) = (f64::from(self.film.from), f64::from(every));
        let (mut k, mut count) = (0.0, 0);
        while count < sheet::PICTURES {
            let frame = self.clock.frame(from + k * every).max(self.first);
            if frame > last {
                break;
            }
            count += 1;
            k = following(&self.clock, from, every, k, frame);
        }
        Some(count)
    }

    /// Takes `taken`, the picture of `frame`, the runtime's last. Closes it after its last, and then returns what the
    /// log says of it.
    pub fn take(
        &mut self,
        frame: u32,
        taken: &Taken,
        runtime: &Runtime,
        folder: &Path,
    ) -> Result<Option<Ended>, String> {
        if self.open.is_none() {
            self.open = Some(self.begin(folder, &taken.picture)?);
        }
        let what = self.what();
        let time = self.clock.time(frame);
        let mut ended = self.last.is_some_and(|last| frame >= last);
        match (&mut self.open, &self.film.kind) {
            (Some(Open::Sheet(sheet)), &Kind::Sheet { every }) => {
                if !sheet.add(&taken.picture, time) {
                    eprintln!("civbb-client: {what}: it holds {} pictures", sheet::PICTURES);
                    ended = true;
                }
                let from = f64::from(self.film.from);
                self.k = following(&self.clock, from, f64::from(every), self.k, frame);
                let next = self.clock.frame(from + self.k * f64::from(every));
                ended |= self.last.is_some_and(|last| next > last);
            }
            (Some(Open::Video(video, size)), Kind::Video) => {
                if taken.picture.dimensions() != (size[0], size[1]) {
                    eprintln!("civbb-client: {what}: the size changes, so it ends here");
                    ended = true;
                } else if let Some(video) = video {
                    video.frame(&taken.picture);
                }
            }
            (Some(Open::Curve(curve)), Kind::Curve { who, mesh, material }) => {
                let mask = taken.mask.as_ref().ok_or("the picture says nothing of its pixels")?;
                // Parts are named in the frame they are seen in.
                let wanted = |part: Part| {
                    let named = named(runtime, part);
                    let is = |wanted: &Option<String>, name: &str| wanted.as_ref().is_none_or(|w| w == name);
                    named.who == *who && is(mesh, &named.mesh) && is(material, &named.material)
                };
                let of: Vec<Part> = mask.parts().iter().copied().filter(|&p| wanted(p)).collect();
                let shows = |x, y| mask.at(x, y).is_some_and(|p| of.binary_search(&p).is_ok());
                let row = curve.row(frame, time, &taken.picture, shows);
                row.map_err(|e| format!("{what}: {e}"))?;
            }
            _ => {}
        }
        if ended { self.close(folder) } else { Ok(None) }
    }

    /// What its first frame opens.
    fn begin(&self, folder: &Path, picture: &RgbaImage) -> Result<Open, String> {
        Ok(match self.film.kind {
            Kind::Sheet { every } => {
                let places = if every < 0.01 { 3 } else { 2 };
                Open::Sheet(Sheet::new(self.count(every), places))
            }
            Kind::Video => {
                let path = folder.join(self.film.file());
                let size = picture.dimensions().into();
                let video = Video::start("ffmpeg", &path, size, self.clock.rate());
                // Without one the run goes on, and as with one.
                let none = |why| eprintln!("civbb-client: {}: {why}, so there is none", self.what());
                Open::Video(video.map_err(none).ok(), size)
            }
            Kind::Curve { .. } => {
                let path = folder.join(self.film.file());
                Open::Curve(Curve::create(&path).map_err(|e| format!("{}: {e}", path.display()))?)
            }
        })
    }

    /// Writes out what there is, lets it go and returns what the log says of it; `None` where it wasn't open.
    pub fn close(&mut self, folder: &Path) -> Result<Option<Ended>, String> {
        let Some(open) = self.open.take() else {
            return Ok(None);
        };
        self.done = true;
        let file = self.film.file();
        let path = folder.join(&file);
        let written = match open {
            Open::Sheet(sheet) => sheet.picture().save(&path).map(|()| true).map_err(|e| e.to_string()),
            // A video that failed is no failure of the run.
            Open::Video(video, _) => Ok(video.is_some_and(|v| {
                let ended = v.finish();
                let none = |why: &String| eprintln!("civbb-client: {}: {why}, so there is none", self.what());
                ended.inspect_err(none).is_ok()
            })),
            Open::Curve(curve) => curve.finish().map(|()| true).map_err(|e| e.to_string()),
        };
        let written = written.map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Some((if written { "file" } else { "unwritten" }, file)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_keeps_the_run_going_without_taking_frames() {
        let film = |to| Film {
            name: "x".into(),
            camera: None,
            from: 1.0,
            to,
            kind: Kind::Video,
        };
        // As in a window, which has no pictures.
        for (to, end) in [(Some(2.0), 60), (None, 30)] {
            let mut rolling = Rolling::new(&film(to), Clock::Rate(30));
            rolling.drop_out();
            assert!(!rolling.wants(30));
            assert!(rolling.pending(1) && rolling.pending(end - 1), "{to:?}");
            assert!(!rolling.pending(end), "{to:?}");
        }
    }
}
