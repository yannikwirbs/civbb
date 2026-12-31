//! The contact sheets of a scenario (ADR 0317): reading them and taking their frames.

use std::path::Path;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::cameras::Camera;
use super::clock::Clock;
use super::diff::{camera_place, plain_name};
use super::sheet::{self, Sheet};
use crate::view::Taken;

/// The most films of all kinds.
const FILMS: usize = 20;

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

/// What a film is made of.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// Small pictures, one every so many seconds.
    Sheet { every: f32 },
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

/// The films of a scenario with these cameras.
pub(super) fn read(sheets: Vec<toml::Value>, cameras: &[Camera]) -> Result<Vec<Film>, String> {
    if sheets.len() > FILMS {
        return Err(format!("there are more than {FILMS} sheets"));
    }
    let mut films = Vec::new();
    add(&mut films, "sheet", sheets, |r: RawSheet| r.checked(cameras))?;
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
        };
        !self.done && frame >= self.first && due
    }

    /// Whether the run has to go on after `frame` for it: to its end where it has one, else until it has begun.
    pub fn pending(&self, frame: u32) -> bool {
        !self.done && (self.last.is_some() || frame < self.first)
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

    /// Takes `taken`, the picture of `frame`; returns the film's file where this is its first. Closes it after its
    /// last.
    pub fn take(&mut self, frame: u32, taken: &Taken, folder: &Path) -> Result<Option<String>, String> {
        let begun = self.open.is_none();
        let Kind::Sheet { every } = self.film.kind;
        let count = begun.then(|| self.count(every)).flatten();
        let places = if every < 0.01 { 3 } else { 2 };
        let open = (self.open).get_or_insert_with(|| Open::Sheet(Sheet::new(count, places)));
        let mut ended = self.last.is_some_and(|last| frame >= last);
        match open {
            Open::Sheet(sheet) => {
                if !sheet.add(&taken.picture, self.clock.time(frame)) {
                    let most = sheet::PICTURES;
                    eprintln!("civbb-client: sheet {}: it holds {most} pictures", self.film.name);
                    ended = true;
                }
                let from = f64::from(self.film.from);
                self.k = following(&self.clock, from, f64::from(every), self.k, frame);
                let next = self.clock.frame(from + self.k * f64::from(every));
                ended |= self.last.is_some_and(|last| next > last);
            }
        }
        let file = begun.then(|| self.file());
        if ended {
            self.close(folder)?;
        }
        Ok(file)
    }

    fn file(&self) -> String {
        match self.film.kind {
            Kind::Sheet { .. } => format!("sheet-{}.png", self.film.name),
        }
    }

    /// Writes out what there is and lets it go.
    pub fn close(&mut self, folder: &Path) -> Result<(), String> {
        let Some(open) = self.open.take() else { return Ok(()) };
        self.done = true;
        match open {
            Open::Sheet(sheet) => {
                let path = folder.join(self.file());
                (sheet.picture().save(&path)).map_err(|e| format!("{}: {e}", path.display()))
            }
        }
    }
}
