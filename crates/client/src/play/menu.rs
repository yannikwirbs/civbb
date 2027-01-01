//! The steps that press the expression menu's entries by name and turn its dials, as a mouse does: Tab, the cursor
//! on a sector and the left button, never a parameter written (ADR 0312).

use std::f32::consts::TAU;
use std::io::Write;

use civbb_format::expressions::{Control, ControlKind};
use civbb_ui::radial::Ring;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use super::log::Log;
use super::steps::send;
use crate::menu::ExpressionMenu;
use crate::view::{Happened, Stage};

/// The most names an error lists, and the most characters of each: they come from the avatar's file.
const LISTED: usize = 20;
const NAME: usize = 64;

/// A `menu` or `dial` step under way. Each call of [`Pressing::advance`] sends one input, which the next frame takes.
pub(super) struct Pressing {
    /// The names to press, page by page; none for a dial.
    names: Vec<String>,
    /// Where a dial is turned to.
    dial: f32,
    next: Next,
}

#[derive(Clone, Copy)]
enum Next {
    /// A menu that is open is closed, so that the path starts at the root.
    Start,
    Closed,
    Open,
    Opened,
    /// Presses name `i`.
    Point(usize),
    /// The button is down on name `i` for this many frames more.
    Held {
        i: usize,
        frames: u32,
        close: bool,
    },
    /// The cursor turns the dial.
    Turn,
    Leave,
    Left,
    Shut,
    Shutting,
    Done,
}

impl Pressing {
    pub fn menu(names: Vec<String>) -> Self {
        let next = Next::Start;
        Self { names, dial: 0.0, next }
    }

    /// `value` 0 to 1 of a full turn, on the dial that is open.
    pub fn dial(value: f32, stage: &mut Stage) -> Result<Self, String> {
        let menu = stage.runtime().world.resource::<ExpressionMenu>();
        let open = menu.shown().and_then(|m| menu.radial.puppet(m));
        if !open.is_some_and(|c| matches!(c.kind, ControlKind::RadialPuppet)) {
            return Err("no dial is open".into());
        }
        let (names, next) = (Vec::new(), Next::Turn);
        Ok(Self {
            names,
            dial: value,
            next,
        })
    }

    /// Goes on after a frame; true when done.
    pub fn advance<W: Write>(&mut self, rate: u32, stage: &mut Stage, log: &mut Log<W>) -> Result<bool, String> {
        let open = |stage: &mut Stage| stage.runtime().world.resource::<ExpressionMenu>().radial.is_open();
        let tab = |stage: &mut Stage, log: &mut Log<W>, down| send(stage, log, Happened::Key(KeyCode::Tab, down));
        let button = |stage: &mut Stage, log: &mut Log<W>, down| {
            send(stage, log, Happened::Button(MouseButton::Left, down));
        };
        self.next = match self.next {
            Next::Start if open(stage) => {
                tab(stage, log, true);
                Next::Closed
            }
            Next::Start | Next::Open => {
                tab(stage, log, true);
                Next::Opened
            }
            Next::Closed => {
                tab(stage, log, false);
                Next::Open
            }
            Next::Opened => {
                tab(stage, log, false);
                if !open(stage) {
                    return Err("the menu did not open".into());
                }
                Next::Point(0)
            }
            Next::Point(i) => self.point(i, rate, stage, log)?,
            Next::Held { i, frames: 0, close } => {
                button(stage, log, false);
                match (i + 1 < self.names.len(), close) {
                    (true, _) => Next::Point(i + 1),
                    (false, true) => Next::Shut,
                    (false, false) => Next::Done,
                }
            }
            Next::Held { i, frames, close } => Next::Held {
                i,
                frames: frames - 1,
                close,
            },
            Next::Turn => {
                let ring = ring(stage);
                let to = ring.at(ring.outer, self.dial * TAU);
                send(stage, log, Happened::Cursor(to.map(f64::from)));
                Next::Leave
            }
            Next::Leave => {
                button(stage, log, true);
                Next::Left
            }
            Next::Left => {
                button(stage, log, false);
                Next::Shut
            }
            Next::Shut => {
                tab(stage, log, true);
                Next::Shutting
            }
            Next::Shutting => {
                tab(stage, log, false);
                if open(stage) {
                    return Err("the menu did not close".into());
                }
                return Ok(true);
            }
            Next::Done => return Ok(true),
        };
        Ok(false)
    }

    /// Presses name `i` on the open page.
    fn point<W: Write>(&self, i: usize, rate: u32, stage: &mut Stage, log: &mut Log<W>) -> Result<Next, String> {
        let ring = ring(stage);
        let menu = stage.runtime().world.resource::<ExpressionMenu>();
        let page = menu.shown().and_then(|m| menu.radial.page(m));
        let controls = &page.ok_or("the menu has no page")?.controls;
        let name = &self.names[i];
        let n = controls.len();
        let found = controls.iter().position(|c| &c.name == name);
        let at = found.ok_or_else(|| format!("no `{name}` here, only {}", listed(controls)))?;
        let last = i + 1 == self.names.len();
        let kind = &controls[at].kind;
        if !last && !matches!(kind, ControlKind::SubMenu(_)) {
            return Err(format!("`{name}` is no page"));
        }
        // One frame of a button is too short: an emote layer finds its parameter back at 0 while it still prepares.
        let frames = match kind {
            ControlKind::Button if last => rate.div_ceil(2).saturating_sub(1),
            _ => 0,
        };
        let close = matches!(kind, ControlKind::Button | ControlKind::Toggle);
        let to = ring.at((ring.inner + ring.outer) / 2.0, Ring::middle(n, at));
        send(stage, log, Happened::Cursor(to.map(f64::from)));
        send(stage, log, Happened::Button(MouseButton::Left, true));
        Ok(Next::Held { i, frames, close })
    }
}

/// Where the menu's ring is in the window.
fn ring(stage: &mut Stage) -> Ring {
    let menu = stage.runtime().world.resource::<ExpressionMenu>();
    Ring::beside(menu.screen, menu.radial.side)
}

/// The names of a page, cut for an error.
fn listed(controls: &[Control]) -> String {
    let cut = |c: &Control| format!("`{}`", c.name.chars().take(NAME).collect::<String>());
    let mut names: Vec<String> = controls.iter().take(LISTED).map(cut).collect();
    if controls.len() > LISTED {
        names.push("...".into());
    }
    names.join(", ")
}
