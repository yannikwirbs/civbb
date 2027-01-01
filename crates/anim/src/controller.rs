//! A compiled animator controller and one running instance of it: parameters, layers, the evaluated pose.

use std::collections::{HashMap, HashSet};

use civbb_format::Document;
use civbb_format::animator::{
    Action, Animator, BodyPart, LayerBlending, Motion, PartSource, PoseSource, State, StateIndex, Unwritten,
};
use civbb_format::hierarchy::NodeIndex;
use civbb_format::math::{Quat, Transform};
use civbb_format::state::{EntryIndex, Platform, StateTable};

use crate::action::{
    AudioEvent, NO_PICK, PoseSources, Rng, at_rest, audio_enter, audio_exit, coerce, drive, held, part_index,
};
use crate::bind::{Bound, Slot, Target, bind, on};
use crate::constraint::{Constraints, Scratch};
use crate::machine::{Ctx, LayerRun, interrupts};
use crate::mix::{Memory, Mixer, Under, stack};
use crate::muscle::{self, COUNT, MUSCLES};

/// An avatar's animator with its clips bound to slots and its masks resolved. Shared by every instance.
#[derive(Clone, Debug)]
pub struct Controller {
    /// The animator.
    pub animator: Animator,
    /// The state table its parameters are entries of.
    pub state: StateTable,
    /// Bound clips and slots.
    pub bound: Bound,
    /// Per layer, which slots its mask lets it write; `None` writes all.
    pub(crate) masks: Vec<Option<Vec<bool>>>,
    /// Per slot, 0 or the quaternion component plus 1 (1 marks a rotation's first slot).
    pub(crate) rot: Vec<u8>,
    /// Per slot, whether it holds a material, of which the heaviest source's shows instead of a blend (ADR 0205).
    pub(crate) material: Vec<bool>,
    /// Per slot, where a mirrored motion writes its value and with which sign: the counterpart's slot for muscles
    /// that have one (ADR 0060), else itself.
    pub(crate) mirror: Vec<(Slot, f32)>,
    /// Per layer, whether it is the first of its group, whose weight Unity fixes at 1.
    pub(crate) first_in_group: Vec<bool>,
    /// Groups in the order they are stacked: that of their first layers.
    order: Vec<usize>,
    /// Per layer, whether it has a state that freezes what the layer wrote (Write Defaults off, no motion).
    pub(crate) freezes: Vec<bool>,
    /// Per layer, whether what it wrote last is needed: by such a state, or by a transition that interrupts another.
    remembers: Vec<bool>,
    /// Per layer and state, the index of the state's first audio action among all of the animator's.
    audio_actions: Vec<Vec<usize>>,
    /// The most audio events one update can make.
    audio_events: usize,
    /// Audio actions in the whole animator.
    audio_count: usize,
    /// Per slot, whether it is part of the human pose, which Write Defaults off never holds: Unity writes the whole
    /// pose each frame, what nothing animates at its default (probed in the SDK host project, ADR 0056).
    pub(crate) human: Vec<bool>,
    /// Per override layer with a clip that has muscles or a state that freezes, the slots of the human pose its mask passes:
    /// Unity writes them all while such a state plays, those without a value at their default (recorded, ADRs 0194, 0262).
    /// Empty for others.
    pub(crate) poses: Vec<Vec<Slot>>,
    /// The defaults of additive groups where they differ, see [`Controller::rest`].
    added: Option<Vec<f32>>,
    /// Slots of animated entries, and for each the groups with a clip that writes it.
    entries: Vec<(usize, Vec<bool>)>,
    /// Per entry, the value an instance starts at, in the entry's type: `Entry::default` (for lowered Unity content
    /// the expression parameter's default where there is one, as VRChat loads those, #85).
    pub start: Vec<f32>,
}

impl Controller {
    /// Compiles a validated avatar's animator; `None` if it has none.
    pub fn new(avatar: &Document) -> Option<Self> {
        let animator = avatar.animator.clone()?;
        let bound = bind(avatar);
        let node_of = |t: &Target| match *t {
            Target::Position(n, _) | Target::Rotation(n, _) | Target::Scale(n, _) | Target::Active(n) => Some(n),
            Target::BlendShape(m, _)
            | Target::RendererEnabled(m)
            | Target::Material(m, _, _, _)
            | Target::MaterialSlot(m, _) => Some(avatar.meshes[m as usize].node),
            Target::Constraint(i, _) => Some(avatar.constraints[i as usize].target),
            Target::Audio(i, _) => Some(avatar.audio.sources[i as usize].node),
            Target::Parameter(_) | Target::Muscle(_) | Target::Body(_) => None,
        };
        // Muscles follow the mask's body parts; other targets its nodes, if it lists any.
        let masks: Vec<Option<Vec<bool>>> = animator
            .layers
            .iter()
            .map(|l| {
                let mask = l.mask.as_ref()?;
                let allowed: Option<HashSet<NodeIndex>> = mask.transforms.as_ref().map(|t| t.iter().copied().collect());
                let targets = &bound.bindings.targets;
                Some(
                    targets
                        .iter()
                        .map(|t| match (t, &allowed) {
                            (Target::Muscle(m), _) => {
                                mask.body_parts.contains(&BodyPart::of(MUSCLES[*m as usize].bone))
                            }
                            // The body pose follows the mask's Root part (probed in Unity, #52).
                            (Target::Body(_), _) => mask.body_parts.contains(&BodyPart::Root),
                            (t, Some(allowed)) => node_of(t).is_none_or(|n| allowed.contains(&n)),
                            (_, None) => true,
                        })
                        .collect(),
                )
            })
            .collect();
        let rot = bound
            .bindings
            .targets
            .iter()
            .map(|t| match t {
                Target::Rotation(_, k) => k + 1,
                Target::Body(i) if *i >= 3 => i - 2,
                _ => 0,
            })
            .collect();
        let targets = &bound.bindings.targets;
        let material = targets.iter().map(|t| matches!(t, Target::MaterialSlot(..))).collect();
        let slot_of: HashMap<Target, Slot> = (targets.iter().enumerate()).map(|(s, t)| (*t, s as Slot)).collect();
        let mirror = (targets.iter().enumerate())
            .map(|(s, t)| match *t {
                Target::Muscle(m) => {
                    let (other, sign) = muscle::mirror(m);
                    slot_of
                        .get(&Target::Muscle(other))
                        .map_or((s as Slot, 1.0), |&o| (o, sign))
                }
                _ => (s as Slot, 1.0),
            })
            .collect();
        let mut seen = HashSet::new();
        let first_in_group: Vec<bool> = animator.layers.iter().map(|l| seen.insert(l.group)).collect();
        let firsts = animator.layers.iter().zip(&first_in_group).filter(|(_, first)| **first);
        let order = firsts.map(|(l, _)| l.group as usize).collect();
        let freezing = |s: &State| s.motion.is_none() && s.unwritten == Unwritten::Hold;
        let freezes: Vec<bool> = (animator.layers.iter())
            .map(|l| l.state_machine.states.iter().any(freezing))
            .collect();
        let remembers = (animator.layers.iter().zip(&freezes))
            .map(|(l, freezes)| *freezes || interrupts(&l.state_machine))
            .collect();
        let audio_in = |s: &State| s.actions.iter().filter(|x| matches!(x, Action::Audio(_))).count();
        let mut audio_count = 0;
        let audio_actions = (animator.layers.iter())
            .map(|l| {
                let states = l.state_machine.states.iter();
                let first = |s| {
                    let first = audio_count;
                    audio_count += audio_in(s);
                    first
                };
                states.map(first).collect()
            })
            .collect();
        // An update enters a layer's start state, ends a cross-fade, and fires a transition that exits two states and
        // enters one.
        let most = |states: &[State]| 5 * states.iter().map(audio_in).max().unwrap_or(0);
        let audio_events = (animator.layers.iter()).map(|l| most(&l.state_machine.states)).sum();
        let human: Vec<bool> = (bound.bindings.targets.iter())
            .map(|t| matches!(t, Target::Muscle(_) | Target::Body(_)))
            .collect();
        let muscles: Vec<Slot> = (0..bound.bindings.len() as Slot)
            .filter(|&s| matches!(bound.bindings.targets[s as usize], Target::Muscle(_)))
            .collect();
        let poses = (animator.layers.iter().zip(&masks))
            .zip(&freezes)
            .map(|((l, mask), freezes)| {
                let motions = l.state_machine.states.iter().filter_map(|s| s.motion.as_ref());
                let writes = *freezes || { motions }.any(|m| writes(m, &bound, &muscles));
                if l.blending == LayerBlending::Additive || !writes {
                    return Vec::new();
                }
                (0..bound.bindings.len())
                    .filter(|&s| human[s] && mask.as_ref().is_none_or(|m| m[s]))
                    .map(|s| s as Slot)
                    .collect()
            })
            .collect();
        let entries = (0..bound.bindings.targets.len())
            .filter(|&s| matches!(bound.bindings.targets[s], Target::Parameter(_)))
            .map(|s| {
                let mut groups = vec![false; animator.groups.len()];
                for l in &animator.layers {
                    let motions = l.state_machine.states.iter().filter_map(|s| s.motion.as_ref());
                    groups[l.group as usize] |= { motions }.any(|m| writes(m, &bound, &[s as Slot]));
                }
                (s, groups)
            })
            .collect();
        let additive = animator.groups.iter().any(|g| g.blending == LayerBlending::Additive);
        let added = (additive && bound.body.is_some()).then(|| {
            let slots = bound.bindings.targets.iter().zip(&bound.bindings.defaults);
            slots
                .map(|(t, &d)| match t {
                    Target::Body(i) => f32::from(u8::from(*i == 6)),
                    _ => d,
                })
                .collect()
        });
        let state = avatar.state.clone();
        let start = state.entries.iter().map(|e| coerce(held(e), e.default)).collect();
        Some(Self {
            animator,
            state,
            bound,
            masks,
            rot,
            material,
            mirror,
            first_in_group,
            order,
            freezes,
            remembers,
            audio_actions,
            audio_events,
            audio_count,
            human,
            poses,
            added,
            entries,
            start,
        })
    }

    /// What the layers of a group start from: the slots' defaults, but no body pose in an additive group, which would
    /// lift the avatar by the rest pose's height (ADR 0197).
    pub(crate) fn rest(&self, group: usize) -> &[f32] {
        match &self.added {
            Some(rest) if self.additive(group) => rest,
            _ => &self.bound.bindings.defaults,
        }
    }

    fn additive(&self, group: usize) -> bool {
        self.animator.groups[group].blending == LayerBlending::Additive
    }

    /// The entry called `name`.
    pub fn param(&self, name: &str) -> Option<EntryIndex> {
        self.state.find(name)
    }
}

/// One avatar's running animator.
#[derive(Clone)]
pub struct Instance {
    /// Parameter values; bools and triggers are 0 or 1.
    pub params: Vec<f32>,
    /// Layer weights (the first layer of each group is always 1).
    pub layer_weights: Vec<f32>,
    /// Group weights.
    pub group_weights: Vec<f32>,
    /// Where each body part takes its pose from, set by pose source actions.
    pub pose_sources: PoseSources,
    /// Locomotion disabled by a locomotion action.
    pub locomotion_disabled: bool,
    /// What the last update's audio actions do, in order; each update starts it anew (ADR 0162).
    pub audio: Vec<AudioEvent>,
    /// Per audio action, the position of the clip it picked last.
    audio_picks: Vec<u32>,
    /// The avatar's owner runs this instance; owner-only actions run only then.
    local: bool,
    blends: Vec<Blend>,
    rng: Rng,
    runs: Vec<Option<LayerRun>>,
    pose: Vec<f32>,
    written: Vec<bool>,
    /// Each group's own pose: a controller evaluates on its own, then they are stacked (ADR 0185).
    groups: Vec<GroupPose>,
    /// What each layer wrote last, where [`Controller::remembers`] says so.
    memory: Vec<Option<Memory>>,
    mixer: Mixer,
}

/// One layer group's pose.
#[derive(Clone)]
struct GroupPose {
    /// This update's values: the defaults until a layer writes them.
    pose: Vec<f32>,
    /// The last update's; for entry slots what the first layer alone gave, and the defaults once it has run (recorded).
    last: Vec<f32>,
    written: Vec<bool>,
    /// Per [`Controller::entries`], what the first layer gave last.
    entries: Vec<f32>,
    /// Some layer without a mask held all slots this update, so for the rest there is nothing left to hold.
    held: bool,
}

/// A layer or group weight moving linearly to a goal (layer and group weight actions).
#[derive(Clone)]
struct Blend {
    group: bool,
    index: u32,
    from: f32,
    goal: f32,
    duration: f32,
    elapsed: f32,
}

impl Instance {
    /// A fresh instance at [`Controller::start`], platform values at [`at_rest`]; the first [`Instance::update`]
    /// enters the start states. `local` is true for the owner's own avatar; it also sets `platform/is_local`.
    pub fn new(c: &Controller, local: bool) -> Self {
        let a = &c.animator;
        let n = c.bound.bindings.len();
        let mut i = Self {
            params: c.start.clone(),
            layer_weights: a.layers.iter().map(|l| l.weight).collect(),
            group_weights: a.groups.iter().map(|g| g.weight).collect(),
            pose_sources: [PoseSource::Tracking; 10],
            locomotion_disabled: false,
            audio: Vec::with_capacity(c.audio_events),
            audio_picks: vec![NO_PICK; c.audio_count],
            local,
            blends: Vec::new(),
            rng: Rng(0x9e37_79b9_7f4a_7c15),
            runs: vec![None; a.layers.len()],
            pose: c.bound.bindings.defaults.clone(),
            written: vec![false; n],
            groups: (0..a.groups.len())
                .map(|g| GroupPose {
                    pose: c.rest(g).to_vec(),
                    last: c.rest(g).to_vec(),
                    written: vec![false; n],
                    entries: c.entries.iter().map(|(s, _)| c.bound.bindings.defaults[*s]).collect(),
                    held: false,
                })
                .collect(),
            memory: (c.remembers.iter().zip(&a.layers))
                .map(|(&f, l)| f.then(|| Memory::new(c.rest(l.group as usize))))
                .collect(),
            mixer: Mixer::new(n),
        };
        for p in Platform::ALL {
            if let Some(v) = at_rest(p) {
                i.set_platform(c, p, v);
            }
        }
        i.set_platform(c, Platform::IsLocal, f32::from(u8::from(local)));
        i
    }

    /// Sets a platform value if the state table has its entry, converted to the entry's type.
    pub fn set_platform(&mut self, c: &Controller, platform: Platform, value: f32) {
        if let Some(p) = c.param(platform.name()) {
            self.params[p as usize] = coerce(held(&c.state.entries[p as usize]), value);
        }
    }

    /// Slot values after the last update.
    pub fn pose(&self) -> &[f32] {
        &self.pose
    }

    /// Local rotations of the humanoid's framed bones from the muscle slots, parents first; muscles no clip binds
    /// are 0, as in Unity's default human pose (#86). Empty when no clip animates muscles, so the bones keep their
    /// rotation slots. Where it is not empty it takes precedence over rotation slots of the same bones (ADR 0014).
    pub fn human_pose(&self, c: &Controller) -> Vec<(NodeIndex, Quat)> {
        let Some(rig) = &c.bound.rig else {
            return Vec::new();
        };
        let mut muscles = [0.0; COUNT];
        let mut any = false;
        for (s, t) in c.bound.bindings.targets.iter().enumerate() {
            if let Target::Muscle(m) = t {
                muscles[*m as usize] = self.pose[s];
                any = true;
            }
        }
        if any { rig.rotations(&muscles) } else { Vec::new() }
    }

    /// Writes the pose's node targets into `locals` (every node's local transform) and `active` (every node's own
    /// active flag, see [`on`]), then the [`Instance::human_pose`] rotations over them. Nodes
    /// and components no slot targets keep what they hold.
    pub fn write_nodes(&self, c: &Controller, locals: &mut [Transform], active: &mut [bool]) {
        for (s, t) in c.bound.bindings.targets.iter().enumerate() {
            let v = self.pose[s];
            match *t {
                Target::Position(n, k) => locals[n as usize].translation[k as usize] = v,
                Target::Rotation(n, k) => locals[n as usize].rotation[k as usize] = v,
                Target::Scale(n, k) => locals[n as usize].scale[k as usize] = v,
                Target::Active(n) => active[n as usize] = on(v),
                _ => {}
            }
        }
        for (n, q) in self.human_pose(c) {
            locals[n as usize].rotation = q;
        }
        // A body pose some layer wrote this update places the hips (ADR 0063); otherwise they keep their transform.
        if let Some(body) = &c.bound.body {
            let mut pose = body.rest;
            let mut any = false;
            for (s, t) in c.bound.bindings.targets.iter().enumerate() {
                if let Target::Body(i) = *t {
                    pose[i as usize] = self.pose[s];
                    any |= self.written[s];
                }
            }
            if any {
                body.place(pose, locals);
            }
        }
    }

    /// Writes the pose's constraint targets into the constraint pass's per-island values (ADR 0040).
    pub fn write_constraints(&self, c: &Controller, constraints: &Constraints, scratch: &mut Scratch) {
        for (s, t) in c.bound.bindings.targets.iter().enumerate() {
            if let Target::Constraint(i, field) = *t {
                constraints.set(scratch, i, field, self.pose[s]);
            }
        }
    }

    /// Layer `i`'s state machine; `None` before the first update.
    pub fn layer(&self, i: usize) -> Option<&LayerRun> {
        self.runs[i].as_ref()
    }

    /// Advances every layer by `dt` seconds, takes transitions, runs entered states' actions and evaluates each
    /// group's pose from the defaults, then stacks them (ADR 0185). Animated parameters take their new values at the
    /// end, so conditions see them next frame.
    pub fn update(&mut self, c: &Controller, dt: f32) {
        self.audio.clear();
        self.blend_weights(dt);
        let defaults = &c.bound.bindings.defaults;
        for (gi, g) in self.groups.iter_mut().enumerate() {
            std::mem::swap(&mut g.pose, &mut g.last);
            g.pose.copy_from_slice(c.rest(gi));
            g.written.fill(false);
            g.held = false;
            for ((s, _), &v) in c.entries.iter().zip(&g.entries) {
                g.last[*s] = v;
            }
        }
        for (li, layer) in c.animator.layers.iter().enumerate() {
            let ctx = Ctx {
                sm: &layer.state_machine,
                clips: &c.bound.clips,
                decls: &c.state.entries,
            };
            // The first update enters the start state and then advances like any other (recorded, #54).
            let started = self.runs[li].is_none().then(|| {
                let run = LayerRun::start(&ctx, &self.params);
                let s = run.current;
                self.runs[li] = Some(run);
                s
            });
            if let Some(s) = started {
                self.enter(c, li, s);
            }
            let run = self.runs[li].as_mut().expect("started above");
            // An interrupted cross-fade continues from the pose last output (recorded in Unity, interruption_source).
            let interruptible = run.interruptible(&ctx);
            let snapshot = (self.memory[li].as_ref())
                .filter(|_| interruptible)
                .map(Memory::snapshot);
            run.advance(&ctx, &self.params, dt);
            let fired = run
                .select(&ctx, &self.params)
                .map(|t| run.fire(&ctx, &mut self.params, t, snapshot));
            let left = if fired.is_none() {
                run.settle(&ctx, &self.params, dt)
            } else {
                None
            };
            for s in left
                .into_iter()
                .chain(fired.into_iter().flat_map(|f| f.exited).flatten())
            {
                self.exit(c, li, s);
            }
            if let Some(f) = fired {
                self.enter(c, li, f.entered);
            }
            let lw = if c.first_in_group[li] {
                1.0
            } else {
                self.layer_weights[li]
            };
            let w = lw.clamp(0.0, 1.0);
            let g = &mut self.groups[layer.group as usize];
            if w > 0.0 || self.memory[li].is_some() {
                let run = self.runs[li].as_ref().expect("started above");
                let under = Under {
                    pose: &g.pose,
                    written: &g.written,
                    last: &g.last,
                    held: g.held,
                };
                let memory = self.memory[li].as_ref();
                let holds = self.mixer.layer(c, li, run, &self.params, &under, memory);
                if let Some(m) = &mut self.memory[li] {
                    self.mixer.remember(m);
                }
                if w > 0.0 {
                    self.mixer.apply(c, li, w, &mut g.pose, &mut g.written);
                    g.held |= holds && c.masks[li].is_none();
                }
            }
            if c.first_in_group[li] {
                for ((s, _), v) in c.entries.iter().zip(&mut g.entries) {
                    *v = g.pose[*s];
                    g.last[*s] = defaults[*s];
                }
            }
        }
        self.pose.copy_from_slice(defaults);
        self.written.fill(false);
        for &gi in &c.order {
            let w = self.group_weights[gi].clamp(0.0, 1.0);
            let g = &self.groups[gi];
            if w > 0.0 {
                stack(
                    c,
                    c.additive(gi),
                    w,
                    &g.pose,
                    &g.written,
                    &mut self.pose,
                    &mut self.written,
                );
            }
            // A clip's entry is its controller's own: Unity writes it every frame, at rest when no layer does.
            for (s, by) in &c.entries {
                if let Target::Parameter(p) = c.bound.bindings.targets[*s]
                    && by[gi]
                {
                    self.params[p as usize] = g.pose[*s];
                }
            }
        }
    }

    /// Runs the actions of layer `li`'s state `s` on entering it.
    fn enter(&mut self, c: &Controller, li: usize, s: StateIndex) {
        let mut audio = c.audio_actions[li][s as usize];
        for b in &c.animator.layers[li].state_machine.states[s as usize].actions {
            match b {
                Action::Entries { owner_only, ops } => {
                    if self.local || !owner_only {
                        drive(ops, &c.state.entries, &mut self.params, &mut self.rng);
                    }
                }
                Action::PoseSource { parts } => {
                    for &PartSource { part, source: mode } in parts {
                        self.pose_sources[part_index(part)] = mode;
                    }
                }
                &Action::LayerWeight { layer, goal, duration } => self.start_blend(false, layer, goal, duration),
                &Action::GroupWeight { group, goal, duration } => self.start_blend(true, group, goal, duration),
                Action::Locomotion { disabled } => self.locomotion_disabled = *disabled,
                Action::Audio(x) => {
                    let last = &mut self.audio_picks[audio];
                    self.audio.push(audio_enter(x, &self.params, last, &mut self.rng));
                    audio += 1;
                }
            }
        }
    }

    /// Runs what the state's actions do on leaving it: only audio.
    fn exit(&mut self, c: &Controller, li: usize, s: StateIndex) {
        for b in &c.animator.layers[li].state_machine.states[s as usize].actions {
            if let Action::Audio(x) = b {
                self.audio.extend(audio_exit(x));
            }
        }
    }

    fn start_blend(&mut self, group: bool, index: u32, goal: f32, duration: f32) {
        let weights = if group {
            &self.group_weights
        } else {
            &self.layer_weights
        };
        let from = weights[index as usize];
        self.blends.retain(|b| (b.group, b.index) != (group, index));
        self.blends.push(Blend {
            group,
            index,
            from,
            goal,
            duration,
            elapsed: 0.0,
        });
        self.blend_weights(0.0);
    }

    /// Moves blending weights `dt` seconds on; finished blends end at their goal.
    fn blend_weights(&mut self, dt: f32) {
        for b in &mut self.blends {
            b.elapsed += dt;
            let t = if b.duration > 0.0 {
                (b.elapsed / b.duration).min(1.0)
            } else {
                1.0
            };
            let w = if b.group {
                &mut self.group_weights
            } else {
                &mut self.layer_weights
            };
            w[b.index as usize] = b.from + t * (b.goal - b.from);
        }
        self.blends.retain(|b| b.elapsed < b.duration);
    }
}

/// Whether a motion has a clip that writes one of `slots`.
fn writes(m: &Motion, bound: &Bound, slots: &[Slot]) -> bool {
    match m {
        Motion::Clip { clip } => slots.iter().any(|s| bound.clips[*clip as usize].slots.contains(s)),
        Motion::BlendTree(t) => t.children.iter().any(|c| writes(&c.motion, bound, slots)),
    }
}
