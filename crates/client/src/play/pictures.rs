//! The pictures of a run (ADR 0312): which are due, taking them and saving them into the run folder.

use std::io::Write;
use std::path::{Path, PathBuf};

use super::log::Log;
use crate::view::Stage;

/// What the pictures taken at the scenario's times are called.
const TIMED: &str = "at";

/// The pictures of a run.
pub(super) struct Pictures {
    folder: PathBuf,
    /// The frames a picture is due at, the next one last.
    due: Vec<u32>,
    saved: u32,
    /// Said that a window has none.
    said: bool,
}

impl Pictures {
    /// Pictures into `folder`, at the `times` of a run of `rate` frames a second.
    pub fn new(folder: &Path, times: &[f32], rate: u32) -> Self {
        // Frame 0 draws nothing.
        let frame = |&t: &f32| ((f64::from(t) * f64::from(rate) - 1e-3).ceil() as u32).max(1);
        let mut due: Vec<u32> = times.iter().map(frame).collect();
        due.sort_unstable_by(|a, b| b.cmp(a));
        due.dedup();
        Self {
            folder: folder.into(),
            due,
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

    /// Saves the frame just made as `<frame>-<name>.png`.
    pub fn take<W: Write>(&mut self, stage: &mut Stage, log: &mut Log<W>, name: &str) -> Result<(), String> {
        let Some(picture) = stage.picture().map_err(|e| format!("picture {name}: {e}"))? else {
            if !std::mem::replace(&mut self.said, true) {
                eprintln!("civbb-client: a window has no pictures");
            }
            return Ok(());
        };
        let file = format!("{}-{name}.png", stage.frame());
        let path = self.folder.join(&file);
        picture.save(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.saved += 1;
        log.event("client", "picture", &[("file", file.into())]);
        Ok(())
    }
}
