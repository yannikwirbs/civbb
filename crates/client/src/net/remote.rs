//! Remote players (design doc §12 Join flow step 5, ADR 0141): an island per other player in the instance, showing
//! its avatar once the [`Library`] has the package (a placeholder until then), driven by its poses through the jitter
//! buffer (ADR 0148): IK targets, platform values and synced parameters; animator, IK and dynamics run locally.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy_ecs::prelude::*;
use bevy_tasks::Task;
use civbb_anim::eyes::Gaze;
use civbb_anim::ik::Goal;
use civbb_core::math::{Pose as Origin, length, scale};
use civbb_format::state::{Entry, EntryIndex, EntryKind, Platform as Value, Range, SyncMode};
use civbb_protocol::pose::{self, ANGULAR_STEP, GAZE_STEP, Platform, Pose, VELOCITY_STEP, rotation};
use civbb_protocol::{AvatarId, PlayerId};

use super::Network;
use crate::frame::{Runtime, Shows};
use crate::island::Island;
use crate::package::{self, Handle};
use crate::player::{EYE_MAX, EYE_MIN};
use crate::safety::Safety;

/// Island ids of remote players start here, past the viewer's grid of local copies.
const IDS: u64 = 1 << 32;

/// The player whose island has the id `island`; `None` for one that is no remote player's.
pub(crate) fn player_of(island: u64) -> Option<PlayerId> {
    (island >> 32 == IDS >> 32).then_some(PlayerId(island as u16))
}

/// How long a package nobody shows is kept, for whoever comes back or changes avatar and back ([`Library::keep`]).
const KEEP: Duration = Duration::from_secs(300);

/// Loads a package by content id, if this client can find it; the task's handle must carry that id.
pub type Loader = Box<dyn Fn(AvatarId) -> Option<Task<Result<Handle, String>>> + Send>;

/// The packages remote players can be shown with: those loaded here, those the loader finds (a local cache until
/// the CDN, M1.7), and the placeholder for the rest.
pub struct Library {
    /// How long a package is kept after nothing else held it any more: 5 minutes.
    pub keep: Duration,
    /// Each with the last time something else held it.
    known: HashMap<AvatarId, (Handle, Instant)>,
    loading: HashMap<AvatarId, Task<Result<Handle, String>>>,
    /// With why it is not here.
    missing: HashMap<AvatarId, String>,
    /// What the local player wishes to wear, whose reason is kept until [`Library::lost`] takes it.
    pub(crate) wished: Option<AvatarId>,
    load: Option<Loader>,
    placeholder: Handle,
    scratch: Scratch,
}

/// What [`sync`] gathers each frame, kept so that it allocates nothing.
#[derive(Default)]
struct Scratch {
    /// Who is to have an island, by number: which avatar it shows, where it starts, and the island there is with what it shows.
    players: Vec<(PlayerId, Option<AvatarId>, Origin, Option<Existing>)>,
    gone: Vec<Entity>,
    query: Option<QueryState<(Entity, &'static RemotePlayer)>>,
}

/// An island and the avatar that it shows.
type Existing = (Entity, Option<AvatarId>);

impl Library {
    /// A library showing `placeholder` for avatars it cannot find, finding others with `load`.
    pub fn new(placeholder: Handle, load: Option<Loader>) -> Self {
        Library {
            keep: KEEP,
            known: HashMap::new(),
            loading: HashMap::new(),
            missing: HashMap::new(),
            wished: None,
            load,
            placeholder,
            scratch: Scratch::default(),
        }
    }

    /// Makes a loaded package findable by its content id while its owner holds it; one without an id is ignored.
    pub fn add(&mut self, package: &Handle) {
        if let Some(id) = package.content {
            self.known.insert(id, (Handle::clone(package), Instant::now()));
        }
    }

    /// Takes in the loads that are done, wanted still or not, and frees the packages nothing else has held for
    /// [`Library::keep`].
    pub(crate) fn tidy(&mut self) {
        let now = Instant::now();
        for (id, task) in self.loading.extract_if(|_, task| task.is_finished()) {
            let why = match bevy_tasks::block_on(task) {
                Ok(p) if p.content == Some(id) => {
                    self.known.insert(id, (p, now));
                    continue;
                }
                Ok(_) => "the one found has another id".into(),
                Err(e) => e,
            };
            eprintln!("civbb-client: package {}: {why}", hex(id));
            self.missing.insert(id, why);
        }
        let keep = self.keep;
        let unused = self.known.extract_if(|_, (p, held)| {
            if Arc::strong_count(p) > 1 {
                *held = now;
            }
            now.duration_since(*held) > keep
        });
        unused.for_each(|(_, (p, _))| package::free(p));
    }

    /// Forgets which packages were not found, but for those `wanted`, once there are more than `most`: a node could name new ones
    /// for ever.
    pub(crate) fn forget(&mut self, most: usize, wanted: impl Fn(AvatarId) -> bool) {
        if self.missing.len() > most {
            let own = self.wished;
            self.missing.retain(|id, _| wanted(*id) || own == Some(*id));
        }
    }

    /// Why `id` was not found, if it was looked for and not; forgets that, so that the next [`Library::get`] looks again.
    pub(crate) fn lost(&mut self, id: AvatarId) -> Option<String> {
        self.missing.remove(&id)
    }

    /// Whether `id` is loading.
    pub(crate) fn loads(&self, id: AvatarId) -> bool {
        self.loading.contains_key(&id)
    }

    /// What is shown for packages that are not found.
    pub(crate) fn placeholder(&self) -> &Handle {
        &self.placeholder
    }

    /// The package with content id `id`, if it is here; else starts loading it once.
    pub(crate) fn get(&mut self, id: AvatarId) -> Option<Handle> {
        if let Some((p, _)) = self.known.get(&id) {
            return Some(Handle::clone(p));
        }
        if !self.loading.contains_key(&id) && !self.missing.contains_key(&id) {
            match self.load.as_ref().and_then(|load| load(id)) {
                Some(task) => {
                    self.loading.insert(id, task);
                }
                None => {
                    self.missing.insert(id, "it is not here".into());
                }
            }
        }
        None
    }
}

/// The content id as lowercase hex, as cache files are named.
pub fn hex(id: AvatarId) -> String {
    id.0.iter().map(|b| format!("{b:02x}")).collect()
}

/// Marks a remote player's island, and which avatar it shows (`None`: the placeholder).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemotePlayer {
    /// Whose island.
    pub player: PlayerId,
    /// The avatar shown.
    pub avatar: Option<AvatarId>,
}

/// Between frames: spawns an island for each player without one whose first pose is here (until then nobody knows where
/// it stands), swaps the island of a player whose avatar changed or arrived, and despawns those of players who left.
pub(crate) fn sync(runtime: &mut Runtime, library: &mut Library) {
    let Some(net) = runtime.world.get_resource::<Network>() else {
        return;
    };
    // Who is unseen has no island, so nothing of theirs loads; a hidden avatar is the placeholder's.
    let safety = runtime.world.get_resource::<Safety>();
    let mut scratch = std::mem::take(&mut library.scratch);
    let Scratch { players, gone, query } = &mut scratch;
    players.clear();
    let wanted = (net.players.iter())
        .filter(|&(&p, _)| !safety.is_some_and(|s| s.unseen(p)))
        .filter_map(|(&p, r)| {
            let avatar = r.avatar.filter(|_| !safety.is_some_and(|s| s.hides(r.who)));
            Some((p, avatar, origin(r.buffer.newest()?, 0.0), None))
        });
    players.extend(wanted);
    library.tidy();
    library.forget(players.len(), |id| players.iter().any(|(_, a, ..)| *a == Some(id)));
    let query = query.get_or_insert_with(|| runtime.world.query());
    for (e, r) in query.iter(&runtime.world) {
        match players.binary_search_by_key(&r.player, |(p, ..)| *p) {
            Ok(i) => players[i].3 = Some((e, r.avatar)),
            Err(_) => gone.push(e),
        }
    }
    for e in gone.drain(..) {
        runtime.despawn(e);
    }
    for (player, avatar, origin, existing) in players.drain(..) {
        let found = avatar.and_then(|a| library.get(a).map(|p| (a, p)));
        let shown = found.as_ref().map(|(a, _)| *a);
        if existing.is_some_and(|(_, a)| a == shown) {
            continue;
        }
        if let Some((e, _)) = existing {
            runtime.despawn(e);
        }
        let package = found.map_or_else(|| Handle::clone(&library.placeholder), |(_, p)| p);
        let id = IDS + u64::from(player.0);
        let e = runtime.spawn_package(&package, id, false, origin);
        (runtime.world.entity_mut(e)).insert(RemotePlayer { player, avatar: shown });
    }
    library.scratch = scratch;
}

/// The system of `NetworkApply` after the network's: drives every remote island from its player's jitter buffer at
/// the server time now. `pose` is reused so a frame allocates nothing.
pub(crate) fn remote_system(
    mut net: ResMut<Network>,
    mut islands: Query<(&mut Island, &Shows, &RemotePlayer)>,
    mut pose: Local<Pose>,
) {
    let now = net.server_time();
    for (mut island, shows, remote) in &mut islands {
        let Some(playback) = (net.players.get_mut(&remote.player)).and_then(|r| r.buffer.play(now)) else {
            continue;
        };
        playback.lerp(&mut pose);
        let own = shows.0.avatar.avatar().map_or(0.0, |a| a.viewpoint[1]);
        drive(&mut island, &pose, own, None);
        // The placeholder's parameters are not the player's avatar's.
        if remote.avatar.is_some()
            && let Some(c) = shows.0.model.controller()
        {
            let (a, b) = (&playback.a.params, &playback.b.params);
            blend(&c.state.entries, a, b, playback.t, |i, v| island.set_param(i, v));
        }
    }
}

/// The eye height a player of the wire's `p` is shown with, in metres: as far as an honest client scales an avatar whose own is
/// `own` metres, which it may also leave as it is.
fn eye_height(p: &Platform, own: f32) -> f32 {
    let eye = f32::from(p.eye_height) / 1000.0;
    if own > 0.0 && eye > 0.0 {
        eye.clamp(EYE_MIN.min(own), EYE_MAX.max(own))
    } else {
        eye
    }
}

/// How far from the island's origin a goal or bend point is followed, in the avatar's own eye heights: the origin goes with the
/// head, so an honest one is much nearer. The node, which doesn't know the avatar, lets 8 m pass (ADR 0265).
const REACH: f32 = 3.0;

/// `p` within `reach` of the origin, on its line there; without a `reach` (an avatar without eyes) as it is.
fn within(p: [f32; 3], reach: f32) -> [f32; 3] {
    let far = length(p);
    if reach > 0.0 && far > reach {
        scale(p, reach / far)
    } else {
        p
    }
}

/// The island origin of `pose` for an avatar whose own eye height is `own` metres (scale 1 without one).
fn origin(pose: &Pose, own: f32) -> Origin {
    let yaw = f32::from(pose.heading) / 65536.0 * TAU;
    let (s, c) = (yaw / 2.0).sin_cos();
    let eye = eye_height(&pose.platform, own);
    Origin {
        pos: pose.root_metres(),
        rot: [0.0, s, 0.0, c],
        scale: if own > 0.0 && eye > 0.0 { eye / own } else { 1.0 },
    }
}

/// Sets `island` to `pose`, the inverse of [`super::pose::of`] for an avatar whose own eye height is `own` metres:
/// origin, IK targets, tracked eyes, platform values and, given the state table `entries` of the player's avatar, its
/// synced parameters. Size and reach are held to what this avatar can have (ADR 0265).
pub fn drive(island: &mut Island, pose: &Pose, own: f32, entries: Option<&[Entry]>) {
    let reach = REACH * own;
    let goal = |g: Option<pose::Goal>| {
        g.map(|g| Goal {
            pos: within(g.pos.metres(), reach),
            rot: rotation::decode(g.rot),
        })
    };
    let point = |p: Option<pose::Point>| p.map(|p| within(p.metres(), reach));
    let fingers = |f: Option<[i8; pose::FINGERS]>| f.map(|f| f.map(|m| f32::from(m) / 127.0));
    let [head, left, right, hips, chest, left_foot, right_foot] = pose.goals;
    let t = &mut island.targets;
    (t.head, t.hands, t.hips, t.chest) = (goal(head), [goal(left), goal(right)], goal(hips), goal(chest));
    t.feet = [goal(left_foot), goal(right_foot)];
    t.elbows = [point(pose.bends[0]), point(pose.bends[1])];
    t.knees = [point(pose.bends[2]), point(pose.bends[3])];
    t.look = f32::from(pose.look) * PI / 32768.0;
    t.aside = f32::from(pose.aside) * PI / 32768.0;
    t.fingers = pose.fingers.map(fingers);
    if let Some(e) = pose.eyes {
        island.track_eyes(Gaze {
            look: e.look.map(|a| f32::from(a) * GAZE_STEP),
            closed: f32::from(e.closed) / 255.0,
        });
    }
    island.origin = origin(pose, own);
    for (name, v) in platform_values(&pose.platform, island.origin.scale, own) {
        island.set_platform(name, v);
    }
    if let Some(entries) = entries {
        unpack(entries, &pose.params, |i, v| island.set_param(i, v));
    }
}

/// The platform values of the wire's `p` for an avatar at `scale` with its own eye height `own` (ADR 0107's, as [`crate::player::Player`] gives
/// them).
fn platform_values(p: &Platform, scale: f32, own: f32) -> [(Value, f32); 22] {
    use Value::*;
    let flag = |bit: u8| f32::from(u8::from(p.flags & bit != 0));
    let unit = |v: u8| f32::from(v) / 255.0;
    let v = p.velocity.map(|v| f32::from(v) * VELOCITY_STEP);
    let eye = eye_height(p, own);
    [
        (VelocityX, v[0]),
        (VelocityY, v[1]),
        (VelocityZ, v[2]),
        (VelocityMagnitude, (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()),
        (AngularY, f32::from(p.angular_y) * ANGULAR_STEP),
        (Grounded, flag(Platform::GROUNDED)),
        (Upright, unit(p.upright)),
        (Afk, flag(Platform::AFK)),
        (TrackingType, f32::from(p.tracking)),
        (VrMode, flag(Platform::VR)),
        (GestureLeft, f32::from(p.gestures[0])),
        (GestureRight, f32::from(p.gestures[1])),
        (GestureLeftWeight, unit(p.gesture_weights[0])),
        (GestureRightWeight, unit(p.gesture_weights[1])),
        (InStation, flag(Platform::IN_STATION)),
        (Seated, flag(Platform::SEATED)),
        (Voice, unit(p.voice)),
        (MuteSelf, flag(Platform::MUTE_SELF)),
        (ScaleFactor, scale),
        (ScaleFactorInverse, 1.0 / scale),
        (EyeHeight, eye),
        (
            EyeHeightPercent,
            ((eye - EYE_MIN) / (EYE_MAX - EYE_MIN)).clamp(0.0, 1.0),
        ),
    ]
}

/// The inverse of [`super::pose::pack`]: each owner-synced entry of `entries` whose bits `bytes` hold, decoded
/// ([`Entry::decode`]) and handed to `set` with its index. Entries past the bytes are left alone.
pub fn unpack(entries: &[Entry], bytes: &[u8], mut set: impl FnMut(EntryIndex, f32)) {
    for (i, e, code) in codes(entries, bytes) {
        set(i, e.decode(code));
    }
}

/// [`unpack`] between the parameters `a` and `b` at `t` of a [`super::buffer::Playback`] (ADR 0148): floats blend,
/// bools, ints, triggers and floats of whole numbers (ADR 0193) step at `b`'s time; parameters are not extrapolated.
pub fn blend(entries: &[Entry], a: &[u8], b: &[u8], t: f32, mut set: impl FnMut(EntryIndex, f32)) {
    let t = t.clamp(0.0, 1.0);
    for ((i, e, x), (.., y)) in codes(entries, a).zip(codes(entries, b)) {
        let v = match (e.kind, e.range) {
            (EntryKind::Float, None | Some(Range::Float { .. })) => e.decode(x) + (e.decode(y) - e.decode(x)) * t,
            _ => e.decode(if t < 1.0 { x } else { y }),
        };
        set(i, v);
    }
}

/// Each owner-synced entry of `entries` whose bits `bytes` hold: its index, the entry and its code.
fn codes<'a>(entries: &'a [Entry], bytes: &'a [u8]) -> impl Iterator<Item = (EntryIndex, &'a Entry, u32)> + 'a {
    let mut bit = 0usize;
    let owned = entries.iter().enumerate().filter(|(_, e)| e.sync == SyncMode::Owner);
    owned.map_while(move |(i, e)| {
        let n = e.sync_bits() as usize;
        if bit + n > bytes.len() * 8 {
            return None;
        }
        let code = (0..n).fold(0u32, |code, k| {
            code | u32::from(bytes[(bit + k) / 8] >> ((bit + k) % 8) & 1) << k
        });
        bit += n;
        Some((i as EntryIndex, e, code))
    })
}
