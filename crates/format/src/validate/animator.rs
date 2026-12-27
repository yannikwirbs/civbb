//! Validation of clips and animator controllers: curves and keys, layers, states, transitions, blend trees and
//! actions.

use crate::Document;
use crate::animator::{
    Action, Animator, BlendTreeKind, Clip, Condition, EntryOp, HumanoidProperty, MeshProperty, Motion, NodeProperty,
    Target, TransitionDest,
};

use super::V;

/// What the motions of all states add up to.
#[derive(Default)]
struct Played {
    children: usize,
    curves: usize,
}

impl V {
    /// After [`V::state`]: curves on entries are checked against the platform values.
    pub(super) fn clips(&mut self, a: &Document) {
        let (c, clips) = (self.caps, &a.clips);
        self.cap(clips.len(), c.clips, "clips");
        let (mut curves, mut keys) = (0, 0);
        for (ci, clip) in clips.iter().enumerate() {
            let p = || format!("clips[{ci}]");
            self.string(&clip.name, p);
            self.ensure(clip.length.is_finite() && clip.length >= 0.0, p, "invalid length");
            self.finite(&[clip.reference_time], || format!("clips[{ci}].reference_time"));
            if let Some(r) = &clip.root {
                self.finite(&[r.orientation_offset, r.level], || format!("clips[{ci}].root"));
            }
            curves += clip.curves.len();
            for (ki, curve) in clip.curves.iter().enumerate() {
                let cp = || format!("clips[{ci}].curves[{ki}]");
                keys += curve.keys.len();
                let component_ok = match &curve.target {
                    Target::Node { node, property } => {
                        self.index(*node as usize, a.hierarchy.nodes.len(), cp, "node");
                        match property {
                            NodeProperty::Translation { component: i }
                            | NodeProperty::EulerRotation { axis: i, .. }
                            | NodeProperty::Scale { component: i } => *i < 3,
                            NodeProperty::Rotation { component: i } => *i < 4,
                            NodeProperty::Active => true,
                        }
                    }
                    Target::Mesh { mesh, property } => {
                        self.index(*mesh as usize, a.meshes.len(), cp, "mesh");
                        match property {
                            MeshProperty::Weight { shape: s } => {
                                let shapes = a.meshes.get(*mesh as usize).map_or(0, |m| m.blend_shapes.len());
                                self.index(*s as usize, shapes, cp, "blend shape");
                                true
                            }
                            MeshProperty::Material { field, component, srgb } => {
                                *component < field.components() && (!srgb || field.is_color())
                            }
                            MeshProperty::Visible | MeshProperty::MaterialSlot { submesh: _ } => true,
                        }
                    }
                    Target::Humanoid {
                        property: HumanoidProperty::Muscle { axis, .. },
                    } => *axis < 3,
                    Target::Humanoid {
                        property: HumanoidProperty::Body { component: i },
                    } => *i < 7,
                    Target::Entry { entry: e } => {
                        self.written(*e, cp, "entry");
                        true
                    }
                    Target::Constraint { constraint, .. } => {
                        self.index(*constraint as usize, a.constraints.len(), cp, "constraint");
                        true
                    }
                    Target::Audio { source, .. } => {
                        self.index(*source as usize, a.audio.sources.len(), cp, "audio source");
                        true
                    }
                };
                self.ensure(component_ok, cp, "component index out of range");
                // Tangents may be infinite (stepped keys); times and values may not.
                self.ensure(
                    curve.keys.iter().all(|k| k.time.is_finite() && k.value.is_finite()),
                    cp,
                    "non-finite key time or value",
                );
                self.ensure(
                    curve.keys.windows(2).all(|w| w[0].time < w[1].time),
                    cp,
                    "keys not in ascending time",
                );
            }
        }
        self.cap(curves, c.curves, "total curves");
        self.cap(keys, c.keys, "total keys");
    }

    /// `params` is the number of state entries, `nodes` of nodes.
    pub(super) fn animator(&mut self, a: &Animator, doc: &Document, params: usize, nodes: usize) {
        let (c, clips) = (self.caps, doc.clips.as_slice());
        self.cap(a.layers.len(), c.layers, "animator.layers");
        self.cap(a.groups.len(), c.layers, "animator.groups");
        for (i, g) in a.groups.iter().enumerate() {
            self.finite(&[g.weight], || format!("animator.groups[{i}]"));
        }
        let (mut states, mut transitions, mut audio_actions) = (0, 0, 0);
        let (mut conditions, mut actions, mut mask_nodes, mut played) = (0, 0, 0, Played::default());
        for (li, layer) in a.layers.iter().enumerate() {
            let p = || format!("animator.layers[{li}]");
            self.string(&layer.name, p);
            self.index(layer.group as usize, a.groups.len(), p, "group");
            self.finite(&[layer.weight], p);
            if let Some(mask) = &layer.mask {
                mask_nodes += mask.body_parts.len() + mask.transforms.as_ref().map_or(0, Vec::len);
                for &t in mask.transforms.iter().flatten() {
                    self.index(t as usize, nodes, p, "mask node");
                }
            }
            let sm = &layer.state_machine;
            let n = sm.states.len();
            states += n;
            self.ensure(n > 0, p, "state machine has no states");
            self.index(sm.default_state as usize, n, p, "default state");
            let all = sm.entry_transitions.iter().chain(&sm.any_state_transitions);
            let all = all.chain(sm.states.iter().flat_map(|s| &s.transitions));
            for t in all {
                transitions += 1;
                conditions += t.conditions.len();
                self.leads(t.dest, &t.conditions, n, sm.junctions.len(), params, p);
                self.finite(&[t.exit_time, t.duration, t.offset], p);
            }
            for (ji, j) in sm.junctions.iter().enumerate() {
                let jp = || format!("animator.layers[{li}].junctions[{ji}]");
                transitions += 1 + j.branches.len();
                self.index(j.default_state as usize, n, jp, "default state");
                for b in &j.branches {
                    conditions += b.conditions.len();
                    self.ensure(
                        b.dest != TransitionDest::Exit,
                        jp,
                        "a junction leads to the layer's exit",
                    );
                    // Only to earlier ones, so every way ends.
                    self.leads(b.dest, &b.conditions, n, ji, params, jp);
                }
            }
            for (si, s) in sm.states.iter().enumerate() {
                let sp = || format!("animator.layers[{li}].states[{si}]");
                self.string(&s.name, sp);
                self.finite(&[s.speed, s.cycle_offset], sp);
                for o in [s.speed_param, s.cycle_offset_param, s.time_param, s.mirror_param]
                    .into_iter()
                    .flatten()
                {
                    self.index(o as usize, params, sp, "parameter");
                }
                if let Some(m) = &s.motion {
                    self.motion(m, 0, params, clips, &mut played, &sp);
                }
                actions += s.actions.len();
                for b in &s.actions {
                    match b {
                        Action::Entries { ops, .. } => {
                            actions += ops.len();
                            for op in ops {
                                let (a, b) = match *op {
                                    EntryOp::Set { param, .. }
                                    | EntryOp::Add { param, .. }
                                    | EntryOp::Random { param, .. } => (param, param),
                                    EntryOp::Copy { src, dst, .. } => (src, dst),
                                };
                                self.index(a as usize, params, sp, "driver parameter");
                                self.written(b, sp, "driver parameter");
                            }
                        }
                        Action::LayerWeight { layer, .. } => self.index(*layer as usize, a.layers.len(), sp, "layer"),
                        Action::GroupWeight { group, .. } => self.index(*group as usize, a.groups.len(), sp, "group"),
                        Action::Audio(x) => {
                            audio_actions += 1;
                            self.audio_action(x, &doc.audio, params, sp);
                        }
                        Action::PoseSource { parts } => actions += parts.len(),
                        Action::Locomotion { .. } => {}
                    }
                }
            }
        }
        self.cap(states, c.states, "total animator states");
        self.cap(transitions, c.transitions, "total animator transitions");
        self.cap(conditions, c.conditions, "total transition conditions");
        self.cap(actions, c.actions, "total animator actions");
        self.cap(mask_nodes, c.mask_nodes, "total mask nodes and body parts");
        self.cap(played.children, c.blend_tree_children, "total blend tree children");
        self.cap(played.curves, c.played_curves, "total curves of the clips states play");
        self.cap(audio_actions, c.audio_actions, "total audio actions");
    }

    fn leads(
        &mut self,
        dest: TransitionDest,
        conditions: &[Condition],
        states: usize,
        junctions: usize,
        params: usize,
        path: impl Fn() -> String,
    ) {
        match dest {
            TransitionDest::State { state: s } => self.index(s as usize, states, &path, "transition destination"),
            TransitionDest::Junction { junction: j } => self.index(j as usize, junctions, &path, "junction"),
            TransitionDest::Exit => {}
        }
        for cond in conditions {
            self.index(cond.param as usize, params, &path, "condition parameter");
        }
    }

    /// Adds what `m` plays to `played`.
    fn motion(
        &mut self,
        m: &Motion,
        depth: usize,
        params: usize,
        clips: &[Clip],
        played: &mut Played,
        path: &dyn Fn() -> String,
    ) {
        let cap = self.caps.blend_tree_depth;
        match m {
            Motion::Clip { clip: c } => {
                self.index(*c as usize, clips.len(), path, "clip");
                played.curves += clips.get(*c as usize).map_or(0, |c| c.curves.len());
            }
            Motion::BlendTree(_) if depth >= cap => self.fail(path, format!("blend trees nested deeper than {cap}")),
            Motion::BlendTree(tree) => {
                let axes = match tree.kind {
                    BlendTreeKind::Simple1D { param } => vec![param],
                    BlendTreeKind::SimpleDirectional2D { x, y }
                    | BlendTreeKind::FreeformDirectional2D { x, y }
                    | BlendTreeKind::FreeformCartesian2D { x, y } => vec![x, y],
                    BlendTreeKind::Direct => vec![],
                };
                for a in axes {
                    self.index(a as usize, params, path, "blend parameter");
                }
                let freeform = matches!(
                    tree.kind,
                    BlendTreeKind::FreeformDirectional2D { .. } | BlendTreeKind::FreeformCartesian2D { .. }
                );
                let most = self.caps.freeform_children;
                if freeform && tree.children.len() > most {
                    self.fail(path, format!("freeform blend tree with more than {most} children"));
                }
                played.children += tree.children.len();
                for child in &tree.children {
                    let [x, y] = child.position;
                    self.finite(&[child.threshold, x, y, child.time_scale, child.cycle_offset], path);
                    if let Some(d) = child.direct_param {
                        self.index(d as usize, params, path, "direct parameter");
                    }
                    self.motion(&child.motion, depth + 1, params, clips, played, path);
                }
            }
        }
    }
}
