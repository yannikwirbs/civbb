//! A scenario's cameras (ADR 0317): what the file says of one, and where it stands in a frame.

use civbb_core::math::{Pose, add, cross, dot, length, normalize, rotate, scale, sub};
use civbb_format::hierarchy::HumanBone;
use civbb_format::math::{Quat, Vec3};
use civbb_protocol::thing::Part;
use serde::Deserialize;

use super::scenario::{finite, one_of, positive};
use crate::extract::Camera as Shown;
use crate::frame::Runtime;
use crate::gpu::NEAR;
use crate::island::Island;
use crate::package::Handle;
use crate::player::{Player, View};
use crate::view::{BACKGROUND, FOV_Y};

/// The most cameras.
pub(super) const CAMERAS: usize = 16;
/// The vertical field of view in degrees of a camera that follows.
const FRAMING_FOV: f32 = 30.0;
/// The nearest a camera that follows comes: a small avatar gets a narrower view instead.
const NEAREST: f32 = 0.2;
/// How far to the edges of the picture a camera that follows lets its part reach.
const FILL: f32 = 0.95;
/// How near to straight up or down a camera that follows looks, in degrees: `View::look_at` has +Y as up.
const STEEPEST: f32 = 5.0;

/// A camera a scenario names.
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    /// What its pictures are called after.
    pub name: String,
    /// Where it stands.
    pub place: Place,
}

/// Where a camera stands; `fov` is vertical, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// Still.
    Fixed {
        /// The eye.
        at: Vec3,
        /// The point looked at.
        to: Vec3,
        /// Field of view.
        fov: f32,
    },
    /// Follows a part of an avatar and fills the picture with it.
    Frame {
        /// Which part.
        part: Framed,
        /// The avatar, numbered from 1.
        of: u32,
        /// Degrees round to the avatar's left, from before it.
        yaw: f32,
        /// Degrees above it.
        up: f32,
        /// Holds this distance in metres.
        away: Option<f32>,
        /// Field of view.
        fov: f32,
    },
    /// The player's third person.
    Third {
        /// Field of view.
        fov: f32,
    },
}

/// What a camera that follows shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Framed {
    /// The eyes.
    Eyes,
    /// The head.
    Head,
    /// Both hands.
    Hands,
    /// The left one.
    LeftHand,
    /// The right one.
    RightHand,
    /// Both feet.
    Feet,
    /// All of these.
    Whole,
}

/// A camera as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawCamera {
    name: String,
    frame: Option<Framed>,
    of: Option<u32>,
    yaw: Option<f32>,
    up: Option<f32>,
    away: Option<f32>,
    at: Option<Vec3>,
    to: Option<Vec3>,
    view: Option<String>,
    fov: Option<f32>,
}

impl RawCamera {
    /// The camera, in a run of `avatars` avatars.
    pub(super) fn checked(self, avatars: usize) -> Result<Camera, String> {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if self.name.is_empty() || self.name.len() > 32 || !self.name.chars().all(plain) {
            return Err("a camera's name is 1 to 32 letters, digits or `_`".into());
        }
        let kinds = [self.frame.map(|_| 0), self.at.map(|_| 1), self.view.as_ref().map(|_| 2)];
        let kind = one_of(kinds, "`frame`, `at`, `view`")?;
        if kind != 0
            && [self.of.map(|_| 0.0), self.yaw, self.up, self.away]
                .iter()
                .any(Option::is_some)
        {
            return Err("`of`, `yaw`, `up` and `away` go with `frame`".into());
        }
        if kind != 1 && self.to.is_some() {
            return Err("`to` goes with `at`".into());
        }
        let fov = |default: f32| {
            let fov = self.fov.unwrap_or(default);
            let good = (5.0..=120.0).contains(&fov);
            good.then_some(fov).ok_or_else(|| "`fov` is 5 to 120".to_owned())
        };
        let place = if let Some(part) = self.frame {
            let of = self.of.ok_or("`frame` needs `of`")?;
            if of < 1 || of as usize > avatars {
                return Err(format!("there is no avatar {of}, only 1 to {avatars}"));
            }
            let (yaw, up) = (self.yaw.unwrap_or(0.0), self.up.unwrap_or(0.0));
            finite(&[yaw], "yaw")?;
            finite(&[up], "up")?;
            if up.abs() > 89.0 {
                return Err("`up` is -89 to 89".into());
            }
            if let Some(away) = self.away {
                positive(away, "away")?;
            }
            Place::Frame {
                part,
                of,
                yaw,
                up,
                away: self.away,
                fov: fov(FRAMING_FOV)?,
            }
        } else if let Some(at) = self.at {
            let to = self.to.ok_or("`at` needs `to`")?;
            finite(&at, "at")?;
            finite(&to, "to")?;
            if at[0] == to[0] && at[2] == to[2] {
                return Err("`to` is at `at` or straight above or below it".into());
            }
            Place::Fixed {
                at,
                to,
                fov: fov(FOV_Y.to_degrees())?,
            }
        } else {
            match self.view.as_deref() {
                Some("third") => Place::Third {
                    fov: fov(FOV_Y.to_degrees())?,
                },
                Some("first") => {
                    return Err("first person is only the run's own view: set `view = \"first\"` for the run".into());
                }
                _ => return Err("`view` of a camera is \"third\"".into()),
            }
        };
        Ok(Camera { name: self.name, place })
    }
}

impl Camera {
    /// Where it stands after `runtime`'s last step, for a picture of `aspect`, width over height.
    pub(super) fn camera(&self, runtime: &Runtime, aspect: f32) -> Result<Shown, String> {
        let shown = |eye, target, fov: f32| Shown {
            eye,
            target,
            fov_y: fov,
            clear: BACKGROUND,
            stage: None,
        };
        match self.place {
            Place::Fixed { at, to, fov } => Ok(shown(at, to, fov.to_radians())),
            Place::Third { fov } => {
                let mut player = *runtime.world.resource::<Player>();
                let place = player.island.and_then(|e| runtime.place_of(e));
                let place = place.ok_or("there is no player")?;
                let island = runtime.islands()[place];
                let avatar = runtime.package_at(place).and_then(|p| p.avatar.avatar());
                let viewpoint = avatar.map_or([0.0; 3], |a| a.viewpoint);
                player.view = View::Third;
                let eye = island.origin.point(viewpoint);
                let (eye, target) =
                    (player.camera(eye, viewpoint[1] * island.origin.scale)).ok_or("there is no third person")?;
                Ok(shown(eye, target, fov.to_radians()))
            }
            Place::Frame {
                part,
                of,
                yaw,
                up,
                away,
                fov,
            } => {
                let (balls, base) = balls(runtime, of, part)?;
                let way = way(base, yaw, up);
                let (eye, target, fov) = framed(&balls, way, away, fov.to_radians(), aspect);
                Ok(shown(eye, target, fov))
            }
        }
    }
}

/// A place and a radius that is to be in the picture.
type Ball = (Vec3, f32);

/// What `part` of avatar `of` takes up, and the rotation the camera's way is measured in.
fn balls(runtime: &Runtime, of: u32, part: Framed) -> Result<(Vec<Ball>, Quat), String> {
    let avatars = runtime.islands().into_iter().enumerate();
    let (place, island) = (avatars.filter(|(_, i)| i.id != u64::MAX))
        .nth((of as usize).saturating_sub(1))
        .ok_or_else(|| format!("there is no avatar {of}"))?;
    let package = runtime.package_at(place);
    let mut balls = Vec::new();
    let found = match part {
        Framed::Eyes => eyes(island, &mut balls),
        Framed::Head => head(island, &mut balls),
        Framed::Hands => hand(island, package, 0, &mut balls) | hand(island, package, 1, &mut balls),
        Framed::LeftHand => hand(island, package, 0, &mut balls),
        Framed::RightHand => hand(island, package, 1, &mut balls),
        Framed::Feet => feet(island, package, &mut balls),
        Framed::Whole => {
            head(island, &mut balls)
                | hand(island, package, 0, &mut balls)
                | hand(island, package, 1, &mut balls)
                | feet(island, package, &mut balls)
        }
    };
    if !found {
        return Err(format!("avatar {of} has no {part:?} to show").to_lowercase());
    }
    let base = match part {
        Framed::Eyes | Framed::Head => island.part(Part::Face).rot,
        _ => island.origin.rot,
    };
    Ok((balls, base))
}

/// The face's point moved `along` its own X.
fn beside(face: &Pose, along: f32) -> Vec3 {
    add(face.pos, rotate(face.rot, [along, 0.0, 0.0]))
}

fn eyes(island: &Island, balls: &mut Vec<Ball>) -> bool {
    let face = island.part(Part::Face);
    let w = face.scale;
    balls.extend([-0.4, 0.4].map(|x| (beside(&face, x * w), 0.12 * w)));
    island.head().is_some()
}

fn head(island: &Island, balls: &mut Vec<Ball>) -> bool {
    let Some(neck) = island.head() else {
        return false;
    };
    let face = island.part(Part::Face);
    let w = face.scale;
    let points = [
        neck,
        island.part(Part::Head).pos,
        beside(&face, -0.5 * w),
        beside(&face, 0.5 * w),
    ];
    balls.extend(points.map(|p| (p, 0.1 * w)));
    true
}

/// Hand 0 is the left one.
fn hand(island: &Island, package: Option<&Handle>, hand: usize, balls: &mut Vec<Ball>) -> bool {
    let (bone, part) = [
        (HumanBone::LeftHand, Part::LeftHand),
        (HumanBone::RightHand, Part::RightHand),
    ][hand];
    if node(package, bone).is_none() {
        return false;
    }
    let at = island.part(part);
    let tip = add(at.pos, rotate(at.rot, [0.0, 0.0, 2.0 * at.scale]));
    balls.extend([at.pos, tip].map(|p| (p, at.scale / 2.0)));
    true
}

fn feet(island: &Island, package: Option<&Handle>, balls: &mut Vec<Ball>) -> bool {
    let avatar = package.and_then(|p| p.avatar.avatar());
    let height = avatar.map_or(0.0, |a| a.viewpoint[1]) * island.origin.scale;
    let bones = [
        HumanBone::LeftFoot,
        HumanBone::RightFoot,
        HumanBone::LeftToes,
        HumanBone::RightToes,
    ];
    let before = balls.len();
    let nodes = bones.into_iter().filter_map(|b| node(package, b));
    balls.extend(nodes.map(|n| (island.place(n, [0.0; 3]), 0.05 * height)));
    balls.len() > before
}

fn node(package: Option<&Handle>, bone: HumanBone) -> Option<u32> {
    package?.avatar.avatar()?.humanoid.as_ref()?.node(bone)
}

/// The way from the part to the camera: `yaw` and `up` degrees in `base`, tilted off the vertical.
fn way(base: Quat, yaw: f32, up: f32) -> Vec3 {
    let ((sy, cy), (su, cu)) = (yaw.to_radians().sin_cos(), up.to_radians().sin_cos());
    let way = normalize(rotate(base, [sy * cu, su, cy * cu]));
    let (s, c) = STEEPEST.to_radians().sin_cos();
    if way[1].abs() <= c {
        return way;
    }
    // Someone lies down: towards the base's own +Y, else wherever a way has a side.
    let flat = |v: Vec3| [v[0], 0.0, v[2]];
    let top = flat(rotate(base, [0.0, 1.0, 0.0]));
    let towards = if length(top) > 0.5 { top } else { flat(way) };
    let towards = if length(towards) > 1e-6 {
        normalize(towards)
    } else {
        [0.0, 0.0, 1.0]
    };
    add(scale(towards, s), [0.0, c * way[1].signum(), 0.0])
}

/// The eye, target and field of view of a camera in `way` of the balls that has all of them in its picture.
fn framed(balls: &[Ball], way: Vec3, away: Option<f32>, mut fov: f32, aspect: f32) -> (Vec3, Vec3, f32) {
    let forward = scale(way, -1.0);
    let right = normalize(cross(forward, [0.0, 1.0, 0.0]));
    let up = cross(right, forward);
    let middle = balls.iter().fold([0.0; 3], |all, b| add(all, b.0));
    let middle = scale(middle, 1.0 / balls.len().max(1) as f32);
    // For a half field of view of tangent `t` along `axis`: the middle and the least distance from the plane of
    // `middle`, with perspective, so that the outermost ball on either side touches its edge.
    let side = |axis: Vec3, t: f32| {
        let (mut high, mut low) = (f32::MIN, f32::MAX);
        for &(p, radius) in balls {
            let p = sub(p, middle);
            // A ball touches an edge further out than its radius: by one over the cosine.
            let reach = radius * (1.0 + t * t).sqrt();
            let (x, z) = (dot(p, axis), dot(p, forward));
            high = high.max(x + reach - z * t);
            low = low.min(x - reach + z * t);
        }
        ((high + low) / 2.0, (high - low) / (2.0 * t))
    };
    let fit = |fov: f32| {
        // Fitted into a narrower view: a margin in the picture, however near a ball is.
        let t = (fov / 2.0).tan() * FILL;
        let (x, y) = (side(right, t * aspect), side(up, t));
        (x.0, y.0, x.1.max(y.1))
    };
    let (mut x, mut y, mut distance) = fit(fov);
    if away.is_none() && distance < NEAREST {
        for _ in 0..8 {
            fov = 2.0 * ((fov / 2.0).tan() * distance / NEAREST).atan();
            (x, y, distance) = fit(fov);
        }
        distance = NEAREST;
    }
    let distance = away.unwrap_or(distance.max(NEAR));
    let target = add(middle, add(scale(right, x), scale(up, y)));
    (sub(target, scale(forward, distance)), target, fov)
}

#[cfg(test)]
mod tests {
    use civbb_core::math::{from_to, mul};
    use civbb_render::View as Seen;

    use super::*;
    use crate::package::Package;

    /// One generated avatar with eyes at `origin`, stepped once.
    fn standing(origin: Pose) -> Runtime {
        let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
        civbb_corpus::eyes::add(&mut avatar, true);
        let mut runtime = Runtime::default();
        runtime.spawn_package(&Package::new(avatar, Vec::new()), 0, false, origin);
        runtime.step(1.0 / 30.0);
        runtime
    }

    fn follows(part: Framed, yaw: f32, up: f32, away: Option<f32>) -> Camera {
        Camera {
            name: "c".into(),
            place: Place::Frame {
                part,
                of: 1,
                yaw,
                up,
                away,
                fov: FRAMING_FOV,
            },
        }
    }

    /// Turned half round and a little about +Y, and away from the origin.
    fn turned(size: f32) -> Pose {
        Pose {
            pos: [3.0, 1.0, -7.0],
            rot: [0.0, (1.0f32).sin(), 0.0, (1.0f32).cos()],
            scale: size,
        }
    }

    const ALL: [Framed; 7] = [
        Framed::Eyes,
        Framed::Head,
        Framed::Hands,
        Framed::LeftHand,
        Framed::RightHand,
        Framed::Feet,
        Framed::Whole,
    ];

    /// The furthest of `balls` towards an edge of `camera`'s picture, 1 being on it.
    fn reach(camera: &Shown, balls: &[Ball], aspect: f32) -> f32 {
        let seen = Seen::look_at(camera.eye, camera.target, camera.fov_y, aspect, NEAR);
        let forward = normalize(sub(camera.target, camera.eye));
        let right = normalize(cross(forward, [0.0, 1.0, 0.0]));
        let up = cross(right, forward);
        let m = seen.view_proj;
        let ndc = |p: Vec3| {
            let clip: [f32; 4] = std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]);
            assert!(clip[3] > NEAR, "behind the near plane");
            (clip[0] / clip[3]).abs().max((clip[1] / clip[3]).abs())
        };
        let sides = [right, scale(right, -1.0), up, scale(up, -1.0)];
        (balls.iter())
            .flat_map(|&(p, r)| sides.map(|s| ndc(add(p, scale(s, r)))))
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_frame_holds_its_part() {
        for size in [0.1, 1.0, 3.0] {
            let runtime = standing(turned(size));
            for aspect in [16.0 / 9.0, 0.5] {
                for part in ALL {
                    for (yaw, up) in [(0.0, 0.0), (90.0, 10.0), (-135.0, -60.0), (20.0, 89.0)] {
                        let what = format!("{part:?} {size} {aspect} {yaw} {up}");
                        let camera = follows(part, yaw, up, None).camera(&runtime, aspect).expect(&what);
                        let (balls, _) = balls(&runtime, 1, part).expect(&what);
                        let reach = reach(&camera, &balls, aspect);
                        assert!((0.8..=1.0).contains(&reach), "{what}: {reach}");
                        assert!(length(sub(camera.eye, camera.target)) >= NEAREST - 1e-4, "{what}");
                    }
                }
            }
        }
        let runtime = standing(turned(1.0));
        let camera = follows(Framed::Whole, 30.0, 0.0, Some(4.0))
            .camera(&runtime, 1.0)
            .expect("a camera");
        assert!((length(sub(camera.eye, camera.target)) - 4.0).abs() < 1e-4);
    }

    #[test]
    fn a_camera_follows() {
        let ahead = |runtime: &Runtime, part| {
            let camera = follows(part, 0.0, 0.0, None).camera(runtime, 1.0).expect("a camera");
            (normalize(sub(camera.eye, camera.target)), camera)
        };
        let close = |a: Vec3, b: Vec3| assert!(length(sub(a, b)) < 0.05, "{a:?} {b:?}");
        let origin = turned(1.0);
        let mut runtime = standing(origin);
        let before = rotate(origin.rot, [0.0, 0.0, 1.0]);
        close(ahead(&runtime, Framed::Whole).0, before);
        close(ahead(&runtime, Framed::Eyes).0, before);
        // A turned head takes the eyes with it, the whole stays with the avatar.
        let neck = node(runtime.package_at(0), HumanBone::Head).expect("a head") as usize;
        let quarter = from_to([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let mut rest = runtime.package_at(0).expect("one").avatar.hierarchy.nodes[neck].rest;
        rest.rotation = mul(rest.rotation, quarter);
        runtime.island_mut(0).set_node(neck as u32, rest, true);
        runtime.step(1.0 / 30.0);
        close(ahead(&runtime, Framed::Whole).0, before);
        close(ahead(&runtime, Framed::Eyes).0, rotate(origin.rot, [1.0, 0.0, 0.0]));
        // On its back and on its face.
        for tip in [-1.0, 1.0] {
            let lying = Pose {
                rot: from_to([0.0, 1.0, 0.0], [0.0, 0.0, tip]),
                ..Pose::IDENTITY
            };
            let runtime = standing(lying);
            for part in [Framed::Eyes, Framed::Head, Framed::Whole] {
                let (way, camera) = ahead(&runtime, part);
                let seen = Seen::look_at(camera.eye, camera.target, camera.fov_y, 1.0, NEAR);
                let all = camera.eye.iter().chain(&camera.target).chain(&seen.view_proj);
                assert!(all.into_iter().all(|v| v.is_finite()), "{tip} {part:?}");
                if part != Framed::Whole {
                    assert!(way[1].abs() > 0.99, "{way:?}");
                }
            }
        }
    }
}
