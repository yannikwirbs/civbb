//! Tracker input and calibration (design doc §7 and §17, ADRs 0113, 0144): device poses by role in tracking space,
//! and the per-user, per-avatar offsets that turn them into IK targets: fixed for the head and hands, calibrated by a
//! pose for body trackers.

use civbb_core::math::{
    Pose, add, conj, cross, dot, evenly_scaled, mul, qnormalize, rotate, scale, sub, unit, world_matrices, world_poses,
};
use civbb_format::Document;
use civbb_format::hierarchy::HumanBone;
use civbb_format::math::{Quat, Vec3};

use crate::body::basis;
use crate::ik::{Goal, Targets};

/// What a tracked device is worn on; pairs are left, right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The headset, at the eyes.
    Head,
    /// Left controller.
    LeftHand,
    /// Right controller.
    RightHand,
    /// Waist tracker.
    Hips,
    /// Chest tracker.
    Chest,
    /// Left foot tracker.
    LeftFoot,
    /// Right foot tracker.
    RightFoot,
    /// Left elbow tracker.
    LeftElbow,
    /// Right elbow tracker.
    RightElbow,
    /// Left knee tracker.
    LeftKnee,
    /// Right knee tracker.
    RightKnee,
}

/// The number of [`Role`]s.
pub const ROLES: usize = 11;

impl Role {
    /// Every role, in [`Devices`] order.
    pub const ALL: [Role; ROLES] = [
        Role::Head,
        Role::LeftHand,
        Role::RightHand,
        Role::Hips,
        Role::Chest,
        Role::LeftFoot,
        Role::RightFoot,
        Role::LeftElbow,
        Role::RightElbow,
        Role::LeftKnee,
        Role::RightKnee,
    ];

    /// The bone a role places, first mapped wins: the chest is the IK solver's (upper chest, else chest), elbows and
    /// knees their limb's middle bone.
    fn bones(self) -> &'static [HumanBone] {
        use HumanBone as H;
        match self {
            Role::Head => &[H::Head],
            Role::LeftHand => &[H::LeftHand],
            Role::RightHand => &[H::RightHand],
            Role::Hips => &[H::Hips],
            Role::Chest => &[H::UpperChest, H::Chest],
            Role::LeftFoot => &[H::LeftFoot],
            Role::RightFoot => &[H::RightFoot],
            Role::LeftElbow => &[H::LeftLowerArm],
            Role::RightElbow => &[H::RightLowerArm],
            Role::LeftKnee => &[H::LeftLowerLeg],
            Role::RightKnee => &[H::RightLowerLeg],
        }
    }
}

/// One frame's device poses by role (index `Role as usize`; `None` for a role not tracked), in tracking space: the
/// user's metres, floor at y 0, mapped by the source so that the avatar's origin and forward (+Z) are its own.
pub type Devices = [Option<Goal>; ROLES];

/// Every node of the avatar in its rest pose, in avatar space, positions where they are drawn (ADR 0189).
pub(crate) fn rest_world(avatar: &Document) -> Vec<Pose> {
    let nodes = &avatar.hierarchy.nodes;
    let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
    let locals: Vec<_> = nodes.iter().map(|n| n.rest).collect();
    let mut world = world_poses(&parents, Pose::IDENTITY, &locals);
    if !evenly_scaled(&locals) {
        for (p, m) in (world.iter_mut()).zip(world_matrices(&parents, Pose::IDENTITY, &locals)) {
            p.pos = [m[12], m[13], m[14]];
        }
    }
    world
}

/// Each role's bone in the avatar's rest pose, in avatar space: the pose the body trackers' calibration step asks the
/// user to match (a T-pose for most avatars). `None` without a humanoid.
pub fn rest(avatar: &Document) -> Option<Devices> {
    let humanoid = avatar.avatar()?.humanoid.as_ref()?;
    let world = rest_world(avatar);
    Some(Role::ALL.map(|role| {
        let node = role.bones().iter().find_map(|&b| humanoid.node(b))?;
        let p = world[node as usize];
        Some(Goal { pos: p.pos, rot: p.rot })
    }))
}

/// The headset's rotation with the head looking along the avatar's forward: OpenXR's views look along -Z, the avatar
/// along +Z (ADR 0124).
pub const AHEAD: Quat = [0.0, 1.0, 0.0, 0.0];

/// The roles the head and hands' fixed offsets cover; the others are body trackers, calibrated by [`Calibration::wear`].
const FIXED: usize = 3;

/// One user's offsets for one avatar: where each tracked bone sits on its device (ADR 0144). The head and hands are
/// fixed by convention, from the avatar alone; body trackers are worn anywhere and calibrated by a pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    /// Each role's bone in its device's frame, in avatar metres; `None` for a role that sets nothing.
    pub offsets: Devices,
}

impl Calibration {
    /// The head and hands' offsets, no pose needed: the head's bone on a headset at the avatar's viewpoint, forward
    /// too (ADR 0323), looking [`AHEAD`]; each hand's bone on its wrist,
    /// a device in OpenXR's hand joint axes (-Z from the wrist towards the fingers, +Y out of the back of the hand),
    /// the hand's own axes taken from the rest skeleton ([`hand_axes`]). No offsets without a humanoid.
    pub fn new(avatar: &Document) -> Self {
        let mut offsets = [None; ROLES];
        let Some(a) = avatar.avatar() else {
            return Self { offsets };
        };
        let Some(humanoid) = &a.humanoid else {
            return Self { offsets };
        };
        let world = rest_world(avatar);
        let bone = |b: HumanBone| humanoid.node(b).map(|n| world[n as usize]);
        if let Some(head) = bone(HumanBone::Head) {
            offsets[Role::Head as usize] = Some(Goal {
                pos: rotate(conj(AHEAD), sub(head.pos, a.viewpoint)),
                rot: qnormalize(mul(conj(AHEAD), head.rot)),
            });
        }
        for (right, role) in [(false, Role::LeftHand), (true, Role::RightHand)] {
            let hand = role.bones()[0];
            offsets[role as usize] = bone(hand).zip(hand_axes(&bone, right)).map(|(hand, axes)| Goal {
                pos: [0.0; 3],
                rot: qnormalize(mul(conj(axes), hand.rot)),
            });
        }
        Self { offsets }
    }

    /// How far the head's bone by the headset `head`, scaled by `ratio`, is over ground from where it rests over the
    /// avatar's origin, in avatar metres: what room scale moves the body by (ADR 0323), so that turning the head about
    /// the neck moves none. `None` without a head offset.
    pub fn astray(&self, avatar: &Document, head: &Goal, ratio: f32) -> Option<Vec3> {
        let (offset, a) = (self.offsets[Role::Head as usize]?, avatar.avatar()?);
        let bone = add(scale(head.pos, ratio), rotate(head.rot, offset.pos));
        let rest = add(a.viewpoint, rotate(AHEAD, offset.pos));
        let [x, _, z] = sub(bone, rest);
        Some([x, 0.0, z])
    }

    /// The body trackers' calibration step (ADR 0128): `devices` are worn by a user standing in the avatar's [`rest`]
    /// pose; each tracker role's offset is its bone's rest placement in the frame of its device scaled by `ratio`
    /// (avatar metres per tracking metre). A tracker role not worn now loses its offset; head and hands keep theirs.
    pub fn wear(&mut self, avatar: &Document, devices: &Devices, ratio: f32) {
        let Some(rest) = rest(avatar) else { return };
        for ((offset, device), bone) in self.offsets.iter_mut().zip(devices).zip(rest).skip(FIXED) {
            *offset = device.zip(bone).map(|(d, bone)| Goal {
                pos: rotate(conj(d.rot), sub(bone.pos, scale(d.pos, ratio))),
                rot: qnormalize(mul(conj(d.rot), bone.rot)),
            });
        }
    }

    /// The IK targets for this frame's `devices`: each role with an offset and a device scaled by `ratio` and carried
    /// with its offset; elbows and knees give the bend points. A role without either sets nothing. Allocates nothing.
    pub fn targets(&self, devices: &Devices, ratio: f32) -> Targets {
        let goal = |role: Role| {
            let (d, o) = (devices[role as usize]?, self.offsets[role as usize]?);
            Some(Goal {
                pos: add(scale(d.pos, ratio), rotate(d.rot, o.pos)),
                rot: qnormalize(mul(d.rot, o.rot)),
            })
        };
        let point = |role| goal(role).map(|g| g.pos);
        use Role as R;
        Targets {
            head: goal(R::Head),
            hands: [goal(R::LeftHand), goal(R::RightHand)],
            hips: goal(R::Hips),
            chest: goal(R::Chest),
            feet: [goal(R::LeftFoot), goal(R::RightFoot)],
            elbows: [point(R::LeftElbow), point(R::RightElbow)],
            knees: [point(R::LeftKnee), point(R::RightKnee)],
            look: 0.0,
            fingers: [None; 2],
        }
    }

    /// The devices whose [`Self::targets`] at `ratio` are `bones` (avatar space), for the roles with an offset: how a
    /// user `1 / ratio` times the avatar's size wears them in that pose.
    pub fn wearing(&self, bones: &Devices, ratio: f32) -> Devices {
        let mut out = [None; ROLES];
        for ((device, bone), offset) in out.iter_mut().zip(bones).zip(&self.offsets) {
            *device = bone.zip(*offset).map(|(b, o)| {
                let rot = qnormalize(mul(b.rot, conj(o.rot)));
                Goal {
                    pos: scale(sub(b.pos, rotate(rot, o.pos)), 1.0 / ratio),
                    rot,
                }
            });
        }
        out
    }
}

/// A hand's axes at rest in OpenXR's hand joint convention, in avatar space: -Z from the wrist towards the fingers
/// (to the middle finger's first joint, else along the lower arm), +Y out of the back of the hand (across the index
/// and little fingers' first joints, else up, as palms face down in a T-pose). `None` without the hand's bones.
fn hand_axes(bone: &impl Fn(HumanBone) -> Option<Pose>, right: bool) -> Option<Quat> {
    use HumanBone as H;
    let [lower, hand, middle, index, little] = if right {
        [
            H::RightLowerArm,
            H::RightHand,
            H::RightMiddleProximal,
            H::RightIndexProximal,
            H::RightLittleProximal,
        ]
    } else {
        [
            H::LeftLowerArm,
            H::LeftHand,
            H::LeftMiddleProximal,
            H::LeftIndexProximal,
            H::LeftLittleProximal,
        ]
    };
    let wrist = bone(hand)?.pos;
    let along = match bone(middle) {
        Some(m) => sub(m.pos, wrist),
        None => sub(wrist, bone(lower)?.pos),
    };
    let fingers = unit(along)?;
    let back = match (bone(index), bone(little)) {
        (Some(i), Some(l)) if right => cross(fingers, sub(i.pos, l.pos)),
        (Some(i), Some(l)) => cross(sub(i.pos, l.pos), fingers),
        _ => [0.0, 1.0, 0.0],
    };
    let y = unit(sub(back, scale(fingers, dot(back, fingers))))?;
    let z = scale(fingers, -1.0);
    Some(basis(cross(y, z), y, z))
}
