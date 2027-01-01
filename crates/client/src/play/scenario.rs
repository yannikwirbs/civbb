//! The scenario file (ADR 0312): reading it and checking all that needs no other file.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use serde::Deserialize;
use winit::keyboard::KeyCode;

use super::cameras::{CAMERAS, Camera, RawCamera};
use super::clock::Clock;
use super::diff::{self, Diff};
use super::expect::{Expect, RawExpect};
use super::films::{self, Film};
use crate::player::View;
use crate::recording::Replay;
use crate::recording::desk::Recording;

/// What the pictures taken at the scenario's times are called.
pub(super) const TIMED: &str = "at";

/// The avatars that need no file.
pub const GENERATED: [&str; 4] = ["lean", "bloated", "eyes", "fades"];
/// Simulated seconds, unless the scenario says otherwise.
const LIMIT: f32 = 60.0;
/// What a recorded desk session decides.
const DESK: [&str; 9] = [
    "avatars", "key", "copies", "world", "headset", "size", "rate", "view", "steps",
];
/// What a recorded headset session decides.
const HEADSET: [&str; 3] = ["rate", "view", "steps"];
/// The most avatars in the grid.
const AVATARS: usize = 100;
/// The most steps.
const STEPS: usize = 1000;
/// The most names of a `menu` step.
const MENU: usize = 8;

/// A window's size as a scenario may give it.
fn window(size: [u32; 2], what: &str) -> Result<(), String> {
    match size.iter().all(|s| (16..=4096).contains(s)) {
        true => Ok(()),
        false => Err(format!("`{what}` is 16 to 4096")),
    }
}

/// What a run plays.
#[derive(Clone, Debug)]
pub struct Scenario {
    /// Generated names or paths of packages; the grid holds `copies` of each.
    pub avatars: Vec<String>,
    /// The key that signed the packages.
    pub key: Option<PathBuf>,
    /// Of each avatar.
    pub copies: u32,
    /// `test` or a path; `None` is a flat ground.
    pub world: Option<String>,
    /// A recorded headset session, which is all that is done (ADRs 0319, 0330).
    pub headset: Option<Arc<Replay>>,
    /// A recorded desk session, which is all that is done (ADR 0322); avatars, world and size are then its own.
    pub desk: Option<Arc<Recording>>,
    /// The picture's pixels.
    pub size: [u32; 2],
    /// Frames a second.
    pub rate: u32,
    /// The run's seed.
    pub seed: u64,
    /// Simulated seconds.
    pub limit: f32,
    /// Seconds of wall time.
    pub real_limit: f32,
    /// The camera at the start.
    pub view: View,
    /// Simulated times at which a picture is taken.
    pub pictures: Vec<f32>,
    /// Who takes every picture besides the run's own view (ADR 0317).
    pub cameras: Vec<Camera>,
    /// The moments that are compared (ADR 0317).
    pub diffs: Vec<Diff>,
    /// Contact sheets, videos and curves of the run (ADR 0317).
    pub films: Vec<Film>,
    /// What is done, one after the other.
    pub steps: Vec<Step>,
    /// What has to hold of the run.
    pub expect: Vec<Expect>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    avatars: Vec<String>,
    key: Option<PathBuf>,
    #[serde(default = "one")]
    copies: u32,
    world: Option<String>,
    headset: Option<PathBuf>,
    desk: Option<PathBuf>,
    #[serde(default = "size")]
    size: [u32; 2],
    #[serde(default = "rate")]
    rate: u32,
    #[serde(default)]
    seed: u64,
    limit: Option<f32>,
    #[serde(default = "real_limit")]
    real_limit: f32,
    #[serde(default)]
    view: ViewName,
    #[serde(default)]
    pictures: Vec<f32>,
    #[serde(default)]
    cameras: Vec<toml::Value>,
    #[serde(default)]
    diffs: Vec<toml::Value>,
    #[serde(default)]
    sheets: Vec<toml::Value>,
    #[serde(default)]
    curves: Vec<toml::Value>,
    #[serde(default)]
    videos: Vec<toml::Value>,
    #[serde(default)]
    steps: Vec<toml::Value>,
    #[serde(default)]
    expect: Vec<toml::Value>,
}

fn one() -> u32 {
    1
}
fn size() -> [u32; 2] {
    [640, 360]
}
fn rate() -> u32 {
    60
}
fn real_limit() -> f32 {
    300.0
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ViewName {
    #[default]
    Orbit,
    First,
    Third,
}

impl From<ViewName> for View {
    fn from(v: ViewName) -> Self {
        match v {
            ViewName::Orbit => View::Orbit,
            ViewName::First => View::First,
            ViewName::Third => View::Third,
        }
    }
}

/// One thing a scenario does.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Lets these seconds pass.
    Wait(f32),
    /// Gives this moment a name, for expectations.
    Mark(String),
    /// Walks.
    Walk(Walk),
    /// Turns, and looks up or down.
    Turn(Turn),
    /// Holds these gestures; `None` leaves a hand as it is.
    Gesture {
        /// 0 to 7.
        left: Option<u8>,
        /// 0 to 7.
        right: Option<u8>,
    },
    /// Changes the eye height by this factor.
    Scale(f32),
    /// Changes the camera.
    View(View),
    /// Takes a picture of this name.
    Picture(String),
    /// Raw keyboard input.
    Key(Action, KeyCode),
    /// Raw mouse input.
    Mouse(Mouse),
    /// The window gets or loses the focus.
    Focus(bool),
    /// Opens the expression menu, goes through its pages by these names and presses the last.
    Menu(Vec<String>),
    /// Turns the open dial to this share of a full turn.
    Dial(f32),
    /// Gives the window this size, in pixels.
    Resize([u32; 2]),
    /// Jumps.
    Jump,
    /// Crouches or stands up.
    Crouch,
    /// Lies down prone or stands up.
    Prone,
    /// Uses the nearest seat, or leaves it.
    Sit,
    /// Takes the floor pose, or the next.
    FloorPose,
    /// Starts or ends flying.
    Fly,
}

/// Where a walk goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    /// To this place on the ground, x and z.
    To([f32; 2]),
    /// In front of an avatar.
    Before {
        /// Numbered from 1.
        avatar: u32,
        /// Metres in front of it.
        away: f32,
        /// Metres to its left.
        aside: f32,
    },
    /// As keys do.
    By {
        /// Right and forward, -1 to 1.
        by: [f32; 2],
        /// How long.
        seconds: f32,
    },
}

/// A walk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walk {
    /// Where to.
    pub goal: Goal,
    /// Running.
    pub run: bool,
}

/// Where a turn ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heading {
    /// Degrees; 0 faces +Z, positive to the left.
    To(f32),
    /// Facing this avatar, numbered from 1.
    Towards(u32),
    /// Degrees further to the left.
    By(f32),
}

/// A turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    /// Where to face; `None` stays.
    pub heading: Option<Heading>,
    /// Degrees to look up.
    pub up: Option<f32>,
}

/// What happens to a key or button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Down and up again.
    Press,
    /// Down.
    Hold,
    /// Up.
    Release,
}

/// A mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    /// The left one.
    Left,
    /// The right one.
    Right,
}

/// Raw mouse input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mouse {
    /// The pointer goes to this pixel.
    To([f32; 2]),
    /// The mouse moves by this.
    Motion([f32; 2]),
    /// The wheel turns this many notches.
    Wheel(f32),
    /// A button.
    Button(Action, Button),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Raw {
    Wait(f32),
    Mark(String),
    Walk(RawWalk),
    Turn(RawTurn),
    Gesture(RawGesture),
    Scale(f32),
    View(ViewName),
    Picture(String),
    Key(RawKey),
    Mouse(RawMouse),
    Focus(bool),
    Menu(Vec<String>),
    Dial(f32),
    Resize([u32; 2]),
    Jump,
    Crouch,
    Prone,
    Sit,
    FloorPose,
    Fly,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWalk {
    to: Option<[f32; 2]>,
    before: Option<u32>,
    away: Option<f32>,
    aside: Option<f32>,
    by: Option<[f32; 2]>,
    r#for: Option<f32>,
    #[serde(default)]
    run: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTurn {
    to: Option<f32>,
    towards: Option<u32>,
    by: Option<f32>,
    up: Option<f32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGesture {
    left: Option<u8>,
    right: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKey {
    press: Option<String>,
    hold: Option<String>,
    release: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMouse {
    to: Option<[f32; 2]>,
    motion: Option<[f32; 2]>,
    wheel: Option<f32>,
    press: Option<Button>,
    hold: Option<Button>,
    release: Option<Button>,
}

/// The one of `choices` that is given.
pub(super) fn one_of<T>(choices: impl IntoIterator<Item = Option<T>>, names: &str) -> Result<T, String> {
    let mut given = choices.into_iter().flatten();
    match (given.next(), given.next()) {
        (Some(one), None) => Ok(one),
        _ => Err(format!("needs exactly one of {names}")),
    }
}

pub(super) fn finite(values: &[f32], name: &str) -> Result<(), String> {
    let all = values.iter().all(|v| v.is_finite());
    all.then_some(())
        .ok_or_else(|| format!("`{name}` is not a finite number"))
}

/// The names of pictures and marks.
fn plain_name(name: &str, of: &str) -> Result<(), String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if name.is_empty() || name.len() > 64 || !name.chars().all(plain) {
        return Err(format!("a {of}'s name is 1 to 64 letters, digits, `-` or `_`"));
    }
    Ok(())
}

pub(super) fn positive(value: f32, name: &str) -> Result<(), String> {
    let good = value.is_finite() && value > 0.0;
    good.then_some(())
        .ok_or_else(|| format!("`{name}` must be more than 0"))
}

/// Every key the viewer knows.
pub(crate) fn key_code(name: &str) -> Result<KeyCode, String> {
    use KeyCode::*;
    #[rustfmt::skip]
    const KEYS: &[KeyCode] = &[
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS,
        KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ, Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8,
        Digit9, Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9, F1, F2, F3, F4,
        F5, F6, F7, F8, F9, F10, F11, F12, Backspace, Tab, Enter, Escape, Space, Quote, Comma, Minus, Period, Slash,
        Semicolon, Equal, BracketLeft, Backslash, BracketRight, Backquote, Delete, NumpadDecimal, NumpadDivide,
        NumpadMultiply, NumpadSubtract, NumpadAdd, NumpadEnter, ArrowUp, ArrowDown, ArrowRight, ArrowLeft, Insert, Home,
        End, PageUp, PageDown, ShiftRight, ShiftLeft, ControlRight, ControlLeft, AltRight, AltLeft, SuperRight, SuperLeft,
    ];
    let code = KEYS.iter().find(|&&k| format!("{k:?}") == name);
    code.copied().ok_or_else(|| format!("unknown key `{name}`"))
}

impl Raw {
    fn checked(self, avatars: usize) -> Result<Step, String> {
        let avatar = |n: u32| {
            let there = n >= 1 && n as usize <= avatars;
            there
                .then_some(n)
                .ok_or_else(|| format!("there is no avatar {n}, only 1 to {avatars}"))
        };
        Ok(match self {
            Raw::Wait(seconds) => {
                finite(&[seconds], "wait")?;
                if seconds < 0.0 {
                    return Err("`wait` is negative".into());
                }
                Step::Wait(seconds)
            }
            Raw::Mark(name) => {
                plain_name(&name, "mark")?;
                Step::Mark(name)
            }
            Raw::Walk(w) => Step::Walk(w.checked(avatar)?),
            Raw::Turn(t) => {
                let given = [
                    t.to.map(Heading::To),
                    t.towards.map(Heading::Towards),
                    t.by.map(Heading::By),
                ];
                let heading = if given.iter().all(Option::is_none) && t.up.is_some() {
                    None
                } else {
                    Some(one_of(given, "`to`, `towards`, `by`")?)
                };
                match heading {
                    Some(Heading::To(v) | Heading::By(v)) => finite(&[v], "turn")?,
                    Some(Heading::Towards(n)) => {
                        avatar(n)?;
                    }
                    None => {}
                }
                finite(t.up.as_slice(), "up")?;
                // The view stops there, and the turn would never end.
                if t.up.is_some_and(|u| u.abs() > 89.0) {
                    return Err("`up` is -89 to 89".into());
                }
                Step::Turn(Turn { heading, up: t.up })
            }
            Raw::Gesture(RawGesture { left, right }) => {
                if left.is_none() && right.is_none() {
                    return Err("needs `left` or `right`".into());
                }
                if left.into_iter().chain(right).any(|g| g > 7) {
                    return Err("gestures are 0 to 7".into());
                }
                Step::Gesture { left, right }
            }
            Raw::Scale(factor) => {
                positive(factor, "scale")?;
                Step::Scale(factor)
            }
            Raw::View(v) => Step::View(v.into()),
            Raw::Picture(name) => {
                plain_name(&name, "picture")?;
                Step::Picture(name)
            }
            Raw::Key(k) => {
                let given = [
                    k.press.map(|n| (Action::Press, n)),
                    k.hold.map(|n| (Action::Hold, n)),
                    k.release.map(|n| (Action::Release, n)),
                ];
                let (action, name) = one_of(given, "`press`, `hold`, `release`")?;
                Step::Key(action, key_code(&name)?)
            }
            Raw::Mouse(m) => {
                let given = [
                    m.to.map(Mouse::To),
                    m.motion.map(Mouse::Motion),
                    m.wheel.map(Mouse::Wheel),
                    m.press.map(|b| Mouse::Button(Action::Press, b)),
                    m.hold.map(|b| Mouse::Button(Action::Hold, b)),
                    m.release.map(|b| Mouse::Button(Action::Release, b)),
                ];
                let mouse = one_of(given, "`to`, `motion`, `wheel`, `press`, `hold`, `release`")?;
                match mouse {
                    Mouse::To(v) | Mouse::Motion(v) => finite(&v, "mouse")?,
                    Mouse::Wheel(n) => finite(&[n], "wheel")?,
                    Mouse::Button(..) => {}
                }
                Step::Mouse(mouse)
            }
            Raw::Focus(on) => Step::Focus(on),
            Raw::Menu(names) => {
                if !(1..=MENU).contains(&names.len()) {
                    return Err(format!("`menu` takes 1 to {MENU} names"));
                }
                Step::Menu(names)
            }
            Raw::Dial(value) => {
                if !(0.0..=0.99).contains(&value) {
                    return Err("`dial` is 0 to 0.99".into());
                }
                Step::Dial(value)
            }
            Raw::Resize(size) => {
                window(size, "resize")?;
                Step::Resize(size)
            }
            Raw::Jump => Step::Jump,
            Raw::Crouch => Step::Crouch,
            Raw::Prone => Step::Prone,
            Raw::Sit => Step::Sit,
            Raw::FloorPose => Step::FloorPose,
            Raw::Fly => Step::Fly,
        })
    }
}

impl RawWalk {
    fn checked(self, avatar: impl Fn(u32) -> Result<u32, String>) -> Result<Walk, String> {
        let kinds = [self.to.map(|_| 0), self.before.map(|_| 1), self.by.map(|_| 2)];
        let kind = one_of(kinds, "`to`, `before`, `by`")?;
        if kind != 1 && (self.away.is_some() || self.aside.is_some()) {
            return Err("`away` and `aside` go with `before`".into());
        }
        if kind != 2 && self.r#for.is_some() {
            return Err("`for` goes with `by`".into());
        }
        let goal = if let Some(to) = self.to {
            finite(&to, "to")?;
            Goal::To(to)
        } else if let Some(n) = self.before {
            let away = self.away.ok_or("`before` needs `away`")?;
            let aside = self.aside.unwrap_or(0.0);
            finite(&[away], "away")?;
            finite(&[aside], "aside")?;
            Goal::Before {
                avatar: avatar(n)?,
                away,
                aside,
            }
        } else {
            let by = self.by.unwrap_or_default();
            finite(&by, "by")?;
            if by.iter().any(|v| v.abs() > 1.0) {
                return Err("`by` is -1 to 1, as keys give".into());
            }
            let seconds = self.r#for.ok_or("`by` needs `for`")?;
            positive(seconds, "for")?;
            Goal::By { by, seconds }
        };
        Ok(Walk { goal, run: self.run })
    }
}

impl Scenario {
    /// The scenario in `text`, or what is wrong with it.
    pub fn read(text: &str) -> Result<Scenario, String> {
        let mut file: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let given: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
        let beside = |kind: &str, keys: &[&str]| match keys.iter().find(|k| given.contains_key(**k)) {
            Some(key) => Err(format!("`{key}` beside `{kind}`, whose recording says it")),
            None => Ok(()),
        };
        let desk = file.desk.take().map(|path| {
            beside("desk", &DESK)?;
            Recording::open(&path).map(Arc::new)
        });
        let desk = desk.transpose()?;
        let headset = file.headset.take().map(|path| {
            beside("headset", &HEADSET)?;
            Replay::open(&path).map(Arc::new)
        });
        let headset = headset.transpose()?;
        if let Some(desk) = &desk {
            let start = &desk.start;
            file.avatars = start.avatars.iter().map(|a| a.path.clone()).collect();
            (file.key, file.copies) = (start.key.clone(), start.copies);
            file.world = start.world.as_ref().map(|w| w.path.clone());
            // Of a window, which may be larger than a scenario's pictures.
            file.size = desk.size.map(|s| s.clamp(16, 4096));
        }
        // A recording ends by itself.
        let limit = file.limit.unwrap_or(match desk.is_some() || headset.is_some() {
            true => f32::MAX,
            false => LIMIT,
        });
        if file.avatars.is_empty() {
            return Err("`avatars` is empty".into());
        }
        for name in &file.avatars {
            if GENERATED.contains(&name.as_str()) {
                continue;
            }
            if !name.ends_with(".civpkg") {
                return Err(format!(
                    "`avatars`: {name} is neither lean, bloated, eyes, fades nor a .civpkg"
                ));
            }
            if file.key.is_none() {
                return Err(format!("`key` is missing, which {name} needs"));
            }
        }
        if file.copies == 0 {
            return Err("`copies` is 0".into());
        }
        let count = file.avatars.len().saturating_mul(file.copies as usize);
        if count > AVATARS {
            return Err(format!("`copies` makes {count} avatars, more than {AVATARS}"));
        }
        window(file.size, "size")?;
        if !(1..=1000).contains(&file.rate) {
            return Err("`rate` is 1 to 1000".into());
        }
        positive(limit, "limit")?;
        positive(file.real_limit, "real_limit")?;
        finite(&file.pictures, "pictures")?;
        if file.pictures.iter().any(|&t| t < 0.0) {
            return Err("`pictures` has a time before 0".into());
        }
        if file.cameras.len() > CAMERAS {
            return Err(format!("`cameras` has more than {CAMERAS}"));
        }
        let mut cameras: Vec<Camera> = Vec::new();
        for (k, value) in file.cameras.into_iter().enumerate() {
            let raw = RawCamera::deserialize(value).map_err(|e| e.to_string());
            let camera = raw.and_then(|r| r.checked(count)).and_then(|c| {
                let new = cameras.iter().all(|o| o.name != c.name);
                new.then_some(c).ok_or_else(|| "a second camera of this name".into())
            });
            cameras.push(camera.map_err(|e| format!("camera {}: {}", k + 1, e.trim_end()))?);
        }
        if file.steps.len() > STEPS {
            return Err(format!("`steps` has more than {STEPS}"));
        }
        let steps = file.steps.into_iter().enumerate().map(|(k, value)| {
            let raw = Raw::deserialize(value).map_err(|e| e.to_string());
            (raw.and_then(|r| r.checked(count))).map_err(|e| format!("step {}: {}", k + 1, e.trim_end()))
        });
        let steps: Vec<Step> = steps.collect::<Result<_, _>>()?;
        check_names(&file.pictures, &steps, &cameras)?;
        let diffs = diff::read(file.diffs, &cameras, &steps)?;
        let films = films::read(file.sheets, file.videos, file.curves, &cameras, count)?;
        let recorded = desk.as_ref().map_or(Vec::new(), |d| d.marks());
        let mut marks: Vec<&str> = recorded.iter().map(String::as_str).collect();
        for (k, step) in steps.iter().enumerate() {
            if let Step::Mark(name) = step {
                if marks.contains(&name.as_str()) {
                    return Err(format!("step {}: a mark is already called `{name}`", k + 1));
                }
                marks.push(name.as_str());
            }
        }
        if file.expect.len() > STEPS {
            return Err(format!("`expect` has more than {STEPS}"));
        }
        let compared: Vec<&str> = diffs.iter().map(|d| d.name.as_str()).collect();
        let expect = file.expect.into_iter().enumerate().map(|(k, value)| {
            let raw = RawExpect::deserialize(value).map_err(|e| e.to_string());
            (raw.and_then(|r| r.checked(count, &marks, &compared)))
                .map_err(|e| format!("expect {}: {}", k + 1, e.trim_end()))
        });
        let expect = expect.collect::<Result<_, _>>()?;
        Ok(Scenario {
            steps,
            expect,
            cameras,
            diffs,
            films,
            avatars: file.avatars,
            key: file.key,
            copies: file.copies,
            world: file.world,
            headset,
            size: desk.as_ref().map_or(file.size, |d| d.size),
            desk,
            rate: file.rate,
            seed: file.seed,
            limit,
            real_limit: file.real_limit,
            view: file.view.into(),
            pictures: file.pictures,
        })
    }
}

impl Scenario {
    /// When its frames are.
    pub(super) fn clock(&self) -> Clock {
        match (&self.desk, &self.headset) {
            (Some(desk), _) => Clock::Times(Arc::clone(&desk.times)),
            (_, Some(headset)) => Clock::Times(Arc::clone(&headset.times)),
            _ => Clock::Rate(self.rate),
        }
    }
}

/// That no picture's file is another's: `<frame>-<picture>-<camera>.png` and, of differences, `<frame>-diff-<name>.png`.
fn check_names(times: &[f32], steps: &[Step], cameras: &[Camera]) -> Result<(), String> {
    let timed = (!times.is_empty()).then_some(TIMED);
    let taken = steps.iter().filter_map(|s| match s {
        Step::Picture(name) => Some(name.as_str()),
        _ => None,
    });
    let names: Vec<&str> = timed.into_iter().chain(taken).collect();
    for name in &names {
        if *name == "diff" || name.starts_with("diff-") {
            return Err(format!("picture {name}: names of differences begin with `diff-`"));
        }
        for camera in cameras {
            let with = format!("{name}-{}", camera.name);
            if names.contains(&with.as_str()) {
                let camera = &camera.name;
                return Err(format!(
                    "picture {with}: its file is that of picture {name} from camera {camera}"
                ));
            }
        }
    }
    Ok(())
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let action = |a: &Action| match a {
            Action::Press => "press",
            Action::Hold => "hold",
            Action::Release => "release",
        };
        match self {
            Step::Wait(s) => write!(f, "wait {s}"),
            Step::Mark(name) => write!(f, "mark {name}"),
            Step::Walk(w) => {
                match w.goal {
                    Goal::To([x, z]) => write!(f, "walk to [{x}, {z}]")?,
                    Goal::Before { avatar, away, aside } => {
                        write!(f, "walk before {avatar}, away {away}")?;
                        if aside != 0.0 {
                            write!(f, ", aside {aside}")?;
                        }
                    }
                    Goal::By { by: [x, z], seconds } => write!(f, "walk by [{x}, {z}], for {seconds}")?,
                }
                if w.run {
                    write!(f, ", run")?;
                }
                Ok(())
            }
            Step::Turn(t) => {
                write!(f, "turn")?;
                match t.heading {
                    Some(Heading::To(d)) => write!(f, " to {d}")?,
                    Some(Heading::Towards(n)) => write!(f, " towards {n}")?,
                    Some(Heading::By(d)) => write!(f, " by {d}")?,
                    None => {}
                }
                match t.up {
                    Some(up) if t.heading.is_some() => write!(f, ", up {up}"),
                    Some(up) => write!(f, " up {up}"),
                    None => Ok(()),
                }
            }
            Step::Gesture { left, right } => {
                write!(f, "gesture")?;
                if let Some(l) = left {
                    write!(f, " left {l}")?;
                }
                if let Some(r) = right {
                    let comma = if left.is_some() { "," } else { "" };
                    write!(f, "{comma} right {r}")?;
                }
                Ok(())
            }
            Step::Scale(s) => write!(f, "scale {s}"),
            Step::View(v) => write!(f, "view {}", format!("{v:?}").to_lowercase()),
            Step::Picture(name) => write!(f, "picture {name}"),
            Step::Key(a, code) => write!(f, "key {} {code:?}", action(a)),
            Step::Mouse(m) => match m {
                Mouse::To([x, y]) => write!(f, "mouse to [{x}, {y}]"),
                Mouse::Motion([x, y]) => write!(f, "mouse motion [{x}, {y}]"),
                Mouse::Wheel(n) => write!(f, "mouse wheel {n}"),
                Mouse::Button(a, b) => write!(f, "mouse {} {}", action(a), format!("{b:?}").to_lowercase()),
            },
            Step::Focus(on) => write!(f, "focus {on}"),
            Step::Menu(names) => write!(f, "menu {}", names.join(" > ")),
            Step::Dial(value) => write!(f, "dial {value}"),
            Step::Resize([w, h]) => write!(f, "resize [{w}, {h}]"),
            Step::Jump => f.write_str("jump"),
            Step::Crouch => f.write_str("crouch"),
            Step::Prone => f.write_str("prone"),
            Step::Sit => f.write_str("sit"),
            Step::FloorPose => f.write_str("floor_pose"),
            Step::Fly => f.write_str("fly"),
        }
    }
}
