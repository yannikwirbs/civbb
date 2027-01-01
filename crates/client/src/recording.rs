//! What a headset session tells, frame by frame, in a file (ADR 0319): `view --xr --record` writes it, a scenario's
//! `headset` plays it again; [`desk`] does the same for a session at the desk. One line of JSON per frame: the seconds since the first, the poses in the play space as
//! `[x, y, z, qx, qy, qz, qw]` and the controls; a line with `done` names a quest ticked off. Gaze and face are left out.

pub mod desk;
pub(crate) mod label;

use std::fs::File;
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use civbb_xr::{Fingers, Poses, xr};
use serde::{Deserialize, Serialize};

/// A position and a rotation.
type Place = [f32; 7];

/// One frame.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    t: f64,
    head: Option<Place>,
    grips: [Option<Place>; 2],
    aims: [Option<Place>; 2],
    sticks: [[f32; 2]; 2],
    /// Trigger, whether it is touched, grip, and whether the thumb rests.
    fingers: [Option<(f32, bool, f32, bool)>; 2],
    hands: [Option<[Place; xr::HAND_JOINT_COUNT]>; 2],
    trackers: [Option<Place>; 8],
    jump: bool,
    clicks: [bool; 2],
    interact: bool,
    talk: bool,
    calibrate: bool,
    menu: bool,
}

#[derive(Serialize)]
struct Done<'a> {
    t: f64,
    done: &'a str,
}

fn place(p: xr::Posef) -> Place {
    let (p, o) = (p.position, p.orientation);
    [p.x, p.y, p.z, o.x, o.y, o.z, o.w]
}

fn pose([px, py, pz, x, y, z, w]: Place) -> xr::Posef {
    xr::Posef {
        orientation: xr::Quaternionf { x, y, z, w },
        position: xr::Vector3f { x: px, y: py, z: pz },
    }
}

impl Line {
    fn new(t: f64, p: &Poses) -> Self {
        Self {
            t,
            head: p.head.map(place),
            grips: p.grips.map(|g| g.map(place)),
            aims: p.aims.map(|a| a.map(place)),
            sticks: p.sticks,
            fingers: (p.fingers).map(|f| f.map(|f| (f.trigger, f.trigger_touch, f.squeeze, f.thumb))),
            hands: p.hands.map(|h| h.map(|joints| joints.map(place))),
            trackers: p.trackers.map(|t| t.map(place)),
            jump: p.jump,
            clicks: p.clicks,
            interact: p.interact,
            talk: p.talk,
            calibrate: p.calibrate,
            menu: p.menu,
        }
    }

    fn poses(self) -> Poses {
        let fingers = |(trigger, trigger_touch, squeeze, thumb)| Fingers {
            trigger,
            trigger_touch,
            squeeze,
            thumb,
        };
        Poses {
            head: self.head.map(pose),
            grips: self.grips.map(|g| g.map(pose)),
            aims: self.aims.map(|a| a.map(pose)),
            sticks: self.sticks,
            fingers: self.fingers.map(|f| f.map(fingers)),
            hands: self.hands.map(|h| h.map(|joints| joints.map(pose))),
            trackers: self.trackers.map(|t| t.map(pose)),
            gaze: None,
            face: None,
            jump: self.jump,
            clicks: self.clicks,
            interact: self.interact,
            talk: self.talk,
            calibrate: self.calibrate,
            menu: self.menu,
        }
    }
}

/// Lines of JSON on their way into a file.
struct Lines {
    file: BufWriter<File>,
    path: PathBuf,
}

impl Lines {
    /// A new file in `folder`, named by the time, so that none is written over.
    fn new(folder: &Path) -> Result<Self, String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let path = folder.join(format!("{}.jsonl", now.as_secs()));
        let file = std::fs::create_dir_all(folder).and_then(|()| File::create_new(&path));
        let file = file.map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self {
            file: BufWriter::new(file),
            path,
        })
    }

    fn line(&mut self, line: &impl Serialize) -> Result<(), String> {
        let written = serde_json::to_writer(&mut self.file, line).map_err(Into::into);
        written
            .and_then(|()| self.file.write_all(b"\n"))
            .map_err(|e: std::io::Error| self.failed(e))
    }

    fn flush(&mut self) -> Result<(), String> {
        self.file.flush().map_err(|e| self.failed(e))
    }

    fn failed(&self, e: std::io::Error) -> String {
        format!("{}: {e}", self.path.display())
    }
}

/// Writes a recording.
pub struct Recorder {
    to: Lines,
    start: Option<Instant>,
    lines: u32,
}

impl Recorder {
    /// A new file in `folder`.
    pub fn new(folder: &Path) -> Result<Self, String> {
        Ok(Self {
            to: Lines::new(folder)?,
            start: None,
            lines: 0,
        })
    }

    /// Where it is written.
    pub fn path(&self) -> &Path {
        &self.to.path
    }

    /// Writes a frame's `poses`, `sampled` then.
    pub fn frame(&mut self, sampled: Instant, poses: &Poses) -> Result<(), String> {
        let start = *self.start.get_or_insert(sampled);
        self.to
            .line(&Line::new(sampled.duration_since(start).as_secs_f64(), poses))?;
        // Kept up to a second ago however the session ends.
        self.lines += 1;
        if self.lines.is_multiple_of(60) {
            self.to.flush()?;
        }
        Ok(())
    }

    /// Notes that the quest `name` was ticked off.
    pub fn done(&mut self, name: &str) -> Result<(), String> {
        let t = self.start.map_or(0.0, |s| s.elapsed().as_secs_f64());
        self.to.line(&Done { t, done: name })?;
        self.to.flush()
    }
}

/// A recording to play again, with its own frames as the clock (ADR 0330).
#[derive(Debug)]
pub struct Replay {
    frames: Vec<Poses>,
    /// When each frame was, in seconds since the first.
    pub times: Arc<[f64]>,
    /// The quests ticked off, each with the number of frames before it.
    done: Vec<(usize, String)>,
}

/// A line in the middle of a recording.
#[derive(Deserialize)]
struct Ticked {
    done: String,
}

impl Replay {
    /// The recording in the file at `path`.
    pub fn open(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string());
        (text.and_then(|t| Self::read(&t))).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The recording in `text`. A last line cut off, as when the session was ended, is left out.
    pub fn read(text: &str) -> Result<Self, String> {
        let (mut frames, mut times, mut done) = (Vec::new(), Vec::new(), Vec::new());
        let mut lines = text.lines().enumerate().peekable();
        while let Some((k, line)) = lines.next() {
            if let Ok(Ticked { done: name }) = serde_json::from_str(line) {
                done.push((frames.len(), name));
                continue;
            }
            match serde_json::from_str::<Line>(line) {
                Ok(line) if times.last().is_some_and(|last| line.t < *last) => {
                    return Err(format!("line {}: earlier than the one before", k + 1));
                }
                Ok(line) => {
                    times.push(line.t);
                    frames.push(line.poses());
                }
                Err(_) if lines.peek().is_none() && k > 0 => {}
                Err(e) => return Err(format!("line {}: {e}", k + 1)),
            }
        }
        match frames.is_empty() {
            true => Err("no frames".into()),
            false => Ok(Self {
                frames,
                times: times.into(),
                done,
            }),
        }
    }

    /// The poses of frame `n` and how long after the one before it was; `None` after the last.
    pub fn frame(&self, n: usize) -> Option<(Poses, f32)> {
        let poses = *self.frames.get(n)?;
        let before = self.times[n.saturating_sub(1)];
        Some((poses, (self.times[n] - before) as f32))
    }

    /// The quests ticked off after frame `n` and before the next.
    pub fn done(&self, n: usize) -> impl Iterator<Item = &str> {
        let done = self.done.iter().filter(move |(at, _)| *at == n + 1);
        done.map(|(_, name)| name.as_str())
    }
}
