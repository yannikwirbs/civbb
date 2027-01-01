//! The local player's pose for the wire (ADR 0139): the island's IK targets, root and heading, the player's platform
//! values and the avatar's synced parameters, quantised into a protocol [`Pose`].

use std::f32::consts::{PI, TAU};

use civbb_anim::eyes::Gaze;
use civbb_anim::ik::Goal;
use civbb_format::state::{Entry, Platform as Value, SyncMode};
use civbb_protocol::pose::{
    self, ANGULAR_STEP, Eyes, GAZE_STEP, MAX_PARAMS, Platform, Point, Pose, VELOCITY_STEP, quantise, rotation,
};

use crate::island::Island;
use crate::player::{Input, Player};

/// The pose of the player's `island`, with the platform values of `player` and `input` for an avatar whose own eye
/// height is `own` metres, and the user's `eyes` while they are tracked.
pub fn of(island: &Island, player: &Player, input: &Input, eyes: Option<Gaze>, own: f32) -> Pose {
    let t = &island.targets;
    let goal = |g: Option<Goal>| {
        g.map(|g| pose::Goal {
            pos: Point::from_metres(g.pos),
            rot: rotation::encode(g.rot),
        })
    };
    let point = |p: Option<[f32; 3]>| p.map(Point::from_metres);
    let fingers = |f: Option<[f32; pose::FINGERS]>| f.map(|f| f.map(|m| (m.clamp(-1.0, 1.0) * 127.0).round() as i8));
    let (params, table) = (
        island.params(),
        island.model().controller().map(|c| &c.state.entries[..]),
    );
    Pose {
        root: Pose::root_from_metres(island.origin.pos),
        heading: (player.yaw.rem_euclid(TAU) / TAU * 65536.0).round() as u32 as u16,
        goals: [
            goal(t.head),
            goal(t.hands[0]),
            goal(t.hands[1]),
            goal(t.hips),
            goal(t.chest),
            goal(t.feet[0]),
            goal(t.feet[1]),
        ],
        bends: [
            point(t.elbows[0]),
            point(t.elbows[1]),
            point(t.knees[0]),
            point(t.knees[1]),
        ],
        look: quantise(t.look, PI / 32768.0),
        aside: quantise(t.aside, PI / 32768.0),
        fingers: [fingers(t.fingers[0]), fingers(t.fingers[1])],
        eyes: eyes.map(|e| Eyes {
            look: e.look.map(|a| (a / GAZE_STEP).round().clamp(-127.0, 127.0) as i8),
            closed: unit(e.closed),
        }),
        platform: platform(&player.platform_values(input, own)),
        params: pack(table.unwrap_or(&[]), params),
    }
}

/// 0 to 1 in 255 steps.
fn unit(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The wire's platform values from the player's (ADR 0107); visemes stay 0, as every client finds
/// them in the voices it hears (ADR 0172).
fn platform(values: &[(Value, f32)]) -> Platform {
    let mut p = Platform::default();
    for &(name, v) in values {
        let flag = |bit: u8| if v != 0.0 { bit } else { 0 };
        match name {
            Value::GestureLeft => p.gestures[0] = v.clamp(0.0, 7.0) as u8,
            Value::GestureRight => p.gestures[1] = v.clamp(0.0, 7.0) as u8,
            Value::GestureLeftWeight => p.gesture_weights[0] = unit(v),
            Value::GestureRightWeight => p.gesture_weights[1] = unit(v),
            Value::VelocityX => p.velocity[0] = quantise(v, VELOCITY_STEP),
            Value::VelocityY => p.velocity[1] = quantise(v, VELOCITY_STEP),
            Value::VelocityZ => p.velocity[2] = quantise(v, VELOCITY_STEP),
            Value::AngularY => p.angular_y = quantise(v, ANGULAR_STEP),
            Value::Upright => p.upright = unit(v),
            Value::EyeHeight => p.eye_height = (v * 1000.0).round().clamp(0.0, 65535.0) as u16,
            Value::TrackingType => p.tracking = v.clamp(0.0, 255.0) as u8,
            Value::Grounded => p.flags |= flag(Platform::GROUNDED),
            Value::Seated => p.flags |= flag(Platform::SEATED),
            Value::Afk => p.flags |= flag(Platform::AFK),
            Value::VrMode => p.flags |= flag(Platform::VR),
            Value::InStation => p.flags |= flag(Platform::IN_STATION),
            Value::Voice => p.voice = unit(v),
            Value::MuteSelf => p.flags |= flag(Platform::MUTE_SELF),
            _ => {}
        }
    }
    p
}

/// The owner-synced entries' codes ([`Entry::encode`]) packed in table order, each in its [`Entry::sync_bits`], least
/// significant bit first; whatever is past [`MAX_PARAMS`] bytes is left out.
pub fn pack(entries: &[Entry], params: &[f32]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bit = 0usize;
    for (e, &v) in entries.iter().zip(params).filter(|(e, _)| e.sync == SyncMode::Owner) {
        let code = u64::from(e.encode(v));
        for k in 0..e.sync_bits() {
            if bit == MAX_PARAMS * 8 {
                return out;
            }
            if bit.is_multiple_of(8) {
                out.push(0);
            }
            if code >> k & 1 == 1 {
                out[bit / 8] |= 1 << (bit % 8);
            }
            bit += 1;
        }
    }
    out
}
