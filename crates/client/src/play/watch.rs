//! Fills the log from a runtime after each frame (ADR 0312): the player, the avatars, the scripts and the menu.

use std::collections::BTreeSet;
use std::io::Write;

use civbb_core::math::length;
use civbb_format::state::EntryKind;

use super::log::{Log, Seen};
use crate::comfort::Comfort;
use crate::frame::Runtime;
use crate::hands::Felt;
use crate::island::{Island, Model};
use crate::menu::ExpressionMenu;
use crate::pickups::Pickups;
use crate::player::{FloorPose, Player, Posture, View};
use crate::press::Press;
use crate::scripts::Scripts;

/// The most characters of a name from an avatar's file.
const NAME: usize = 64;

/// The world's island.
const WORLD: u64 = u64::MAX;

/// A layer's state and the destination of its cross-fade.
type Plays = (u32, Option<u32>);

/// What [`Watch`] keeps between frames.
#[derive(Default)]
pub struct Watch {
    avatars: Vec<Avatar>,
    /// The scripts' lines already written.
    lines: usize,
    troubled: bool,
    /// Meshes not drawn; kept to not allocate it each frame.
    hidden: Vec<f32>,
}

/// What is kept of one avatar.
struct Avatar {
    /// Which compiled avatar the keys are of.
    model: usize,
    who: String,
    lids: f32,
    /// Whether lids and look were written, and so have to be taken back.
    had: bool,
    /// Per layer its key, and what was last written of it.
    layers: Vec<(String, Option<Plays>)>,
    /// Per state entry its key and tolerance.
    params: Vec<(String, f32)>,
}

impl Avatar {
    fn new(number: usize, model: &Model) -> Self {
        let mut used = BTreeSet::new();
        // Two names that are one after cutting stay two keys.
        let mut key = |kind: &str, name: &str| {
            let name: String = name.chars().take(NAME).collect();
            let mut key = format!("{kind} {name}");
            let mut n = 1;
            while !used.insert(key.clone()) {
                n += 1;
                key = format!("{kind} {name}#{n}");
            }
            key
        };
        let controller = model.controller();
        Self {
            model: std::ptr::from_ref(model) as usize,
            who: format!("avatar {number}"),
            lids: 0.0,
            had: false,
            layers: controller.map_or_else(Vec::new, |c| {
                let layers = c.animator.layers.iter();
                layers.map(|l| (key("state", &l.name), None)).collect()
            }),
            params: controller.map_or_else(Vec::new, |c| {
                let entries = c.state.entries.iter();
                let tolerance = |k| if k == EntryKind::Float { 0.05 } else { 0.0 };
                entries.map(|e| (key("param", &e.name), tolerance(e.kind))).collect()
            }),
        }
    }
}

impl Watch {
    /// Writes to `log` what has changed, after a frame.
    pub fn look<W: Write>(&mut self, runtime: &mut Runtime, log: &mut Log<W>) {
        if let Some(player) = runtime.world.get_resource::<Player>() {
            player_values(player, log);
        }
        if let Some(comfort) = runtime.world.get_resource::<Comfort>() {
            log.value("player", "vignette", comfort.vignette, 0.01);
        }
        self.avatars(runtime, log);
        if let Some(scripts) = runtime.world.get_resource::<Scripts>() {
            for line in scripts.lines().iter().skip(self.lines) {
                log.event("scripts", "line", &[("text", line.as_str().into())]);
            }
            self.lines = scripts.lines().len();
            if let (false, Some(why)) = (self.troubled, scripts.trouble()) {
                log.event("scripts", "trouble", &[("text", why.into())]);
                self.troubled = true;
            }
            // By the nodes' numbers in the world.
            let presses = runtime.world.get_resource::<Press>().map(Press::targets);
            let takes = runtime.world.get_resource::<Pickups>().map(Pickups::targets);
            for (h, hand) in ["left", "right"].into_iter().enumerate() {
                let all = [
                    ("presses", presses.and_then(|t| t[h])),
                    ("takes", takes.and_then(|t| t[h])),
                    ("holds", scripts.holds(h)),
                ];
                for (key, node) in all {
                    log.value("player", &format!("{hand} {key}"), node.map(|n| n as f32), 0.0);
                }
            }
        }
        if let Some(felt) = runtime.world.get_resource::<Felt>() {
            let (closed, pulls) = (felt.closed(), felt.pulls());
            for (h, hand) in ["left", "right"].into_iter().enumerate() {
                log.value("player", &format!("{hand} closed"), closed[h], 0.0);
                log.value("player", &format!("{hand} pulls"), pulls[h], 0.0);
            }
        }
        if let Some(menu) = runtime.world.get_resource::<ExpressionMenu>() {
            log.value("menu", "open", menu.radial.is_open(), 0.0);
        }
    }

    fn avatars<W: Write>(&mut self, runtime: &Runtime, log: &mut Log<W>) {
        let mut islands = runtime.islands();
        islands.retain(|i| i.id != WORLD);
        for (k, island) in islands.iter().enumerate() {
            let model = std::ptr::from_ref(island.model()) as usize;
            if self.avatars.get(k).is_none_or(|a| a.model != model) {
                let new = Avatar::new(k + 1, island.model());
                match self.avatars.get_mut(k) {
                    Some(old) => *old = new,
                    None => self.avatars.push(new),
                }
            }
            let avatar = &mut self.avatars[k];
            let who = avatar.who.as_str();
            log.value(who, "at", &island.origin.pos[..], 0.02);
            eyes(island, &islands, who, (&mut avatar.lids, &mut avatar.had), log);
            states(island, who, &mut avatar.layers, log);
            for ((key, tolerance), &v) in avatar.params.iter().zip(island.params()) {
                log.value(who, key, v, *tolerance);
            }
            // Before its first step an island draws nothing yet, which says nothing.
            if !island.world().is_empty() {
                self.hidden.clear();
                let drawn = island.drawn().iter().enumerate();
                self.hidden.extend(drawn.filter(|(_, d)| !**d).map(|(m, _)| m as f32));
                log.value(who, "hidden", self.hidden.as_slice(), 0.0);
            }
        }
    }
}

fn eyes<W: Write>(
    island: &Island,
    islands: &[&Island],
    who: &str,
    (last, had): (&mut f32, &mut bool),
    log: &mut Log<W>,
) {
    let eyes = island.eyes();
    let kind = island
        .has_eyes()
        .then(|| if eyes.is_some() { "own" } else { "animated" });
    log.value(who, "eyes", kind, 0.0);
    let looked = eyes.and_then(|e| e.target());
    let looked = looked.and_then(|id| islands.iter().position(|i| i.id == id));
    let looked = looked.map_or(Seen::Null, |k| format!("avatar {}", k + 1).into());
    log.value(who, "looks_at", looked, 0.0);
    let Some(eyes) = eyes else {
        // A value holds until its next line, so what the eyes did last is taken back.
        if *had || island.has_eyes() {
            log.value(who, "lids", Seen::Null, 0.0);
            log.value(who, "look", Seen::Null, 0.0);
        }
        *last = 0.0;
        return;
    };
    *had = true;
    let lids = eyes.closed();
    // Open and shut are always written, however near the last value was.
    let tolerance = if lids == 0.0 || lids == 1.0 { 0.0 } else { 0.1 };
    log.value(who, "lids", lids, tolerance);
    log.value(who, "look", &eyes.look()[..], 1.0);
    if *last <= 0.5 && lids > 0.5 {
        log.event(who, "blink", &[]);
    }
    *last = lids;
}

fn states<W: Write>(island: &Island, who: &str, layers: &mut [(String, Option<Plays>)], log: &mut Log<W>) {
    let (Some(controller), Some(animator)) = (island.model().controller(), island.animator()) else {
        return;
    };
    for (i, ((key, last), layer)) in layers.iter_mut().zip(&controller.animator.layers).enumerate() {
        let Some(run) = animator.layer(i) else {
            continue;
        };
        let now = (run.current, run.active.map(|a| a.to.state));
        if *last == Some(now) {
            continue;
        }
        *last = Some(now);
        let name = |s: u32| -> String {
            let state = layer.state_machine.states.get(s as usize);
            state.map_or_else(String::new, |s| s.name.chars().take(NAME).collect())
        };
        let text = match now.1 {
            Some(to) => format!("{} > {}", name(now.0), name(to)),
            None => name(now.0),
        };
        log.value(who, key, text, 0.0);
    }
}

fn player_values<W: Write>(p: &Player, log: &mut Log<W>) {
    const WHO: &str = "player";
    let degrees = |radians: f32| {
        let d = radians.to_degrees();
        d - 360.0 * (d / 360.0).round()
    };
    log.value(WHO, "at", &p.pos[..], 0.02);
    log.value(WHO, "yaw", degrees(p.yaw), 1.0);
    log.value(WHO, "pitch", degrees(p.pitch), 1.0);
    log.value(WHO, "aside", degrees(p.aside), 1.0);
    log.value(WHO, "lean", &p.lean[..], 0.01);
    let view = match p.view {
        View::Orbit => "orbit",
        View::First => "first",
        View::Third => "third",
    };
    log.value(WHO, "view", view, 0.0);
    let posture = match p.posture {
        Posture::Standing => "standing",
        Posture::Crouching => "crouching",
        Posture::Prone => "prone",
    };
    log.value(WHO, "posture", posture, 0.0);
    log.value(WHO, "grounded", p.grounded, 0.0);
    log.value(WHO, "flying", p.flying, 0.0);
    let floor = p.floor_pose.map(|f| match f {
        FloorPose::Sitting => "sitting",
        FloorPose::Lying => "lying",
    });
    log.value(WHO, "floor_pose", floor, 0.0);
    log.value(WHO, "seated", p.station.is_some_and(|s| s.seated), 0.0);
    log.value(WHO, "scale", p.scale, 0.01);
    log.value(WHO, "speed", length(p.velocity), 0.1);
}
