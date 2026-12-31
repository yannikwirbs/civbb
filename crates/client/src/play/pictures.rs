//! The pictures of a run (ADR 0312): which are due, taking them and saving them into the run folder.

use std::io::Write;
use std::path::{Path, PathBuf};

use image::RgbaImage;

use super::cameras::Camera;
use super::log::Log;
use super::scenario::{Scenario, TIMED};
use crate::view::{Shot, Stage};

/// The pictures of a run.
pub(super) struct Pictures {
    folder: PathBuf,
    /// The frames a picture is due at, the next one last.
    due: Vec<u32>,
    cameras: Vec<Camera>,
    size: [u32; 2],
    saved: u32,
    /// Said that a window has none.
    said: bool,
}

impl Pictures {
    /// The pictures of `scenario` into `folder`.
    pub fn new(folder: &Path, scenario: &Scenario) -> Self {
        let rate = scenario.rate;
        // Frame 0 draws nothing.
        let frame = |&t: &f32| ((f64::from(t) * f64::from(rate) - 1e-3).ceil() as u32).max(1);
        let mut due: Vec<u32> = scenario.pictures.iter().map(frame).collect();
        due.sort_unstable_by(|a, b| b.cmp(a));
        due.dedup();
        Self {
            folder: folder.into(),
            due,
            cameras: scenario.cameras.clone(),
            size: scenario.size,
            saved: 0,
            said: false,
        }
    }

    /// Takes the picture of this frame if the scenario asks for one.
    pub fn due<W: Write>(&mut self, stage: &mut Stage, log: &mut Log<W>) -> Result<(), String> {
        if self.due.last().is_some_and(|&f| f <= stage.frame()) {
            self.due.pop();
            self.take(stage, log, TIMED)?;
        }
        Ok(())
    }

    /// Whether the scenario's times have pictures still to come.
    pub fn pending(&self) -> bool {
        !self.due.is_empty()
    }

    /// Pictures saved so far.
    pub fn saved(&self) -> u32 {
        self.saved
    }

    /// Saves the frame just made as `<frame>-<name>.png`, and from every camera as `<frame>-<name>-<camera>.png`.
    pub fn take<W: Write>(&mut self, stage: &mut Stage, log: &mut Log<W>, name: &str) -> Result<(), String> {
        let why = |e| format!("picture {name}: {e}");
        // The run's own view first.
        let mut shots = vec![Shot::default()];
        shots.extend(self.shots(stage, &self.cameras)?);
        let Some(taken) = stage.shoot(&shots).map_err(why)? else {
            if !std::mem::replace(&mut self.said, true) {
                eprintln!("civbb-client: a window has no pictures");
            }
            return Ok(());
        };
        let frame = stage.frame();
        let ends = std::iter::once(String::new()).chain(self.cameras.iter().map(|c| format!("-{}", c.name)));
        let files: Vec<String> = ends.map(|end| format!("{frame}-{name}{end}.png")).collect();
        for (file, taken) in files.into_iter().zip(taken) {
            self.save(log, file, &taken.picture)?;
        }
        Ok(())
    }

    /// A shot from each of `cameras`, where they stand in the frame just made.
    fn shots<'a>(&self, stage: &mut Stage, cameras: impl IntoIterator<Item = &'a Camera>) -> Result<Vec<Shot>, String> {
        // Nothing is drawn at frame 0, and nothing stands anywhere yet.
        if stage.frame() == 0 {
            return Ok(Vec::new());
        }
        let [width, height] = self.size;
        let aspect = width as f32 / height as f32;
        let shot = |c: &Camera| {
            let camera = c.camera(stage.runtime(), aspect);
            let camera = camera.map_err(|e| format!("camera {}: {e}", c.name))?;
            Ok(Shot {
                camera: Some(camera),
                mask: false,
            })
        };
        cameras.into_iter().map(shot).collect()
    }

    /// Writes `picture` as `file` into the folder and into the log.
    fn save<W: Write>(&mut self, log: &mut Log<W>, file: String, picture: &RgbaImage) -> Result<(), String> {
        let path = self.folder.join(&file);
        picture.save(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.saved += 1;
        log.event("client", "picture", &[("file", file.into())]);
        Ok(())
    }
}
