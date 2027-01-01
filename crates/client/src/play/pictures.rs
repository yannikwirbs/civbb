//! The pictures of a run (ADR 0312): which frames are due, taking them and handing them on to what saves them.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use image::RgbaImage;

use super::cameras::Camera;
use super::diff::{self, Seen, Waiting};
use super::films::{Ended, Rolling};
use super::log::Log;
use super::run::theirs;
use super::scenario::{Scenario, TIMED};
use crate::frame::Runtime;
use crate::view::{Shot, Stage};

/// Writes into the log that a film has ended.
fn filmed_event<W: Write>(log: &mut Log<W>, (key, file): &Ended) {
    log.event("client", "film", &[(key, file.as_str().into())]);
}

/// The pictures of a run.
pub(super) struct Pictures {
    folder: PathBuf,
    /// The frames a picture is due at, the next one last.
    due: Vec<u32>,
    cameras: Vec<Camera>,
    diffs: Vec<Waiting>,
    films: Vec<Rolling>,
    saved: u32,
    /// The names of the pictures saved: two of one name may be one frame's.
    own: BTreeSet<String>,
    /// Said that a window has none.
    said: bool,
}

impl Pictures {
    /// The pictures of `scenario` into `folder`.
    pub fn new(folder: &Path, scenario: &Scenario) -> Self {
        let clock = scenario.clock();
        // Frame 0 draws nothing.
        let frame = |&t: &f32| clock.frame(f64::from(t)).max(1);
        let mut due: Vec<u32> = scenario.pictures.iter().map(frame).collect();
        due.sort_unstable_by(|a, b| b.cmp(a));
        due.dedup();
        Self {
            folder: folder.into(),
            due,
            cameras: scenario.cameras.clone(),
            diffs: (scenario.diffs.iter())
                .map(|d| Waiting::new(d, &scenario.cameras, frame))
                .collect(),
            films: (scenario.films.iter())
                .map(|f| Rolling::new(f, clock.clone()))
                .collect(),
            saved: 0,
            own: BTreeSet::new(),
            said: false,
        }
    }

    /// Checks, in frame 0, what the films name.
    pub fn begin(&self, runtime: &Runtime) -> Result<(), String> {
        self.films.iter().try_for_each(|f| f.check(runtime))
    }

    /// Takes the pictures of this frame that the scenario's times ask for.
    pub fn due<W: Write>(&mut self, stage: &mut Stage, log: &mut Log<W>) -> Result<(), String> {
        let timed = self.due.last().is_some_and(|&f| f <= stage.frame());
        if timed {
            self.due.pop();
        }
        self.shoot(stage, log, timed.then_some(TIMED), None)
    }

    /// Whether the scenario's times have pictures still to come after `frame`.
    pub fn pending(&self, frame: u32) -> bool {
        !self.due.is_empty() || self.diffs.iter().any(Waiting::pending) || self.films.iter().any(|f| f.pending(frame))
    }

    /// Closes the films that are still open, with what they have; returns why one couldn't be saved.
    pub fn finish<W: Write>(&mut self, log: &mut Log<W>) -> Vec<String> {
        let mut failed = Vec::new();
        for film in &mut self.films {
            match film.close(&self.folder) {
                Ok(ended) => ended.iter().for_each(|e| filmed_event(log, e)),
                Err(why) => failed.push(why),
            }
        }
        failed
    }

    /// Pictures saved so far.
    pub fn saved(&self) -> u32 {
        self.saved
    }

    /// Saves the frame just made, a step's picture `name`, as `<frame>-<name>.png`, and from every camera as
    /// `<frame>-<name>-<camera>.png`.
    pub fn take<W: Write>(&mut self, stage: &mut Stage, log: &mut Log<W>, name: &str) -> Result<(), String> {
        self.shoot(stage, log, Some(name), Some(name))
    }

    /// Takes the pictures of the frame just made: those saved as `saved`, those of the differences that have a moment
    /// here, by its time or the step's picture `step`, and without a `step` those of the films. Each view is taken
    /// once.
    fn shoot<W: Write>(
        &mut self,
        stage: &mut Stage,
        log: &mut Log<W>,
        saved: Option<&str>,
        step: Option<&str>,
    ) -> Result<(), String> {
        let frame = stage.frame();
        // Nothing is drawn at frame 0, and nothing stands anywhere yet.
        if frame == 0 {
            return Ok(());
        }
        let mut wanted = Vec::new();
        for (k, diff) in self.diffs.iter_mut().enumerate() {
            if diff.now(frame, step)? {
                wanted.push(k);
            }
        }
        // A step's picture comes in a frame `due` has had: a film has each frame once.
        let filmed: Vec<usize> = (self.films.iter().enumerate())
            .filter(|(_, f)| step.is_none() && f.wants(frame))
            .map(|(k, _)| k)
            .collect();
        // The camera of each view, `None` the run's own, and whether it is to say what its pixels show.
        let mut views: Vec<(Option<usize>, bool)> = Vec::new();
        if saved.is_some() {
            views.push((None, false));
            views.extend((0..self.cameras.len()).map(|k| (Some(k), false)));
        }
        let kept = views.len();
        // Where each difference's view is.
        let mut of = Vec::new();
        for &k in &wanted {
            let camera = self.diffs[k].camera();
            let view = views.iter().position(|v| v.0 == camera).unwrap_or_else(|| {
                views.push((camera, false));
                views.len() - 1
            });
            views[view].1 = true;
            of.push(view);
        }
        // Where each film's view is.
        let mut shown = Vec::new();
        for &k in &filmed {
            let camera = self.films[k].camera();
            let view = views.iter().position(|v| v.0 == camera).unwrap_or_else(|| {
                views.push((camera, false));
                views.len() - 1
            });
            views[view].1 |= self.films[k].mask();
            shown.push(view);
        }
        if views.is_empty() {
            return Ok(());
        }
        let why = |e| match (saved, wanted.first()) {
            (Some(name), _) => format!("picture {name}: {e}"),
            (None, Some(&k)) => format!("diff {}: {e}", self.diffs[k].diff.name),
            (None, None) => format!("{}: {e}", self.films[filmed[0]].what()),
        };
        let shots = self.shots(stage, &views)?;
        let Some(taken) = stage.shoot(&shots).map_err(why)? else {
            if !std::mem::replace(&mut self.said, true) {
                eprintln!("civbb-client: a window has no pictures");
            }
            for &k in &filmed {
                self.films[k].drop_out();
            }
            return Ok(());
        };
        // Parts are named in the frame they are seen in. One of each view, however many differences look through it.
        let mut by_view: Vec<Option<Rc<Seen>>> = vec![None; views.len()];
        for &view in &of {
            if by_view[view].is_none() {
                by_view[view] = Some(Rc::new(Seen::new(frame, &taken[view], stage.runtime())?));
            }
        }
        let seen: Vec<Rc<Seen>> = of.iter().filter_map(|&view| by_view[view].clone()).collect();
        if let Some(name) = saved {
            let ends = std::iter::once(String::new()).chain(self.cameras.iter().map(|c| format!("-{}", c.name)));
            let files: Vec<String> = ends.map(|end| format!("{frame}-{name}{end}.png")).collect();
            for (file, taken) in files.into_iter().zip(&taken[..kept]) {
                self.save(log, file, &taken.picture)?;
            }
        }
        for (k, view) in filmed.into_iter().zip(shown) {
            if let Some(ended) = self.films[k].take(frame, &taken[view], stage.runtime(), &self.folder)? {
                filmed_event(log, &ended);
            }
        }
        for (k, seen) in wanted.into_iter().zip(seen) {
            if let Some((line, heat)) = self.diffs[k].seen(seen)? {
                diff::append(&self.folder, &line)?;
                self.save(log, format!("{}-diff-{}.png", line.to, line.diff), &heat)?;
            }
        }
        Ok(())
    }

    /// A shot of each of `views`, a camera where it stands in the frame just made.
    fn shots(&self, stage: &mut Stage, views: &[(Option<usize>, bool)]) -> Result<Vec<Shot>, String> {
        let [width, height] = stage.size();
        let aspect = width as f32 / height as f32;
        let shot = |&(camera, mask): &(Option<usize>, bool)| {
            let camera = camera.map(|k| {
                let c = &self.cameras[k];
                let camera = c.camera(stage.runtime(), aspect);
                camera.map_err(|e| format!("camera {}: {e}", c.name))
            });
            Ok(Shot {
                camera: camera.transpose()?,
                mask,
            })
        };
        views.iter().map(shot).collect()
    }

    /// Writes `picture` as `file` into the folder and into the log.
    fn save<W: Write>(&mut self, log: &mut Log<W>, file: String, picture: &RgbaImage) -> Result<(), String> {
        let path = self.folder.join(&file);
        // The next run deletes what the log names: a file that is not this run's is neither written over nor named.
        if !self.own.contains(&file) && path.symlink_metadata().is_ok() {
            return Err(theirs(&path));
        }
        picture.save(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.saved += 1;
        self.own.insert(file.clone());
        log.event("client", "picture", &[("file", file.into())]);
        Ok(())
    }
}
