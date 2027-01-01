//! What of a world a script can be pressed (ADR 0293): what the player means by looking or pointing at it, the press
//! of it, and the ring around it.

use bevy_ecs::prelude::*;
use civbb_core::math::{add, length, rotate, scale, sub, transform_point};
use civbb_core::schedule::Dt;
use civbb_format::Document;
use civbb_format::math::Vec3;

use crate::aim::{Aim, Boxes, Kept, Kind};
use crate::controller::WorldMesh;
use crate::extract::Camera;
use crate::frame::Shows;
use crate::hands::Headset;
use crate::island::Island;
use crate::menu::{ExpressionMenu, Overlay};
use crate::pickups::Pickups;
use crate::player::{Input, Player, View};
use crate::scripts::Scripts;
use crate::toys::marks::{Mark, Says};
use crate::toys::reach::{GOT, sight};
use crate::voice;
use crate::vr::{Haptics, HeadsetPoses, from_play_space};

/// How far one presses from, in metres, for who is up to [`TALL`]; taller ones further by as much.
const REACH: f32 = 3.0;
const TALL: f32 = 1.6;
/// The trigger is pulled from here on, and let go below the second.
pub(crate) const PULL: [f32; 2] = [0.5, 0.3];

/// What would be pressed, and the triggers.
#[derive(Resource, Debug, Default)]
pub struct Press {
    /// The node each hand means; on the desktop the first is what the eyes mean.
    targets: [Option<u32>; 2],
    pulled: [bool; 2],
    kept: [Kept; 2],
}

impl Press {
    /// What each hand's trigger would press.
    pub(crate) fn targets(&self) -> [Option<u32>; 2] {
        self.targets
    }
}

/// The object meant by a ray that meets `node` first: it, or the nearest above it that can be pressed.
pub(crate) fn object(scripts: &Scripts, world: &Document, node: u32) -> Option<u32> {
    let mut at = Some(node);
    while let Some(n) = at {
        if scripts.pressable(n) {
            return Some(n);
        }
        at = world.hierarchy.nodes.get(n as usize)?.parent;
    }
    None
}

/// How far the player reaches, and what each hand points along: from where and the unit vector. On the desktop both
/// are the eyes' line, and in the orbit view, which is not the player's own, neither.
pub(crate) fn rays(
    player: &Player,
    camera: Option<&Camera>,
    poses: Option<&HeadsetPoses>,
    own: Option<&Shows>,
) -> (f32, [Option<(Vec3, Vec3)>; 2]) {
    let eyes = own.and_then(|s| s.0.avatar.avatar().map(|a| a.viewpoint[1]));
    let eyes = eyes.unwrap_or(TALL) * player.scale;
    let rays = match poses {
        Some(poses) => {
            let stage = camera.and_then(|c| c.stage);
            std::array::from_fn(|h| {
                let (stage, aim) = stage.zip(poses.0.aims[h])?;
                let aim = from_play_space(&stage, &aim);
                Some((aim.pos, rotate(aim.rot, [0.0, 0.0, -1.0])))
            })
        }
        None if player.view != View::Orbit => [Some((add(player.pos, [0.0, eyes, 0.0]), sight(player))); 2],
        None => [None; 2],
    };
    (REACH * (eyes / TALL).max(1.0), rays)
}

/// The system of `PosesIn` before the player's: E on the desktop and the triggers or pinches in a headset press what is meant.
pub(crate) fn press_system(
    mut press: ResMut<Press>,
    mut input: Option<ResMut<Input>>,
    mut scripts: ResMut<Scripts>,
    (world, boxes, dt): (Res<WorldMesh>, Res<Boxes>, Res<Dt>),
    (player, camera): (Option<Res<Player>>, Option<Res<Camera>>),
    (headset, mut haptics): (Headset, Option<ResMut<Haptics>>),
    (menu, islands): (Option<Res<ExpressionMenu>>, Query<(&Island, &Shows)>),
) {
    let shut = menu.is_some_and(|m| m.radial.is_open() || m.covered);
    let poses = headset.felt();
    // Followed while the menu is open too: a trigger held as it closes is no pull.
    let pulls: [bool; 2] = std::array::from_fn(|h| {
        let fingers = poses.as_ref().and_then(|p| p.0.fingers[h]);
        let was = press.pulled[h];
        let is = fingers.is_some_and(|f| f.trigger >= PULL[usize::from(was)]);
        press.pulled[h] = is;
        is && !was
    });
    press.targets = [None; 2];
    // Kept only by the hands that look for something in this frame.
    let mut kept = std::mem::take(&mut press.kept);
    let Some(player) = player else { return };
    let Ok((island, shows)) = islands.get(scripts.island()) else {
        return;
    };
    // An island stands nowhere before its first step.
    if shut || island.world().is_empty() {
        return;
    }
    let own = player.island.and_then(|e| islands.get(e).ok().map(|o| o.1));
    let (reach, rays) = rays(&player, camera.as_deref(), poses.as_ref(), own);
    let aim = Aim {
        world: &world,
        island,
        scripts: &scripts,
        document: &shows.0.avatar,
        boxes: &boxes,
        reach,
        dt: dt.0,
    };
    match &poses {
        // A hand that holds something presses nothing.
        Some(_) => {
            for h in 0..2 {
                if let Some(ray) = rays[h].filter(|_| scripts.holds(h).is_none()) {
                    press.targets[h] = aim.meant(ray, Kind::Press, &mut kept[h]).map(|m| m.0);
                    press.kept[h] = kept[h];
                }
            }
        }
        // In a seat E gets up.
        None if player.station.is_none() => {
            press.targets[0] = rays[0].and_then(|r| aim.met(r, Kind::Press)).map(|m| m.0)
        }
        None => {}
    }
    let Some(poses) = poses else {
        if let (Some(node), Some(input)) = (press.targets[0], &mut input)
            && input.interact
        {
            scripts.press(node);
            // Taken: no station is sat in.
            input.interact = false;
        }
        return;
    };
    for h in (0..2).filter(|&h| pulls[h] && poses.0.aims[h].is_some()) {
        if let Some(node) = press.targets[h] {
            scripts.press(node);
            if let Some(haptics) = &mut haptics {
                haptics.pulse(h, GOT);
            }
        }
    }
}

/// The boxes of one target's meshes, each in its node's space.
#[derive(Default)]
pub(crate) struct Ringed {
    of: Option<u32>,
    pub(crate) boxes: Vec<(u32, [Vec3; 2])>,
}

impl Ringed {
    /// Those of the meshes at or below `object`.
    pub(crate) fn take(&mut self, world: &Document, object: u32) {
        self.of = Some(object);
        self.boxes.clear();
        let nodes = &world.hierarchy.nodes;
        for mesh in world.meshes.iter().filter(|m| m.skin.is_none()) {
            let mut at = Some(mesh.node);
            while at.is_some_and(|n| n != object) {
                at = at.and_then(|n| nodes[n as usize].parent);
            }
            if at.is_some() {
                self.boxes.push((mesh.node, around(mesh.positions.iter().copied())));
            }
        }
    }

    /// The middle and the radius of what of it is shown.
    fn at(&self, island: &Island) -> Option<(Vec3, f32)> {
        let shown = self.boxes.iter().filter(|(node, _)| island.active()[*node as usize]);
        let corners = shown.flat_map(|&(node, [lo, hi])| {
            let place = island.matrix(node);
            (0..8).map(move |c| {
                let corner = std::array::from_fn(|k| if c >> k & 1 == 0 { lo[k] } else { hi[k] });
                transform_point(&place, corner)
            })
        });
        let [lo, hi] = around(corners);
        let middle = scale(add(lo, hi), 0.5);
        let radius = 0.5 * length(sub(hi, lo));
        radius.is_finite().then_some((middle, radius))
    }
}

/// The box around `points`; inside out without any.
pub(crate) fn around(points: impl Iterator<Item = Vec3>) -> [Vec3; 2] {
    let none = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];
    points.fold(none, |[lo, hi], p| {
        [
            std::array::from_fn(|k| lo[k].min(p[k])),
            std::array::from_fn(|k| hi[k].max(p[k])),
        ]
    })
}

/// The system of `Extract` that rings what would be pressed.
pub(crate) fn press_marks_system(
    (press, pickups): (Res<Press>, Res<Pickups>),
    scripts: Res<Scripts>,
    camera: Res<Camera>,
    headset: Option<Res<HeadsetPoses>>,
    islands: Query<(&Island, &Shows)>,
    overlay: Option<ResMut<Overlay>>,
    mut ringed: Local<[Ringed; 4]>,
) {
    let Some(mut overlay) = overlay else { return };
    overlay.presses.clear();
    let Ok((island, shows)) = islands.get(scripts.island()) else {
        return;
    };
    let (eye, [right, up, _]) = voice::head(&camera, headset.as_deref());
    let [[a, b], [c, d]] = [press.targets, pickups.targets()];
    let targets = [a, b, c, d];
    for (i, (target, ringed)) in targets.into_iter().zip(ringed.iter_mut()).enumerate() {
        // Both hands on one thing ring it once.
        let Some(target) = target.filter(|_| !targets[..i].contains(&target)) else {
            continue;
        };
        if ringed.of != Some(target) {
            ringed.take(&shows.0.avatar, target);
        }
        if let Some((middle, radius)) = ringed.at(island) {
            let mark = Mark::around(middle, radius, [eye, right, up], Says::Take);
            overlay.presses.push(mark);
        }
    }
}
