//! What happens at the desk, frame by frame, in a file (ADR 0322): `view --record` writes it, a scenario's `desk` plays it
//! again. The first line says what was shown and how it was set ([`Start`]), every other one is a frame: how long it
//! lasted, what keyboard, mouse and window did before it, and once a second where the player stood.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use super::Lines;
use crate::mirror::Faced;
use crate::play::scenario::{GENERATED, key_code};
use crate::player::{Player, Posture};
use crate::settings::{Settings, Turn};
use crate::view::Happened;

/// The key that marks a moment while a session is recorded.
pub const MARK: KeyCode = KeyCode::F9;
/// Of the first line.
const FORMAT: u32 = 1;
/// Seconds between two places of the player.
const PLACES: f64 = 1.0;
/// Frames between two writes to the disk.
const FLUSH: u32 = 60;
/// The longest frame, as the viewer cuts them.
const LONGEST: f32 = 0.1;
/// The widest and highest window.
const WINDOW: u32 = 8192;

/// A file as it was when it was recorded, or something that needs none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pinned {
    /// Where it is, or the name of what is generated.
    pub path: String,
    /// The BLAKE3 hash of what is in it, in hex; `None` for what is generated.
    pub hash: Option<String>,
}

impl Pinned {
    /// What is generated under `name`.
    pub fn generated(name: &str) -> Self {
        Self {
            path: name.into(),
            hash: None,
        }
    }

    /// The file at `path` as it is now.
    pub fn file(path: &str) -> Result<Self, String> {
        Ok(Self {
            path: path.into(),
            hash: Some(hash(path)?),
        })
    }

    /// That the file is still the one recorded.
    pub fn check(&self) -> Result<(), String> {
        match &self.hash {
            Some(was) if hash(&self.path)? != *was => {
                Err(format!("{}: not the file it was when this was recorded", self.path))
            }
            _ => Ok(()),
        }
    }
}

fn hash(path: &str) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    Ok(blake3::hash(&bytes).to_hex().to_string())
}

/// What a replay needs to begin as the session did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    /// The avatars in the grid's order.
    pub avatars: Vec<Pinned>,
    /// The file of the key that signed them.
    pub key: Option<PathBuf>,
    /// Of each avatar.
    pub copies: u32,
    /// The level of detail they are drawn at.
    pub lod: usize,
    /// `test` or a file; `None` is a flat ground.
    pub world: Option<Pinned>,
    /// The mirror as `--mirror` asked for it.
    pub mirror: Option<(bool, Faced)>,
    /// How a stick turns, which the menu shows.
    pub turning: Turn,
    /// The vignette's strength.
    pub vignette: f32,
    /// What was kept from earlier sessions, without the names of devices.
    pub settings: Option<Settings>,
}

/// The first line.
#[derive(Debug, Serialize, Deserialize)]
struct Header {
    desk: u32,
    start: Start,
    size: [u32; 2],
    sounds: Option<f32>,
}

/// One thing that happened, as it is written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Did {
    Key(String, bool),
    Button(Button, bool),
    Cursor([f64; 2]),
    Wheel(f32),
    Motion([f64; 2]),
    Focus(bool),
    Size([u32; 2]),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Button {
    Left,
    Right,
    Middle,
}

impl Did {
    /// `None` for what the viewer has no use for.
    fn of(happened: &Happened) -> Option<Self> {
        Some(match *happened {
            Happened::Key(code, down) => {
                let name = format!("{code:?}");
                key_code(&name).ok()?;
                Self::Key(name, down)
            }
            Happened::Button(button, down) => {
                let button = match button {
                    MouseButton::Left => Button::Left,
                    MouseButton::Right => Button::Right,
                    MouseButton::Middle => Button::Middle,
                    _ => return None,
                };
                Self::Button(button, down)
            }
            Happened::Cursor(at) => Self::Cursor(at),
            Happened::Wheel(notches) => Self::Wheel(notches),
            Happened::Motion(by) => Self::Motion(by),
            Happened::Focused(on) => Self::Focus(on),
            Happened::Resized(size) => Self::Size(size),
        })
    }

    fn happened(self) -> Result<Happened, String> {
        Ok(match self {
            Self::Key(name, down) => Happened::Key(key_code(&name)?, down),
            Self::Button(button, down) => {
                let button = match button {
                    Button::Left => MouseButton::Left,
                    Button::Right => MouseButton::Right,
                    Button::Middle => MouseButton::Middle,
                };
                Happened::Button(button, down)
            }
            Self::Cursor(at) => Happened::Cursor(at),
            Self::Wheel(notches) => Happened::Wheel(notches),
            Self::Motion(by) => Happened::Motion(by),
            Self::Focus(on) => Happened::Focused(on),
            Self::Size(size) if size.iter().any(|s| *s > WINDOW) => {
                return Err(format!("a window of {} x {} pixels", size[0], size[1]));
            }
            Self::Size(size) => Happened::Resized(size),
        })
    }
}

/// Where the player is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    /// In the world.
    pub at: [f32; 3],
    /// Where it looks, in radians: the body's yaw with the view's turn from it. A recording from before ADR 0333 in
    /// which the mouse moved on a seat or in a floor pose may stray when played: one left those facing another way.
    pub yaw: f32,
    #[allow(missing_docs)]
    pub pitch: f32,
    /// How it stands.
    pub posture: Posture,
}

impl From<&Player> for Place {
    fn from(p: &Player) -> Self {
        Self {
            at: p.pos,
            yaw: p.heading(),
            pitch: p.pitch,
            posture: p.posture,
        }
    }
}

/// A frame as it is written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    dt: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    did: Vec<Did>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place: Option<Place>,
}

/// Writes a recording.
pub struct Recorder {
    to: Lines,
    /// Until the first frame.
    start: Option<Start>,
    did: Vec<Did>,
    frames: u32,
    time: f64,
    /// When the next place is due.
    place: f64,
}

impl Recorder {
    /// A new file in `folder` for a session that begins with `start`.
    pub fn new(folder: &Path, mut start: Start) -> Result<Self, String> {
        if let Some(settings) = &mut start.settings {
            (settings.microphone, settings.speakers) = (None, None);
        }
        Ok(Self {
            to: Lines::new(folder)?,
            start: Some(start),
            did: Vec::new(),
            frames: 0,
            time: 0.0,
            place: 0.0,
        })
    }

    /// Where it is written.
    pub fn path(&self) -> &Path {
        &self.to.path
    }

    /// Notes what happened before the next frame.
    pub fn happened(&mut self, happened: &Happened) {
        self.did.extend(Did::of(happened));
    }

    /// Writes the frame about to be made, `dt` seconds long, with the player as the last one left it. `window`'s size and the
    /// volume of the avatars' `sounds` are the first line's.
    pub fn frame(&mut self, dt: f32, player: &Player, window: [u32; 2], sounds: Option<f32>) -> Result<(), String> {
        if let Some(start) = self.start.take() {
            self.to.line(&Header {
                desk: FORMAT,
                start,
                size: window,
                sounds,
            })?;
        }
        let place = (self.time >= self.place).then(|| Place::from(player));
        if place.is_some() {
            self.place = self.time + PLACES;
        }
        let marked = (self.did.iter()).any(|d| matches!(d, Did::Key(name, true) if *name == format!("{MARK:?}")));
        let did = std::mem::take(&mut self.did);
        self.to.line(&Line { dt, did, place })?;
        self.time += f64::from(dt);
        self.frames += 1;
        // Kept up to a second ago however the session ends.
        if marked || self.frames.is_multiple_of(FLUSH) {
            self.to.flush()?;
        }
        Ok(())
    }
}

/// A frame of a [`Recording`].
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// Seconds it lasted.
    pub dt: f32,
    /// What happened before it.
    pub did: Vec<Happened>,
    /// Where the player was before it, about once a second.
    pub place: Option<Place>,
}

/// A recording, read.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    /// What was shown.
    pub start: Start,
    /// The window's size at the first frame.
    pub size: [u32; 2],
    /// The volume of the avatars' sounds; `None` where nothing could be heard.
    pub sounds: Option<f32>,
    /// All frames.
    pub frames: Vec<Frame>,
    /// When each frame began, in seconds, and when the last one ended.
    pub times: Arc<[f64]>,
}

impl Recording {
    /// The recording in the file `path`.
    pub fn open(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string());
        text.and_then(|t| Self::read(&t))
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The recording in `text`. A last line cut off, as when the session was ended, is left out.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut lines = text.lines();
        let header = lines.next().ok_or("empty")?;
        let header: Header = serde_json::from_str(header).map_err(|e| format!("line 1: {e}"))?;
        if header.desk != FORMAT {
            return Err(format!("format {}, not {FORMAT}: record it again", header.desk));
        }
        if header.size.iter().any(|s| !(1..=WINDOW).contains(s)) {
            return Err(format!("a window of {} x {} pixels", header.size[0], header.size[1]));
        }
        let lines: Vec<&str> = lines.collect();
        let mut frames = Vec::with_capacity(lines.len());
        let (mut times, mut time) = (vec![0.0], 0.0);
        for (k, line) in lines.iter().enumerate() {
            let wrong = |e: String| format!("line {}: {e}", k + 2);
            let line: Line = match serde_json::from_str(line) {
                Ok(line) => line,
                Err(_) if k + 1 == lines.len() && !text.ends_with('\n') => break,
                Err(e) => return Err(wrong(e.to_string())),
            };
            if !(0.0..=LONGEST).contains(&line.dt) {
                return Err(wrong(format!("a frame of {} s", line.dt)));
            }
            let did = line.did.into_iter().map(Did::happened).collect::<Result<_, _>>();
            frames.push(Frame {
                dt: line.dt,
                did: did.map_err(wrong)?,
                place: line.place,
            });
            time += f64::from(line.dt);
            times.push(time);
        }
        if frames.is_empty() {
            return Err("no frames".into());
        }
        Ok(Self {
            start: header.start,
            size: header.size,
            sounds: header.sounds,
            frames,
            times: times.into(),
        })
    }

    /// The names of the moments marked with [`MARK`], in their order.
    pub fn marks(&self) -> Vec<String> {
        let did = self.frames.iter().flat_map(|f| &f.did);
        let marks = did.filter(|d| **d == Happened::Key(MARK, true)).count();
        (1..=marks).map(mark).collect()
    }

    /// The first avatar or world whose file is not there.
    pub fn missing(&self) -> Option<&str> {
        let mut files = self.start.avatars.iter().chain(&self.start.world);
        let gone = files.find(|f| f.hash.is_some() && !Path::new(&f.path).exists());
        gone.map(|f| f.path.as_str())
    }
}

/// What the `n`th mark is called, from 1.
pub fn mark(n: usize) -> String {
    format!("mark-{n}")
}

/// The avatars named on the command line, for [`Start::avatars`].
pub fn avatars(names: &[String]) -> Result<Vec<Pinned>, String> {
    let pinned = |name: &String| match GENERATED.contains(&name.as_str()) {
        true => Ok(Pinned::generated(name)),
        false => Pinned::file(name),
    };
    names.iter().map(pinned).collect()
}
