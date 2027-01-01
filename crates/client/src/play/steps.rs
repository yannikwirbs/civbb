//! Does a scenario's steps, one after the other: each sets the input of the frames after it (ADR 0312).

use std::f32::consts::{PI, TAU};
use std::io::Write;

use civbb_core::math::{add, rotate};
use civbb_format::math::Vec3;
use serde_json::Value;
use winit::event::MouseButton;

use super::desk::told;
use super::log::Log;
use super::menu::Pressing;
use super::pictures::Pictures;
use super::scenario::{Action, Button, Goal, Heading, Mouse, Step, Turn, Walk};
use crate::frame::Runtime;
use crate::island::Island;
use crate::player::{FloorPose, Input, Player, Posture};
use crate::view::{Happened, Stage};

/// How near a walk's goal is reached, in metres; also what it has to come nearer within a second.
const THERE: f32 = 0.05;
/// How fast a turn is, in radians a second.
const TURNS: f32 = PI;
/// How far up or down the view goes.
const UP: f32 = 89.0 * PI / 180.0;

/// What changes when a step that the world can refuse is done.
type Stance = (bool, Option<FloorPose>, bool, Posture);

/// A step under way.
enum Running {
    /// Lets these frames pass.
    Frames(u32),
    /// Walks as keys do for these frames.
    WalkBy(u32),
    WalkTo(WalkTo),
    Turn(Turning),
    /// Waits for the stance to change.
    Change {
        before: Stance,
        left: u32,
    },
    /// Lets a key or button go after a frame.
    Up(Happened, u32),
    Picture(String),
    Menu(Pressing),
}

struct WalkTo {
    goal: [f32; 2],
    run: bool,
    /// Where the player was a frame before, and the way to the goal from there.
    last: Option<([f32; 2], [f32; 2])>,
    /// How much of full speed the last frame walked at.
    share: f32,
    /// The nearest so far and the frames since it was passed by [`THERE`].
    nearest: f32,
    stalled: u32,
}

struct Turning {
    /// Still to turn, left and up, in radians.
    left: [f32; 2],
    /// Where that ends.
    goal: [Option<f32>; 2],
}

/// The steps of a run.
pub(super) struct Steps {
    list: Vec<Step>,
    /// The step under way or next.
    at: usize,
    running: Option<Running>,
    rate: u32,
}

impl Steps {
    /// `list` at `rate` frames a second.
    pub fn new(list: Vec<Step>, rate: u32) -> Self {
        Self {
            list,
            at: 0,
            running: None,
            rate,
        }
    }

    /// Goes on after a frame; true when all are done, `Err` naming the step that can't be.
    pub fn advance<W: Write>(
        &mut self,
        stage: &mut Stage,
        log: &mut Log<W>,
        pictures: &mut Pictures,
    ) -> Result<bool, String> {
        loop {
            let running = match &mut self.running {
                Some(running) => running,
                None => {
                    let Some(step) = self.list.get(self.at) else {
                        return Ok(true);
                    };
                    let text = step.to_string();
                    log.event(&self.who(), "begin", &[("step", text.into())]);
                    match start(step, self.rate, stage, log) {
                        Ok(running) => self.running.insert(running),
                        Err(why) => return Err(self.stop(log, why)),
                    }
                }
            };
            match advance(running, self.rate, stage, log, pictures) {
                Ok(false) => return Ok(false),
                Ok(true) => {
                    log.event(&self.who(), "done", &[]);
                    self.running = None;
                    self.at += 1;
                }
                Err(why) => return Err(self.stop(log, why)),
            }
        }
    }

    /// Fails the step under way with `why`, and says so with its name.
    pub fn stop<W: Write>(&mut self, log: &mut Log<W>, why: String) -> String {
        self.running = None;
        let Some(step) = self.list.get(self.at) else {
            // Only pictures were still to come.
            log.event("client", "error", &[("why", why.as_str().into())]);
            return format!("pictures: {why}");
        };
        log.event(&self.who(), "failed", &[("why", why.as_str().into())]);
        format!("step {} ({step}): {why}", self.at + 1)
    }

    fn who(&self) -> String {
        format!("step {}", self.at + 1)
    }
}

fn player(stage: &mut Stage) -> Player {
    *stage.runtime().world.resource::<Player>()
}

fn stance(p: &Player) -> Stance {
    (p.station.is_some(), p.floor_pose, p.flying, p.posture)
}

/// Avatar `n`, numbered from 1.
fn avatar(runtime: &Runtime, n: u32) -> Result<&Island, String> {
    let islands = runtime.islands().into_iter().filter(|i| i.id != u64::MAX);
    (islands.into_iter())
        .nth((n as usize).saturating_sub(1))
        .ok_or_else(|| format!("there is no avatar {n}"))
}

/// The angle in -PI to PI that equals `a`.
fn wrap(a: f32) -> f32 {
    a - TAU * (a / TAU).round()
}

/// Gives `happened` to the viewer and writes it to the log, as the window's input would be.
pub(super) fn send<W: Write>(stage: &mut Stage, log: &mut Log<W>, happened: Happened) {
    let event = match happened {
        Happened::Cursor([x, y]) => Some(("cursor", vec![("to", vec![x as f32, y as f32].into())])),
        other => told(&other),
    };
    if let Some((event, fields)) = event {
        log.event("input", event, &fields);
    }
    stage.happens(happened);
}

/// Does what `step` does at once and says what is left.
fn start<W: Write>(step: &Step, rate: u32, stage: &mut Stage, log: &mut Log<W>) -> Result<Running, String> {
    let frames = |seconds: f32| (f64::from(seconds) * f64::from(rate)).round() as u32;
    let change = |stage: &mut Stage, set: fn(&mut Input)| {
        let before = stance(&player(stage));
        set(&mut stage.runtime().world.resource_mut::<Input>());
        Running::Change { before, left: rate }
    };
    Ok(match *step {
        Step::Wait(seconds) => Running::Frames(frames(seconds)),
        Step::Mark(ref name) => {
            log.event("client", "mark", &[("name", name.as_str().into())]);
            Running::Frames(0)
        }
        Step::Walk(walk) => start_walk(walk, frames, stage)?,
        Step::Turn(turn) => Running::Turn(start_turn(turn, stage)?),
        Step::Gesture { left, right } => {
            let mut input = stage.runtime().world.resource_mut::<Input>();
            for (hand, gesture) in [left, right].into_iter().enumerate() {
                if let Some(g) = gesture {
                    input.gestures[hand] = g;
                }
            }
            Running::Frames(1)
        }
        Step::Scale(factor) => {
            stage.runtime().world.resource_mut::<Input>().resize = Some(factor);
            Running::Frames(1)
        }
        Step::View(view) => {
            stage.view(view);
            Running::Frames(0)
        }
        Step::Picture(ref name) => Running::Picture(name.clone()),
        Step::Key(action, code) => {
            let key = |stage: &mut Stage, log: &mut Log<W>, down: bool| {
                let fields = [("key", format!("{code:?}").into()), ("down", down.into())];
                log.event("input", "key", &fields);
                stage.happens(Happened::Key(code, down));
            };
            key(stage, log, action != Action::Release);
            match action {
                Action::Press => Running::Up(Happened::Key(code, false), 1),
                _ => Running::Frames(0),
            }
        }
        Step::Mouse(mouse) => {
            let (event, fields, happened): (_, Vec<(&str, Value)>, _) = match mouse {
                Mouse::To([x, y]) => (
                    "cursor",
                    vec![("to", vec![x, y].into())],
                    Happened::Cursor([x.into(), y.into()]),
                ),
                Mouse::Motion([x, y]) => (
                    "motion",
                    vec![("by", vec![x, y].into())],
                    Happened::Motion([x.into(), y.into()]),
                ),
                Mouse::Wheel(n) => ("wheel", vec![("notches", n.into())], Happened::Wheel(n)),
                Mouse::Button(action, button) => {
                    let button = match button {
                        Button::Left => MouseButton::Left,
                        Button::Right => MouseButton::Right,
                    };
                    let down = action != Action::Release;
                    let fields = vec![("button", format!("{button:?}").to_lowercase().into())];
                    let happened = Happened::Button(button, down);
                    ("button", [fields, vec![("down", down.into())]].concat(), happened)
                }
            };
            log.event("input", event, &fields);
            stage.happens(happened);
            match (mouse, happened) {
                (Mouse::Button(Action::Press, _), Happened::Button(button, _)) => {
                    Running::Up(Happened::Button(button, false), 1)
                }
                _ => Running::Frames(0),
            }
        }
        Step::Focus(on) => {
            log.event("input", "focus", &[("on", on.into())]);
            stage.happens(Happened::Focused(on));
            Running::Frames(0)
        }
        Step::Menu(ref names) => Running::Menu(Pressing::menu(names.clone())),
        Step::Dial(value) => Running::Menu(Pressing::dial(value, stage)?),
        Step::Resize(size) => {
            send(stage, log, Happened::Resized(size));
            Running::Frames(1)
        }
        Step::Jump => {
            stage.runtime().world.resource_mut::<Input>().jump = true;
            Running::Frames(1)
        }
        Step::Crouch => change(stage, |i| i.crouch = true),
        Step::Prone => change(stage, |i| i.prone = true),
        Step::Sit => change(stage, |i| i.interact = true),
        Step::FloorPose => change(stage, |i| i.pose = true),
        Step::Fly => change(stage, |i| i.fly = true),
    })
}

fn start_walk(walk: Walk, frames: impl Fn(f32) -> u32, stage: &mut Stage) -> Result<Running, String> {
    let goal = match walk.goal {
        Goal::By { by, seconds } => {
            stage.walk(Some(by), walk.run);
            return Ok(Running::WalkBy(frames(seconds)));
        }
        Goal::To(goal) => goal,
        Goal::Before { avatar: n, away, aside } => {
            let origin = avatar(stage.runtime(), n)?.origin;
            let at = add(origin.pos, rotate(origin.rot, [aside, 0.0, away]));
            [at[0], at[2]]
        }
    };
    Ok(Running::WalkTo(WalkTo {
        goal,
        run: walk.run,
        last: None,
        share: 1.0,
        nearest: f32::INFINITY,
        stalled: 0,
    }))
}

fn start_turn(turn: Turn, stage: &mut Stage) -> Result<Turning, String> {
    let now = player(stage);
    let mut up = turn.up.map(f32::to_radians);
    let (yaw, left) = match turn.heading {
        None => (None, 0.0),
        Some(Heading::To(degrees)) => {
            let yaw = degrees.to_radians();
            (Some(yaw), wrap(yaw - now.heading()))
        }
        Some(Heading::By(degrees)) => (Some(now.heading() + degrees.to_radians()), degrees.to_radians()),
        Some(Heading::Towards(n)) => {
            let runtime = stage.runtime();
            let other = avatar(runtime, n)?;
            // Before the first frame an island has no eyes to look at, only a place.
            let there: Vec3 = other.eye_point().unwrap_or(other.origin.pos);
            let own = now.island.and_then(|e| runtime.world.get::<Island>(e));
            let eye = own.and_then(Island::eye_point);
            let from = eye.unwrap_or(now.pos);
            let [x, y, z] = [0, 1, 2].map(|k| there[k] - from[k]);
            let flat = x.hypot(z);
            if up.is_none() && eye.is_some() && other.eye_point().is_some() && flat > 1e-3 {
                up = Some(y.atan2(flat));
            }
            match flat > 1e-3 {
                true => {
                    let yaw = x.atan2(z);
                    (Some(yaw), wrap(yaw - now.heading()))
                }
                false => (None, 0.0),
            }
        }
    };
    let up = up.map(|u| u.clamp(-UP, UP));
    Ok(Turning {
        left: [left, up.map_or(0.0, |u| u - now.pitch)],
        goal: [yaw, up],
    })
}

/// Goes on with `running` after a frame; true when it is done.
fn advance<W: Write>(
    running: &mut Running,
    rate: u32,
    stage: &mut Stage,
    log: &mut Log<W>,
    pictures: &mut Pictures,
) -> Result<bool, String> {
    Ok(match running {
        Running::Frames(left) => count(left),
        Running::WalkBy(left) => {
            let done = count(left);
            if done {
                stage.walk(None, false);
            }
            done
        }
        Running::WalkTo(walk) => {
            let done = walk.advance(rate, stage)?;
            if done {
                stage.walk(None, false);
            }
            done
        }
        Running::Turn(turn) => turn.advance(rate, stage)?,
        Running::Change { before, left } => {
            if stance(&player(stage)) != *before {
                true
            } else if count(left) {
                return Err("nothing changed within 1 s".into());
            } else {
                false
            }
        }
        // The frame it was down in has passed.
        Running::Up(up, left) => {
            let done = count(left);
            if done {
                stage.happens(*up);
            }
            done
        }
        Running::Menu(pressing) => pressing.advance(rate, stage, log)?,
        Running::Picture(name) => {
            if stage.frame() == 0 {
                false
            } else {
                pictures.take(stage, log, name)?;
                true
            }
        }
    })
}

fn count(left: &mut u32) -> bool {
    let done = *left == 0;
    *left = left.saturating_sub(1);
    done
}

impl WalkTo {
    fn advance(&mut self, rate: u32, stage: &mut Stage) -> Result<bool, String> {
        let p = player(stage);
        let at = [p.pos[0], p.pos[2]];
        let way = [0, 1].map(|k| self.goal[k] - at[k]);
        let away = way[0].hypot(way[1]);
        let passed = self.last.is_some_and(|(_, l)| l[0] * way[0] + l[1] * way[1] <= 0.0);
        if away <= THERE || passed {
            return Ok(true);
        }
        if away < self.nearest - THERE {
            (self.nearest, self.stalled) = (away, 0);
        } else {
            self.stalled += 1;
            if self.stalled >= rate {
                return Err(format!("blocked at [{:.2}, {:.2}], {away:.1} m away", at[0], at[1]));
            }
        }
        // What a frame at full speed walks, to slow down for the last one.
        let full = self
            .last
            .map_or(0.0, |(l, _)| (at[0] - l[0]).hypot(at[1] - l[1]) / self.share);
        self.share = if away < full { away / full } else { 1.0 };
        self.last = Some((at, way));
        let (forward, right) = (p.forward(), p.right());
        let along = |axis: Vec3| (way[0] * axis[0] + way[1] * axis[2]) / away * self.share;
        stage.walk(Some([along(right), along(forward)]), self.run);
        Ok(false)
    }
}

impl Turning {
    fn advance(&mut self, rate: u32, stage: &mut Stage) -> Result<bool, String> {
        if self.left.iter().all(|l| l.abs() < 1e-6) {
            let p = player(stage);
            let off = |goal: Option<f32>, now: f32| goal.is_some_and(|g| wrap(g - now).abs() > 1f32.to_radians());
            if off(self.goal[0], p.heading()) || off(self.goal[1], p.pitch) {
                let [yaw, pitch] = [p.heading(), p.pitch].map(|a| wrap(a).to_degrees());
                return Err(format!("cannot turn: still at yaw {yaw:.0}, pitch {pitch:.0}"));
            }
            return Ok(true);
        }
        let most = TURNS / rate as f32;
        let mut input = stage.runtime().world.resource_mut::<Input>();
        for (look, left) in input.look.iter_mut().zip(&mut self.left) {
            let step = left.clamp(-most, most);
            *look += step;
            *left -= step;
        }
        Ok(false)
    }
}
