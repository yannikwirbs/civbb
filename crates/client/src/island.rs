//! One avatar island: its compiled systems and running state, stepped animator, constraints, IK, dynamics (ADR 0020).

use std::sync::{Arc, OnceLock};

use civbb_anim::action::{PoseSources, coerce, held, part_index};
use civbb_anim::defaults::{self, Sitting};
use civbb_anim::eyes::{self, Eyes, Gaze};
use civbb_anim::ik::{Goal, Solver, Targets};
use civbb_anim::material;
use civbb_anim::mouth;
use civbb_anim::tracking::{Calibration, Role};
use civbb_anim::{Constraints, Controller, Instance, Slot, Target, on};
use civbb_audio::clip::Clip;
use civbb_audio::lips::Mouth;
use civbb_core::math::{
    Pose, add, conj, evenly_scaled, length, mul, qnormalize, rotate, sub, transform_point, world_matrices_into,
    world_poses_into,
};
use civbb_core::{Counters, System};
use civbb_dynamics::Drawn;
use civbb_dynamics::contact::{Participant, Receiver};
use civbb_dynamics::{ContactRig, ContactState, Near, Reach, State};
use civbb_format::Document;
use civbb_format::animator::AudioProperty;
use civbb_format::animator::{PosePart, PoseSource};
use civbb_format::audio::{AudioClipIndex, AudioSource, AudioSourceIndex};
use civbb_format::dynamics::Touch;
use civbb_format::hierarchy::{HumanBone, NodeIndex};
use civbb_format::material::{Material, MaterialField};
use civbb_format::math::{Mat4, Quat, Transform, Vec3};
use civbb_format::mesh::MeshIndex;
use civbb_format::state::{EntryIndex, EntryKind, Platform};
use civbb_protocol::thing::Part;

use crate::sounds::sources::{Emitter, Playing, Sources};

mod postures;
mod scripted;
mod seen;

pub use postures::Leans;
pub(crate) use scripted::{Change, within};

/// The number of the first of an author's global colliders among what pushes others' chains: beyond any hand's.
const FIRST_SHARED: u32 = 64;

/// An avatar's systems compiled once, shared by every island showing that avatar.
#[derive(Clone)]
pub struct Model {
    controller: Option<Controller>,
    /// What fits it to a seat; `None` for avatars that are not humanoids.
    sitting: Option<Sitting>,
    constraints: Constraints,
    /// Full-body IK; `None` for avatars that are not full humanoids.
    ik: Option<Solver>,
    chains: civbb_dynamics::Rig,
    contacts: ContactRig,
    parents: Vec<Option<NodeIndex>>,
    rest: Vec<Transform>,
    active: Vec<bool>,
    /// Per mesh, its node and whether it starts hidden.
    meshes: Vec<(NodeIndex, bool)>,
    /// The meshes clips show and hide, each with its animator slot.
    switched: Vec<(MeshIndex, Slot)>,
    /// Audio source properties some clip animates.
    driven: Vec<(AudioSourceIndex, AudioProperty, Slot)>,
    /// Per mesh, each blendshape's default weight (0 to 1).
    shapes: Vec<Vec<f32>>,
    /// Per contact receiver, the state entry its value goes to; `None` without one or without an animator.
    receivers: Vec<Option<Written>>,
    /// Chains that write state entries, each with its entry per output (grabbed, posed, angle, stretch, squish).
    chain_outputs: Vec<(usize, [Option<Written>; 5])>,
    /// Renderers with animated material properties, by mesh index.
    renderers: Vec<AnimatedRenderer>,
    /// Per mesh, the animator slot of each submesh whose material it swaps; empty for most meshes.
    swaps: Vec<Vec<(u8, Slot)>>,
    /// The materials scripts can set values of (ADR 0311), ascending; empty but for a world with such scripts.
    painted: Vec<u32>,
    /// The humanoid head and, per node, whether it is the head or below it; `None` without a head.
    head: Option<(NodeIndex, Vec<bool>)>,
    /// Each hand's wrist, left and right.
    wrists: [Wrist; 2],
    /// Where things are worn, by [`Part::ALL`].
    parts: [crate::body::Fixed; 6],
    /// The player's hand receivers (ADR 0136), left and right; `None` without both humanoid hands.
    hands: Option<[Receiver; 2]>,
    /// Automatic blinking and eye look (ADR 0168); `None` for a face set up for neither.
    eyes: Option<Eyes>,
    /// Where the eyes are; `None` without a humanoid head.
    eye_point: Option<eyes::Head>,
    /// The entry that says the user's own eyes are tracked, if the avatar has it.
    eye_tracking: Option<EntryIndex>,
    /// The visemes' blendshapes (ADR 0172); `None` for a face without any.
    mouth: Option<mouth::Mouth>,
    /// The entries that say the user's own mouth is tracked, those the avatar has.
    mouth_tracking: Vec<EntryIndex>,
    audio: Vec<AudioSource>,
    /// The avatar's clips; empty until [`Model::with_clips`].
    clips: Vec<Arc<Clip>>,
    viewpoint: Vec3,
    /// Measured when first asked for ([`Model::leans`]).
    leans: OnceLock<Leans>,
}

/// Where a wrist is (the frame of ADR 0144), which things are held by (ADR 0217).
#[derive(Clone, Copy, Debug)]
enum Wrist {
    /// At this bone, whose axes this rotation turns into the wrist's.
    Bone(NodeIndex, Quat),
    /// Without a hand: at this place in avatar space, as if holding something up with the thumb on top.
    Beside(Vec3),
}

impl Wrist {
    /// The left and right ones of `avatar`.
    fn of(avatar: &Document) -> [Wrist; 2] {
        let offsets = Calibration::new(avatar).offsets;
        let humanoid = avatar.avatar().and_then(|a| a.humanoid.as_ref());
        let eyes = avatar.avatar().map_or(0.0, |a| a.viewpoint[1]);
        let hands = [
            (Role::LeftHand, HumanBone::LeftHand, 1.0),
            (Role::RightHand, HumanBone::RightHand, -1.0),
        ];
        hands.map(|(role, bone, side)| {
            let hand = offsets[role as usize].zip(humanoid.and_then(|h| h.node(bone)));
            hand.map_or(
                Wrist::Beside([side * 0.2 * eyes, 0.65 * eyes, 0.2 * eyes]),
                |(offset, node)| Wrist::Bone(node, conj(offset.rot)),
            )
        })
    }
}

/// A state entry a system writes, with the type it holds to coerce the value to.
type Written = (EntryIndex, EntryKind);

/// A renderer whose material properties the animator drives: each island shows its own copy of its materials
/// (ADR 0025).
#[derive(Clone, Debug)]
struct AnimatedRenderer {
    mesh: MeshIndex,
    /// The avatar materials its submeshes use, each once, in submesh order.
    materials: Vec<Material>,
    /// Their avatar material indices.
    indices: Vec<u32>,
    /// Each bound field component: field, component, sRGB-encoded, slot.
    slots: Vec<(MaterialField, u8, bool, Slot)>,
}

impl Model {
    /// What fits the avatar to a seat (ADR 0271).
    pub fn sitting(&self) -> Option<Sitting> {
        self.sitting
    }

    /// Compiles a validated avatar.
    pub fn new(avatar: &Document) -> Self {
        let controller = Controller::new(avatar);
        let contacts = ContactRig::new(avatar);
        let receivers = contacts
            .receivers
            .iter()
            .map(|r| {
                let (c, p) = (controller.as_ref()?, r.parameter?);
                Some((p, held(&c.state.entries[p as usize])))
            })
            .collect();
        let chain_outputs = (avatar.dynamics.chains.iter().enumerate())
            .filter_map(|(i, ch)| {
                let c = controller.as_ref()?;
                let outputs = ch
                    .outputs
                    .entries()
                    .map(|e| e.map(|e| (e, held(&c.state.entries[e as usize]))));
                outputs.iter().any(Option::is_some).then_some((i, outputs))
            })
            .collect();
        let mut renderers: Vec<AnimatedRenderer> = Vec::new();
        for (slot, t) in controller
            .iter()
            .flat_map(|c| c.bound.bindings.targets.iter().enumerate())
        {
            let Target::Material(mesh, field, component, srgb) = *t else {
                continue;
            };
            let i = match renderers.iter().position(|r| r.mesh == mesh) {
                Some(i) => i,
                None => {
                    let mut indices: Vec<u32> = Vec::new();
                    for s in &avatar.meshes[mesh as usize].submeshes {
                        if !indices.contains(&s.material) {
                            indices.push(s.material);
                        }
                    }
                    renderers.push(AnimatedRenderer {
                        mesh,
                        materials: indices.iter().map(|&m| avatar.materials[m as usize].clone()).collect(),
                        indices,
                        slots: Vec::new(),
                    });
                    renderers.len() - 1
                }
            };
            renderers[i].slots.push((field, component, srgb, slot as Slot));
        }
        renderers.sort_by_key(|r| r.mesh);
        let mut swaps = vec![Vec::new(); avatar.meshes.len()];
        let mut switched = Vec::new();
        let mut driven = Vec::new();
        for (slot, t) in controller
            .iter()
            .flat_map(|c| c.bound.bindings.targets.iter().enumerate())
        {
            match *t {
                Target::MaterialSlot(mesh, submesh) => swaps[mesh as usize].push((submesh, slot as Slot)),
                Target::RendererEnabled(mesh) => switched.push((mesh, slot as Slot)),
                Target::Audio(source, property) => driven.push((source, property, slot as Slot)),
                _ => {}
            }
        }
        let nodes = &avatar.hierarchy.nodes;
        let head = (avatar.avatar())
            .and_then(|a| a.humanoid.as_ref()?.node(HumanBone::Head))
            .map(|h| {
                // Parents come before their children.
                let mut under = vec![false; nodes.len()];
                for (i, n) in nodes.iter().enumerate() {
                    under[i] = i == h as usize || n.parent.is_some_and(|p| under[p as usize]);
                }
                (h, under)
            });
        let [eyes, lips, all] = crate::face::ACTIVE;
        let tracking = |name| crate::face::find(&controller.as_ref()?.state, name);
        let (eye_tracking, mouth_tracking) = (tracking(eyes), [lips, all].into_iter().filter_map(tracking).collect());
        Self {
            eyes: Eyes::new(avatar, controller.as_ref()),
            eye_point: eyes::Head::new(avatar),
            eye_tracking,
            mouth: mouth::Mouth::new(avatar),
            mouth_tracking,
            controller,
            sitting: defaults::sitting(avatar),
            constraints: Constraints::new(avatar),
            ik: Solver::new(avatar),
            chains: civbb_dynamics::Rig::new(avatar),
            contacts,
            parents: nodes.iter().map(|n| n.parent).collect(),
            rest: nodes.iter().map(|n| n.rest).collect(),
            active: nodes.iter().map(|n| n.active).collect(),
            meshes: avatar.meshes.iter().map(|m| (m.node, m.hidden)).collect(),
            switched,
            driven,
            shapes: avatar
                .meshes
                .iter()
                .map(|m| m.blend_shapes.iter().map(|s| s.default_weight).collect())
                .collect(),
            receivers,
            chain_outputs,
            renderers,
            swaps,
            painted: scripted::painted_of(avatar),
            head,
            wrists: Wrist::of(avatar),
            parts: crate::body::parts(avatar),
            hands: crate::touch::receivers(avatar),
            audio: avatar.audio.sources.clone(),
            clips: Vec::new(),
            viewpoint: avatar.avatar().map_or([0.0; 3], |a| a.viewpoint),
            leans: OnceLock::new(),
        }
    }

    /// With the avatar's `clips`, in the document's order; without them its audio sources are silent.
    pub fn with_clips(mut self, clips: Vec<Arc<Clip>>) -> Self {
        self.clips = clips;
        self
    }

    /// The avatar's audio clips.
    pub fn clips(&self) -> &[Arc<Clip>] {
        &self.clips
    }

    /// Renderers whose material properties are animated, in mesh order, each with the avatar materials its
    /// submeshes use: every island needs its own record of each (ADR 0025). [`Island::materials`] lists them in
    /// this order.
    pub fn animated_materials(&self) -> impl Iterator<Item = (MeshIndex, &[u32])> {
        self.renderers.iter().map(|r| (r.mesh, r.indices.as_slice()))
    }

    /// The materials scripts can set values of: every island has its own record of each.
    pub(crate) fn painted(&self) -> &[u32] {
        &self.painted
    }

    /// The compiled animator, if the avatar has one.
    pub fn controller(&self) -> Option<&Controller> {
        self.controller.as_ref()
    }
}

/// One avatar in the scene: a [`Model`] and the state of every system running it.
#[derive(bevy_ecs::component::Component)]
pub struct Island {
    /// Stable avatar id, the same every frame.
    pub id: u64,
    /// This client owns the avatar.
    pub local: bool,
    /// Where the avatar's root parent is in the world.
    pub origin: Pose,
    /// `origin` as of the last step: what `world` stands on.
    pub(crate) stepped: Pose,
    /// Drawn for its own first-person view: the head and everything below it shrink to the head (ADR 0106).
    pub hide_head: bool,
    /// The last `InStation` set, whether the avatar reads it or not: whose seat is taken (ADR 0271).
    in_station: bool,
    /// Not drawn in that view at all, only in a mirror: something worn on such a head (ADR 0225).
    pub hide_all: bool,
    /// How much of it is left out of every view, from 0 (none) to 1 (all): it is too close to the player (ADR 0248).
    pub faded: f32,
    /// IK targets in avatar space for the next step (ADR 0111); the default leaves the animated pose.
    pub targets: Targets,
    model: Arc<Model>,
    animator: Option<Instance>,
    chains: State,
    contacts: ContactState,
    /// The model's contacts and the player's hand receivers after them, once [`Island::feel_hands`] added them.
    felt: Option<ContactRig>,
    /// The automatic eyes, still until [`Island::advance_eyes`] is called.
    eyes: eyes::State,
    /// Shut until [`Island::speak`] is called.
    mouth: mouth::State,
    locals: Vec<Transform>,
    /// Each node's own active flag, before its ancestors are taken into account.
    own_active: Vec<bool>,
    /// The rest pose and switches this island has in place of the model's, once a script changed one (ADR 0281).
    changed: Option<(Vec<Transform>, Vec<bool>)>,
    /// What its renderers show in place of the model's, once a script changed one (ADR 0296).
    scripted: Option<Box<scripted::Scripted>>,
    active: Vec<bool>,
    /// Per mesh, whether it is drawn.
    drawn: Vec<bool>,
    pub(crate) world: Vec<Pose>,
    /// Each node's world matrix while any node scales its axes differently, else empty: `world` says it all (ADR 0189).
    matrices: Vec<Mat4>,
    /// The constraint pass's world placements, kept between frames.
    constraint_scratch: civbb_anim::constraint::Scratch,
    /// What the audio sources are doing (ADR 0169).
    sounds: Sources,
}

impl Island {
    /// A fresh island for `model`, at rest until the first [`Island::step`].
    pub fn new(model: Arc<Model>, id: u64, local: bool, origin: Pose) -> Self {
        let n = model.rest.len();
        Self {
            id,
            local,
            origin,
            stepped: origin,
            hide_head: false,
            in_station: false,
            hide_all: false,
            faded: 0.0,
            targets: Targets::default(),
            animator: model.controller.as_ref().map(|c| Instance::new(c, local)),
            chains: State::new(&model.chains),
            contacts: ContactState::new(&model.contacts),
            felt: None,
            eyes: eyes::State::new(id),
            mouth: mouth::State::default(),
            locals: model.rest.clone(),
            own_active: model.active.clone(),
            changed: None,
            scripted: None,
            active: vec![false; n],
            drawn: vec![false; model.meshes.len()],
            world: Vec::with_capacity(n),
            matrices: Vec::new(),
            constraint_scratch: Default::default(),
            sounds: Sources::new(&model.audio),
            model,
        }
    }

    /// The compiled avatar.
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// Sets a platform value for the next step, if the animator has its entry.
    pub fn set_platform(&mut self, platform: Platform, value: f32) {
        if platform == Platform::InStation {
            self.in_station = value != 0.0;
        }
        if let (Some(c), Some(i)) = (&self.model.controller, &mut self.animator) {
            i.set_platform(c, platform, value);
        }
    }

    /// The player of this island is in a station.
    pub fn in_station(&self) -> bool {
        self.in_station
    }

    /// The animator's parameter values by entry; empty without an animator.
    pub fn params(&self) -> &[f32] {
        self.animator.as_ref().map_or(&[], |a| &a.params)
    }

    /// Sets a parameter for the next step, converted to its entry's type; ignored without an animator or entry.
    pub fn set_param(&mut self, entry: EntryIndex, value: f32) {
        if let (Some(c), Some(i)) = (&self.model.controller, &mut self.animator)
            && let (Some(e), Some(p)) = (c.state.entries.get(entry as usize), i.params.get_mut(entry as usize))
        {
            *p = coerce(held(e), value);
        }
    }

    /// The running animator, to set parameters between frames.
    pub fn animator_mut(&mut self) -> Option<&mut Instance> {
        self.animator.as_mut()
    }

    /// Every node's local transform after the last step.
    pub fn locals(&self) -> &[Transform] {
        &self.locals
    }

    /// Every node's world placement after the last step; its scale is the X axis' ([`Island::matrix`] has them all).
    pub fn world(&self) -> &[Pose] {
        &self.world
    }

    /// Puts `node` at `local` and switches it, in this island alone, from the next step until set again. A node the
    /// model does not have is ignored.
    pub(crate) fn set_node(&mut self, node: NodeIndex, local: Transform, active: bool) {
        let node = node as usize;
        if node >= self.model.rest.len() {
            return;
        }
        let (rest, on) = (self.changed).get_or_insert_with(|| (self.model.rest.clone(), self.model.active.clone()));
        rest[node] = local;
        on[node] = active;
    }

    /// Where `node` is drawn after the last step: its world matrix, with the scale of every axis.
    pub fn matrix(&self, node: NodeIndex) -> Mat4 {
        let node = node as usize;
        (self.matrices.get(node).copied()).unwrap_or_else(|| self.world[node].matrix())
    }

    /// The point `p` of `node`'s space in the world after the last step, as [`Island::matrix`] moves it.
    pub fn place(&self, node: NodeIndex, p: Vec3) -> Vec3 {
        let node = node as usize;
        (self.matrices.get(node)).map_or_else(|| self.world[node].point(p), |m| transform_point(m, p))
    }

    /// Where the humanoid head is in the world after the last step; `None` without one or before the first step.
    pub fn head(&self) -> Option<Vec3> {
        let (head, _) = self.model.head.as_ref()?;
        self.world.get(*head as usize).map(|p| p.pos)
    }

    /// Where the wrist of a hand (0 left, 1 right) is in the world after the last step: the origin at the hand bone, -Z from there to
    /// the fingers and +Y out of the back of the hand (ADR 0144), in metres whatever the avatar's size.
    pub fn wrist(&self, hand: usize) -> Pose {
        let (pos, rot) = match self.model.wrists[hand] {
            Wrist::Bone(node, turn) => {
                let bone = self.world.get(node as usize).unwrap_or(&self.origin);
                (bone.pos, mul(bone.rot, turn))
            }
            Wrist::Beside(at) => {
                // The fingers forward, the back of the hand outwards.
                let half = std::f32::consts::FRAC_1_SQRT_2;
                let turn = if hand == 0 {
                    [half, half, 0.0, 0.0]
                } else {
                    [half, -half, 0.0, 0.0]
                };
                (self.origin.point(at), mul(self.origin.rot, turn))
            }
        };
        Pose {
            pos,
            rot: qnormalize(rot),
            scale: 1.0,
        }
    }

    /// Where a part of the body is in the world after the last step: its point, its axes, and its width in metres as the scale
    /// ([`civbb_format::item::Part`], ADR 0225).
    pub fn part(&self, part: Part) -> Pose {
        let (node, at) = self.model.parts[part as usize];
        let bone = node.and_then(|n| self.world.get(n as usize)).unwrap_or(&self.origin);
        let (pos, rot) = match part {
            Part::LeftHand | Part::RightHand => {
                let wrist = self.wrist(usize::from(part == Part::RightHand));
                // Its -Z, to the fingers, is the part's front.
                (wrist.pos, mul(wrist.rot, [0.0, 1.0, 0.0, 0.0]))
            }
            _ => {
                let drawn = node.filter(|&n| self.world.len() > n as usize);
                let pos = drawn.map_or_else(|| bone.point(at.pos), |n| self.place(n, at.pos));
                (pos, mul(bone.rot, at.rot))
            }
        };
        Pose {
            pos,
            rot: qnormalize(rot),
            scale: bone.scale.abs() * at.scale,
        }
    }

    /// Moves a hand there for the next steps, `wrist` as [`Island::wrist`] has it but in avatar space, its elbow bent towards `elbow`.
    pub(crate) fn reach(&mut self, hand: usize, wrist: &Pose, elbow: Vec3) {
        if let Wrist::Bone(_, turn) = self.model.wrists[hand] {
            self.targets.hands[hand] = Some(Goal {
                pos: wrist.pos,
                rot: qnormalize(mul(wrist.rot, conj(turn))),
            });
            self.targets.elbows[hand] = Some(elbow);
        }
    }

    /// Tells the sounds where `listener` is after the last step, `dt` seconds after the last time (ADR 0195).
    pub(crate) fn listen(&mut self, listener: Vec3, dt: f32) {
        let sources = &self.model.audio;
        let distances = (sources.iter()).map(|s| length(sub(self.world[s.node as usize].pos, listener)));
        self.sounds.listen(sources, distances, dt);
    }

    /// The sounds playing after the last step, and where each is.
    pub(crate) fn sounds(&self) -> impl Iterator<Item = (Playing<'_>, Vec3)> {
        (self.sounds.playing(&self.model.audio, &self.model.clips)).map(|p| {
            let pos = match p.emitter {
                Emitter::Node(node) => self.world[node as usize].pos,
                Emitter::Point(pos) => pos,
            };
            (p, pos)
        })
    }

    /// A script's change to a source, applied in the next step after the animator's (#351).
    pub(crate) fn sound_event(&mut self, event: civbb_anim::action::AudioEvent) {
        self.sounds.queue(event);
    }

    /// `clip` once beside what `source` plays, if it is on after the next step (#351).
    pub(crate) fn one_shot(&mut self, source: AudioSourceIndex, clip: AudioClipIndex, volume: f32) {
        self.sounds.one_shot(source, clip, volume);
    }

    /// `clip` once from a point in the world (#351).
    pub(crate) fn play_at(&mut self, clip: AudioClipIndex, at: Vec3, volume: f32) {
        self.sounds.play_at(clip, at, volume);
    }

    /// The first audio source on `node`.
    pub(crate) fn audio_source(&self, node: NodeIndex) -> Option<AudioSourceIndex> {
        let at = self.model.audio.iter().position(|s| s.node == node)?;
        Some(at as AudioSourceIndex)
    }

    /// When the head is hidden ([`Island::hide_head`]), per node whether it shrinks, and the head's world placement.
    pub fn hidden(&self) -> Option<(&[bool], Pose)> {
        let (head, under) = self.model.head.as_ref().filter(|_| self.hide_head)?;
        Some((under, *self.world.get(*head as usize)?))
    }

    /// Whether each node is active after the last step, its ancestors included.
    pub fn active(&self) -> &[bool] {
        &self.active
    }

    /// Whether each mesh is drawn after the last step: its node is active and its renderer on.
    pub fn drawn(&self) -> &[bool] {
        &self.drawn
    }

    /// Writes each mesh's blendshape weights (0 to 1) after the last step into `out`: the animator's value where a
    /// clip binds the shape, its default weight elsewhere; then the automatic eyes' shapes and the visemes'.
    pub fn shape_weights(&self, out: &mut Vec<Vec<f32>>) {
        out.clone_from(&self.model.shapes);
        if let (Some(c), Some(a)) = (&self.model.controller, &self.animator) {
            for (t, &v) in c.bound.bindings.targets.iter().zip(a.pose()) {
                if let Target::BlendShape(m, s) = *t {
                    out[m as usize][s as usize] = v;
                }
            }
        }
        if let Some(e) = self.free_eyes() {
            self.eyes.shapes(e, &self.model.shapes, out);
        }
        if let Some(m) = self.free_mouth() {
            self.mouth.shapes(m, &self.model.shapes, out);
        }
        self.scripted_weights(out);
    }

    /// Moves the mouth as in `mouth` from the next step on: the platform values the animator reads and the visemes'
    /// shapes (ADR 0172).
    pub fn speak(&mut self, mouth: Mouth) {
        self.set_platform(Platform::Viseme, f32::from(mouth.viseme as u8));
        self.set_platform(Platform::Voice, mouth.level);
        self.mouth.say(mouth.viseme, mouth.level);
    }

    /// The visemes' shapes, unless the avatar says that its user's mouth is tracked or its animator took it over.
    fn free_mouth(&self) -> Option<&mouth::Mouth> {
        let taken = self.animator.as_ref().is_some_and(|a| {
            let tracked = (self.model.mouth_tracking.iter()).any(|&e| a.params[e as usize] != 0.0);
            tracked || a.pose_sources[part_index(PosePart::Mouth)] == PoseSource::Animation
        });
        self.model.mouth.as_ref().filter(|_| !taken)
    }

    /// Says that the user's own eyes are tracked in this frame: the avatar's follow them instead of moving by themselves
    /// (ADR 0177).
    pub fn track_eyes(&mut self, gaze: Gaze) {
        self.eyes.track(gaze);
    }

    /// The point between the avatar's eyes in the world after the last step; `None` without a humanoid head.
    pub fn eye_point(&self) -> Option<Vec3> {
        Some(self.model.eye_point.as_ref()?.place(&self.world)?.pos)
    }

    /// Lets `dt` seconds pass for the automatic eyes, which the next [`Island::step`] turns: `heads` are the avatars
    /// to look at by id, sorted, each with its [`Island::eye_point`].
    pub fn advance_eyes(&mut self, dt: f32, heads: &[(u64, Vec3)]) {
        let Self {
            id,
            model,
            animator,
            eyes,
            world,
            ..
        } = self;
        match free_eyes(model, animator.as_ref()) {
            Some(e) => eyes.advance(dt, e, (*id, model.eye_point.as_ref(), world), heads),
            None => eyes.rest(dt),
        }
    }

    /// The avatar's eyes, unless it shows its user's tracked ones itself or its animator took them over.
    fn free_eyes(&self) -> Option<&Eyes> {
        free_eyes(&self.model, self.animator.as_ref())
    }

    /// Writes the materials of every animated renderer after the last step into `out`, flattened in
    /// [`Model::animated_materials`] order: the avatar's material with the animator's values set on every material
    /// of the renderer that has the field (ADR 0025). Reusing `out` across frames avoids reallocating.
    pub fn materials(&self, out: &mut Vec<Material>) {
        let m = &self.model;
        let n: usize = m.renderers.iter().map(|r| r.materials.len()).sum();
        if out.len() != n {
            out.clear();
            out.extend(m.renderers.iter().flat_map(|r| r.materials.iter().cloned()));
        }
        let Some(a) = &self.animator else { return };
        let pose = a.pose();
        let mut out = out.iter_mut();
        for r in &m.renderers {
            for mat in out.by_ref().take(r.materials.len()) {
                for &(field, component, srgb, slot) in &r.slots {
                    let v = pose[slot as usize];
                    let v = if srgb && component < 3 {
                        material::to_linear(v)
                    } else {
                        v
                    };
                    material::set(mat, field, component, v);
                }
            }
        }
    }

    /// The material index each submesh of `mesh` draws with after the last step, into `out`, when the animator
    /// swaps any of its material slots or a script has changed them; `out` is left empty otherwise. A blend of indices rounds to the nearest.
    pub fn submesh_materials(&self, avatar: &Document, mesh: MeshIndex, out: &mut Vec<u32>) {
        out.clear();
        if self.scripted_materials(avatar, mesh as usize, out) {
            return;
        }
        let swaps = &self.model.swaps[mesh as usize];
        let Some(a) = self.animator.as_ref().filter(|_| !swaps.is_empty()) else {
            return;
        };
        out.extend(avatar.meshes[mesh as usize].submeshes.iter().map(|s| s.material));
        let pose = a.pose();
        for &(submesh, slot) in swaps {
            out[submesh as usize] = pose[slot as usize].round() as u32;
        }
    }

    /// Each contact receiver's value from the last contact pass; the hand receivers' last, once felt.
    pub fn contact_values(&self) -> &[f32] {
        self.contacts.values()
    }

    /// Adds the player's hand receivers (ADR 0136) to this island's contacts from the next pass on, starting its
    /// contact state afresh; false for an avatar without both humanoid hands.
    pub fn feel_hands(&mut self) -> bool {
        let Some(hands) = &self.model.hands else {
            return false;
        };
        if self.felt.is_none() {
            let mut rig = self.model.contacts.clone();
            rig.receivers.extend(hands.iter().cloned());
            self.contacts = ContactState::new(&rig);
            self.felt = Some(rig);
        }
        true
    }

    /// Whether another avatar touched each hand (left, right) in the last contact pass; `None` before
    /// [`Island::feel_hands`].
    pub fn hands_touched(&self) -> Option<[bool; 2]> {
        self.felt.as_ref()?;
        let [.., l, r] = self.contacts.values() else {
            return None;
        };
        Some([*l > 0.0, *r > 0.0])
    }

    /// Each hand that pushes others' chains, after a step, with its number (ADR 0256): the avatar's global colliders,
    /// and for a humanoid without any a capsule along each palm; then the author's global colliders for others (ADR 0264).
    pub(crate) fn hands(&self, mut hand: impl FnMut(u32, Reach)) {
        if self.world.is_empty() {
            return;
        }
        let global = &self.model.chains.global;
        if !global.is_empty() {
            let hands = civbb_dynamics::placed(global, &self.world, self.drawn_nodes());
            (0..).zip(hands).for_each(|(k, r)| hand(k, r));
        } else if self.model.hands.is_some() {
            for (k, part) in [Part::LeftHand, Part::RightHand].into_iter().enumerate() {
                // From the wrist, past the knuckles; its scale is the width of the palm.
                let at = self.part(part);
                let along = rotate(at.rot, [0.0, 0.0, 1.6 * at.scale]);
                let (a, radius) = (at.pos, 0.35 * at.scale);
                hand(
                    k as u32,
                    Reach {
                        a,
                        b: add(a, along),
                        radius,
                    },
                );
            }
        }
        let shared = civbb_dynamics::placed(&self.model.chains.shared, &self.world, self.drawn_nodes());
        (FIRST_SHARED..).zip(shared).for_each(|(k, r)| hand(k, r));
    }

    /// Whether a chain of this avatar lets others' hands push it.
    pub(crate) fn takes_hands(&self) -> bool {
        self.model.chains.chains.iter().any(|c| c.others)
    }

    /// The box around those chains after the last step.
    pub(crate) fn extent(&self) -> Option<(Vec3, Vec3)> {
        self.chains.extent(&self.model.chains, &self.world)
    }

    /// Others' hands for the next step ([`State::visit`]).
    pub(crate) fn visit(&mut self, hands: impl IntoIterator<Item = ((u64, u32), Reach)>) {
        self.chains.visit(hands);
    }

    /// How many chains the avatar has.
    pub(crate) fn chain_count(&self) -> usize {
        self.model.chains.chains.len()
    }

    /// Whether `chain` lets its wearer (`own`), or others, grab it and pose it.
    pub(crate) fn lets(&self, chain: usize, own: bool) -> (bool, bool) {
        let may = |t: Touch| if own { t.own } else { t.others };
        let chain = self.model.chains.chains.get(chain);
        chain.map_or((false, false), |c| (may(c.grab), may(c.pose)))
    }

    /// The bone of `chain` nearest to the segment from `from` to `to`, as last shown ([`State::nearest`]).
    pub(crate) fn bone_near(&self, chain: usize, from: Vec3, to: Vec3) -> Option<Near> {
        self.chains.nearest(&self.model.chains, &self.world, chain, from, to)
    }

    /// Where the root of `chain` is, and how long the chain is, in metres ([`State::span`]).
    pub(crate) fn chain_span(&self, chain: usize) -> Option<(Vec3, f32)> {
        self.chains.span(&self.model.chains, chain)
    }

    /// Holds a bone of `chain` at `at` for the next steps; false for numbers the avatar lacks and where it doesn't allow it.
    pub(crate) fn hold(&mut self, chain: usize, bone: u32, at: Vec3) -> bool {
        chain < self.chain_count() && self.chains.grab(&self.model.chains, chain, bone, at)
    }

    /// Ends the hold of `chain`, which keeps its shape with `pose` where the avatar allows it.
    pub(crate) fn let_go(&mut self, chain: usize, pose: bool) {
        if chain < self.chain_count() {
            self.chains.release(&self.model.chains, chain, pose);
        }
    }

    /// Whether the hand (0 left, 1 right) hangs from `chain`: it would pull itself along.
    pub(crate) fn hangs_from(&self, hand: usize, chain: usize) -> bool {
        let (Wrist::Bone(node, _), Some(chain)) = (self.model.wrists[hand], self.model.chains.chains.get(chain)) else {
            return false;
        };
        let up = std::iter::successors(Some(node), |&n| self.model.parents.get(n as usize).copied().flatten());
        up.take(self.model.parents.len()).any(|n| n == chain.root)
    }

    fn drawn_nodes(&self) -> Option<Drawn<'_>> {
        (!self.matrices.is_empty()).then_some(Drawn {
            parents: &self.model.parents,
            locals: &self.locals,
            matrices: &self.matrices,
        })
    }

    /// Runs the avatar's systems for `dt` seconds in pipeline order, reporting each one's time to `counters`:
    /// last frame's receiver values and chain outputs into their parameters and the animator, constraints, IK, dynamics, then world
    /// placements and activity for the contact pass.
    pub fn step(&mut self, dt: f32, counters: &mut Counters) {
        let Self {
            origin,
            stepped,
            model,
            animator,
            chains,
            contacts,
            locals,
            own_active,
            changed,
            scripted,
            active,
            drawn,
            world,
            matrices,
            constraint_scratch,
            targets,
            eyes,
            mouth,
            sounds,
            ..
        } = self;
        let m = &**model;
        *stepped = *origin;
        mouth.advance(dt);
        counters.time(System::Animator, || {
            let (rest, on) = changed.as_ref().map_or((&m.rest, &m.active), |(rest, on)| (rest, on));
            locals.copy_from_slice(rest);
            own_active.copy_from_slice(on);
            if let (Some(c), Some(a)) = (&m.controller, animator.as_mut()) {
                for (r, &v) in m.receivers.iter().zip(contacts.values()) {
                    if let &Some((p, kind)) = r {
                        a.params[p as usize] = coerce(kind, v);
                    }
                }
                for (chain, outputs) in &m.chain_outputs {
                    let p = chains.params(&m.chains, *chain);
                    let values = [
                        p.is_grabbed as u8 as f32,
                        p.is_posed as u8 as f32,
                        p.angle,
                        p.stretch,
                        p.squish,
                    ];
                    for (&o, v) in outputs.iter().zip(values) {
                        if let Some((e, kind)) = o {
                            a.params[e as usize] = coerce(kind, v);
                        }
                    }
                }
                a.update(c, dt);
                a.write_nodes(c, locals, own_active);
                // Tracked fingers replace the animated ones unless a state hands them to the animation (ADR 0129).
                if let Some(rig) = &c.bound.rig {
                    let parts = [PosePart::LeftFingers, PosePart::RightFingers];
                    for (right, (fingers, part)) in targets.fingers.iter().zip(parts).enumerate() {
                        if let Some(f) = fingers.filter(|_| a.pose_sources[part_index(part)] == PoseSource::Tracking) {
                            rig.write_fingers(right == 1, &f, locals);
                        }
                    }
                }
                a.write_constraints(c, &m.constraints, constraint_scratch);
            }
            if let Some(e) = free_eyes(m, animator.as_ref()) {
                eyes.turn(e, locals);
            }
        });
        counters.time(System::Constraints, || {
            m.constraints.evaluate(locals, constraint_scratch)
        });
        let sources: PoseSources = animator.as_ref().map_or([PoseSource::Tracking; 10], |a| a.pose_sources);
        counters.time(System::Ik, || {
            if let Some(ik) = &m.ik {
                ik.solve(locals, targets, &sources);
            }
        });
        counters.time(System::Dynamics, || chains.step(&m.chains, *origin, locals, dt));
        counters.time(System::World, || {
            world_poses_into(&m.parents, *origin, locals, world);
            matrices.clear();
            if !evenly_scaled(locals) {
                world_matrices_into(&m.parents, *origin, locals, matrices);
                // What is heard, touched and looked from sits where it is drawn.
                for (p, m) in world.iter_mut().zip(&*matrices) {
                    p.pos = [m[12], m[13], m[14]];
                }
            }
            for i in 0..active.len() {
                active[i] = own_active[i] && m.parents[i].is_none_or(|p| active[p as usize]);
            }
            for (d, &(node, hidden)) in drawn.iter_mut().zip(&m.meshes) {
                *d = !hidden && active[node as usize];
            }
            if let Some(a) = animator.as_ref() {
                for &(mesh, slot) in &m.switched {
                    let node = m.meshes[mesh as usize].0;
                    drawn[mesh as usize] = on(a.pose()[slot as usize]) && active[node as usize];
                }
            }
            if let Some(s) = scripted {
                s.draw(&m.meshes, active, drawn);
            }
        });
        // In the step itself, so that no event is lost however often an island steps between frames.
        let events = animator.as_ref().map_or(&[][..], |a| &a.audio);
        let driven = (animator.as_ref().into_iter())
            .flat_map(|a| m.driven.iter().map(|&(s, p, i)| (s, p, a.pose()[i as usize])));
        sounds.step(&m.audio, &m.clips, events, driven, active, dt);
    }

    /// This island's part in the contact pass, after [`Island::step`].
    pub fn participant(&mut self) -> Participant<'_> {
        Participant {
            id: self.id,
            rig: self.felt.as_ref().unwrap_or(&self.model.contacts),
            state: &mut self.contacts,
            world: &self.world,
            drawn: (!self.matrices.is_empty()).then_some(Drawn {
                parents: &self.model.parents,
                locals: &self.locals,
                matrices: &self.matrices,
            }),
            active: &self.active,
            local: self.local,
        }
    }
}

/// `model`'s eyes, unless the avatar's own entry says that its parameters move them as the user's, or the animator took
/// them from tracking.
fn free_eyes<'m>(model: &'m Model, animator: Option<&Instance>) -> Option<&'m Eyes> {
    let eyes = model.eyes.as_ref()?;
    let taken = animator.is_some_and(|a| {
        let tracked = model.eye_tracking.is_some_and(|e| a.params[e as usize] != 0.0);
        tracked || a.pose_sources[part_index(PosePart::Eyes)] == PoseSource::Animation
    });
    (!taken).then_some(eyes)
}
