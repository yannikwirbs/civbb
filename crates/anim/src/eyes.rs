//! Automatic blinking and eye look from an avatar's [`Face`](civbb_format::face::Face) (design doc §7, ADR 0168): when
//! the lids close, whose head the eyes turn to, and both written over an animated pose.

use civbb_core::math::{Pose, conj, dot, length, mul, qnormalize, rotate, scale, sub, world_poses};
use civbb_format::Document;
use civbb_format::face::{EyeDriver, EyeLook, RangeMap, ShapeBind};
use civbb_format::hierarchy::{HumanBone, NodeIndex};
use civbb_format::math::{Quat, Transform, Vec3};

use crate::action::Rng;
use crate::controller::{Controller, Instance};

/// Seconds from one blink to the next, least and most.
pub const PAUSE: [f32; 2] = [2.0, 6.0];
/// Seconds the lids take to close, stay closed and open again.
pub const BLINK: [f32; 3] = [0.07, 0.04, 0.14];
/// Seconds between two choices of whom to look at, least and most.
pub const PICK: [f32; 2] = [0.5, 1.5];
/// Heads up to this many metres away are looked at.
pub const REACH: f32 = 4.0;
/// Heads up to this many degrees off the head's own direction are looked at.
pub const CONE: f32 = 40.0;
/// A head being looked at is let go this much further out than [`REACH`] and [`CONE`], so that nobody flickers.
const KEEP: f32 = 1.2;
/// How fast the eyes reach where they look: the rest of the way shrinks by e this many times a second.
const SPEED: f32 = 25.0;
/// Seconds after the last tracked frame before the automatic eyes return: a real blink hides the eyes for a moment.
pub const HOLD: f32 = 1.0;
/// An animation this far from rest has the shape (weight) or the eye bone (degrees) to itself; before, it fades in.
const ANIMATED: [f32; 2] = [0.1, 5.0];

/// What tracking says of the user's own eyes (ADR 0177).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gaze {
    /// Degrees to the left and up from the head's own direction.
    pub look: [f32; 2],
    /// How far the lids are closed, 0 to 1; 0 where only the gaze is tracked.
    pub closed: f32,
}

/// Where an avatar's eyes are and look, from its head bone.
#[derive(Clone, Debug)]
pub struct Head {
    node: NodeIndex,
    /// The viewpoint in the head bone's space.
    eyes: Vec3,
    /// The head bone's rest rotation in avatar space.
    rest: Quat,
}

impl Head {
    /// The head of a validated avatar; `None` without a humanoid one.
    pub fn new(avatar: &Document) -> Option<Self> {
        let a = avatar.avatar()?;
        let node = a.humanoid.as_ref()?.node(HumanBone::Head)?;
        let head = rest_world(avatar)[node as usize];
        let eyes = scale(
            rotate(conj(head.rot), sub(a.viewpoint, head.pos)),
            1.0 / head.scale.max(f32::EPSILON),
        );
        Some(Self {
            node,
            eyes,
            rest: head.rot,
        })
    }

    /// The point between the eyes, with the avatar's axes (+Z ahead, +X to its left) turned as the head is; `None`
    /// before there are world placements.
    pub fn place(&self, world: &[Pose]) -> Option<Pose> {
        let head = world.get(self.node as usize)?;
        Some(Pose {
            pos: head.point(self.eyes),
            rot: mul(head.rot, conj(self.rest)),
            scale: head.scale,
        })
    }
}

fn rest_world(avatar: &Document) -> Vec<Pose> {
    let nodes = &avatar.hierarchy.nodes;
    let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
    let locals: Vec<_> = nodes.iter().map(|n| n.rest).collect();
    world_poses(&parents, Pose::IDENTITY, &locals)
}

/// The distance from `at` to `point` if it is within `reach` metres and `cone` degrees of its forward direction.
fn sees(at: &Pose, point: Vec3, reach: f32, cone: f32) -> Option<f32> {
    let to = sub(point, at.pos);
    let far = length(to);
    let ahead = dot(to, rotate(at.rot, [0.0, 0.0, 1.0]));
    (far <= reach && ahead >= far * cone.to_radians().cos()).then_some(far)
}

/// The degrees to the left and up from `at`'s forward direction to `point`.
fn angles(at: &Pose, point: Vec3) -> [f32; 2] {
    let [x, y, z] = rotate(conj(at.rot), sub(point, at.pos));
    [x.atan2(z).to_degrees(), y.atan2(x.hypot(z)).to_degrees()]
}

/// An eye bone.
#[derive(Clone, Debug)]
struct Bone {
    node: NodeIndex,
    /// Its parent's rest rotation in avatar space.
    parent: Quat,
    /// Its local rotation with nothing animated.
    still: Quat,
}

/// What an avatar's face setup moves by itself, compiled once.
#[derive(Clone, Debug)]
pub struct Eyes {
    blink: Vec<ShapeBind>,
    look: Option<EyeLook>,
    /// Left and right.
    bones: [Option<Bone>; 2],
}

impl Eyes {
    /// A validated avatar's, with its compiled animator; `None` if its face has neither blink binds nor an eye look.
    pub fn new(avatar: &Document, controller: Option<&Controller>) -> Option<Self> {
        let face = avatar.avatar()?.face.as_ref()?;
        if face.blink.is_empty() && face.eyes.is_none() {
            return None;
        }
        let mut bones = [None, None];
        if let Some(EyeDriver::Bones { left, right }) = face.eyes.as_ref().map(|e| &e.driver) {
            let nodes = &avatar.hierarchy.nodes;
            let world = rest_world(avatar);
            // An animator's defaults: a humanoid's muscles at 0 can hold the eyes a little off their rest transform.
            let mut still: Vec<Transform> = nodes.iter().map(|n| n.rest).collect();
            if let Some(c) = controller {
                Instance::new(c, true).write_nodes(c, &mut still, &mut vec![true; nodes.len()]);
            }
            bones = [left, right].map(|n| {
                n.map(|n| Bone {
                    node: n,
                    parent: (nodes[n as usize].parent).map_or(Pose::IDENTITY.rot, |p| world[p as usize].rot),
                    still: still[n as usize].rotation,
                })
            });
        }
        Some(Self {
            blink: face.blink.clone(),
            look: face.eyes.clone(),
            bones,
        })
    }
}

/// One avatar's running eyes. Nothing moves until [`State::advance`] is called.
#[derive(Clone, Debug)]
pub struct State {
    rng: Rng,
    /// Seconds since the current blink began; negative until it does.
    clock: f32,
    /// Degrees to the left and up the eyes are turned.
    look: [f32; 2],
    /// Whose head the eyes follow.
    target: Option<u64>,
    /// Seconds until the next choice of whom to follow.
    pick: f32,
    /// The user's own eyes and the seconds they still count as tracked.
    tracked: Option<(Gaze, f32)>,
}

impl State {
    /// Open eyes looking ahead; avatars with different `seed`s blink at different times.
    pub fn new(seed: u64) -> Self {
        // Never 0, which the generator would stay at.
        let mut rng = Rng(seed.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        Self {
            clock: -PAUSE[1] * rng.unit(),
            rng,
            look: [0.0; 2],
            target: None,
            pick: 0.0,
            tracked: None,
        }
    }

    /// Says that the user's own eyes are tracked in this frame: the avatar's follow `gaze` and do nothing by themselves,
    /// for [`HOLD`] seconds.
    pub fn track(&mut self, gaze: Gaze) {
        self.tracked = Some((gaze, HOLD));
    }

    /// The user's own eyes if they are, or just were, tracked, and `dt` seconds less of them.
    fn tracked(&mut self, dt: f32) -> Option<Gaze> {
        let (gaze, left) = self.tracked?;
        self.tracked = (left > dt).then_some((gaze, left - dt));
        Some(gaze)
    }

    /// Lets `dt` seconds pass with the eyes in other hands: they go on from open and ahead, the next blink a pause away.
    pub fn rest(&mut self, dt: f32) {
        self.tracked(dt);
        (self.clock, self.look, self.target) = (self.clock.min(-PAUSE[0]), [0.0; 2], None);
    }

    /// Lets `dt` seconds pass for avatar `me` with its `head` and last world placements: blinks when it is time and
    /// turns the eyes to the nearest of `heads` (avatar and point between its eyes, sorted by avatar) in view, else
    /// ahead. Tracked eyes turn where the user looks.
    pub fn advance(
        &mut self,
        dt: f32,
        eyes: &Eyes,
        (me, head, world): (u64, Option<&Head>, &[Pose]),
        heads: &[(u64, Vec3)],
    ) {
        let step = 1.0 - (-SPEED * dt).exp();
        let turn = |look: &mut [f32; 2], goal: [f32; 2]| {
            for (a, g) in look.iter_mut().zip(goal) {
                *a += (g - *a) * step;
            }
        };
        if let Some(gaze) = self.tracked(dt) {
            (self.clock, self.target) = (self.clock.min(-PAUSE[0]), None);
            turn(&mut self.look, gaze.look);
            return;
        }
        self.clock += dt;
        if self.clock >= BLINK.iter().sum() {
            self.clock = -self.between(PAUSE);
        }
        let Some(at) = eyes.look.as_ref().and(head).and_then(|h| h.place(world)) else {
            return;
        };
        self.pick -= dt;
        if self.pick <= 0.0 {
            self.pick = self.between(PICK);
            self.target = (heads.iter().filter(|(id, _)| *id != me))
                .filter_map(|&(id, p)| Some((id, sees(&at, p, REACH, CONE)?)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| id);
        }
        let point = (self.target)
            .and_then(|id| heads.binary_search_by_key(&id, |h| h.0).ok())
            .map(|i| heads[i].1)
            .filter(|&p| sees(&at, p, REACH * KEEP, CONE * KEEP).is_some());
        let goal = point.map_or([0.0; 2], |p| angles(&at, p));
        turn(&mut self.look, goal);
    }

    fn between(&mut self, [least, most]: [f32; 2]) -> f32 {
        least + self.rng.unit() * (most - least)
    }

    /// How far the lids are closed, 0 to 1.
    pub fn closed(&self) -> f32 {
        if let Some((gaze, _)) = self.tracked {
            return gaze.closed;
        }
        let [close, hold, open] = BLINK;
        let opening = (self.clock - close - hold) / open;
        (self.clock / close).min(1.0 - opening).clamp(0.0, 1.0)
    }

    /// Degrees to the left and up the eyes look from straight ahead.
    pub fn look(&self) -> [f32; 2] {
        self.look
    }

    /// Turns the eye bones among `locals`, the animated local transforms; a bone the animation turned stays with it.
    pub fn turn(&self, eyes: &Eyes, locals: &mut [Transform]) {
        let (Some(look), true) = (&eyes.look, self.look != [0.0; 2]) else {
            return;
        };
        let [yaw, pitch] = self.look;
        let up = degrees(pitch, look.vertical_up, look.vertical_down);
        // Looking left turns the left eye away from the nose and the right eye towards it.
        let left = [
            degrees(yaw, look.horizontal_outer, look.horizontal_inner),
            degrees(yaw, look.horizontal_inner, look.horizontal_outer),
        ];
        for (bone, left) in eyes.bones.iter().zip(left) {
            let Some(b) = bone else { continue };
            let rotation = &mut locals[b.node as usize].rotation;
            let between = mul(conj(b.still), *rotation);
            let sine = length([between[0], between[1], between[2]]);
            let animated = 2.0 * sine.atan2(between[3].abs()).to_degrees();
            let free = 1.0 - (animated / ANIMATED[1]).min(1.0);
            let half = |degrees: f32| (degrees * free / 2.0).to_radians().sin_cos();
            let ((sy, cy), (sx, cx)) = (half(left), half(-up));
            let turn = mul([0.0, sy, 0.0, cy], [sx, 0.0, 0.0, cx]);
            *rotation = qnormalize(mul(mul(conj(b.parent), mul(turn, b.parent)), *rotation));
        }
    }

    /// Moves the lid and look shapes in `weights`, the animated weights by mesh and shape; one the animation took away
    /// from its value in `rest` stays with it.
    pub fn shapes(&self, eyes: &Eyes, rest: &[Vec<f32>], weights: &mut [Vec<f32>]) {
        let mut drive = |binds: &[ShapeBind], amount: f32| {
            if amount == 0.0 {
                return;
            }
            for b in binds {
                let (m, s) = (b.mesh as usize, b.shape as usize);
                let w = &mut weights[m][s];
                *w += (b.weight - *w) * amount * free(*w, rest[m][s]);
            }
        };
        drive(&eyes.blink, self.closed());
        let Some(look) = &eyes.look else { return };
        if let EyeDriver::Shapes { up, down, left, right } = &look.driver {
            let [yaw, pitch] = self.look;
            // The shapes move both eyes at once: VRM 1.0 takes the outer map for either side.
            drive(
                if yaw > 0.0 { left } else { right },
                map(look.horizontal_outer, yaw.abs()).clamp(0.0, 1.0),
            );
            let (binds, range) = if pitch > 0.0 {
                (up, look.vertical_up)
            } else {
                (down, look.vertical_down)
            };
            drive(binds, map(range, pitch.abs()).clamp(0.0, 1.0));
        }
    }
}

/// How much of a shape at `weight` is left to what moves by itself: all while the animation holds it at `rest`.
pub(crate) fn free(weight: f32, rest: f32) -> f32 {
    1.0 - ((weight - rest).abs() / ANIMATED[0]).min(1.0)
}

/// `angle` degrees through its direction's range map, signed.
fn degrees(angle: f32, positive: RangeMap, negative: RangeMap) -> f32 {
    if angle > 0.0 {
        map(positive, angle)
    } else {
        -map(negative, -angle)
    }
}

/// `angle`, 0 or more, through a range map; one without a range gives 0.
fn map(range: RangeMap, angle: f32) -> f32 {
    if range.input_max > 0.0 {
        range.output_scale * (angle / range.input_max).min(1.0)
    } else {
        0.0
    }
}
