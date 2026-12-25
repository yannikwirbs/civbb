//! Compiler stage 5 toggle collapsing: layers that only switch between two constant clips on one bool collapse
//! into one layer per group playing them all in a direct blend tree, with the same pose every frame (design doc §7,
//! ADR 0028).

use std::collections::{HashMap, HashSet};

use civbb_anim::Target;
use civbb_format::Document;
use civbb_format::animator::{
    Action, Animator, BlendTree, BlendTreeKind, COMPILER_PARAMETER_PREFIX, Clip, ClipIndex, ConditionMode, EntryOp,
    Layer, LayerBlending, Motion, State, StateMachine, Transition, TransitionDest, Unwritten,
};
use civbb_format::state::{Entry, EntryIndex, EntryKind};

/// A layer that only switches between two constant clips on one bool parameter.
struct Toggle {
    layer: usize,
    param: EntryIndex,
    off: ClipIndex,
    on: ClipIndex,
    /// Its states have Write Defaults off.
    holds: bool,
}

/// Collapses toggle layers of a validated avatar's animator in place; returns how many layers went.
pub fn collapse(a: &mut Document) -> usize {
    let Some(an) = &a.animator else { return 0 };
    let bound = civbb_anim::bind(a);
    let n = an.layers.len();
    let layer_slots: Vec<Vec<u32>> = an
        .layers
        .iter()
        .map(|l| {
            let mut clips = Vec::new();
            for s in &l.state_machine.states {
                s.motion.iter().for_each(|m| motion_clips(m, &mut clips));
            }
            let mut slots: Vec<u32> = clips
                .iter()
                .flat_map(|&c| bound.clips[c as usize].slots.iter().copied())
                .collect();
            slots.sort_unstable();
            slots.dedup();
            slots
        })
        .collect();
    let mut writers = vec![0; bound.bindings.len()];
    for &s in layer_slots.iter().flatten() {
        writers[s as usize] += 1;
    }
    let animated_params: HashSet<EntryIndex> = layer_slots
        .iter()
        .flatten()
        .filter_map(|&s| match bound.bindings.targets[s as usize] {
            Target::Parameter(p) => Some(p),
            _ => None,
        })
        .collect();
    let actions = |li: usize| an.layers[li].state_machine.states.iter().flat_map(|s| &s.actions);
    let weighted: HashSet<u32> = (0..n)
        .flat_map(actions)
        .filter_map(|b| match b {
            Action::LayerWeight { layer, .. } => Some(*layer),
            _ => None,
        })
        .collect();
    // Parameters a driver in each layer sets; they change mid-update, so layer order decides who sees them.
    let driven: Vec<HashSet<EntryIndex>> = (0..n)
        .map(|li| {
            actions(li)
                .filter_map(|b| match b {
                    Action::Entries { ops, .. } => Some(ops),
                    _ => None,
                })
                .flatten()
                .map(|op| match *op {
                    EntryOp::Set { param, .. } | EntryOp::Add { param, .. } | EntryOp::Random { param, .. } => param,
                    EntryOp::Copy { dst, .. } => dst,
                })
                .collect()
        })
        .collect();

    // Each toggle must write slots no other layer writes (so summing them equals layering them) and no muscles (which
    // layers write as one pose, ADR 0185), on a bool no clip
    // animates (clips may set fractions the blend tree would blend), in a layer no behaviour reweights.
    let mut groups: Vec<(u32, Vec<Toggle>)> = Vec::new();
    for t in (0..n).filter_map(|li| toggle(an, &a.state.entries, &a.clips, li)) {
        if !layer_slots[t.layer].iter().all(|&s| writers[s as usize] == 1)
            || animated_params.contains(&t.param)
            || (layer_slots[t.layer].iter())
                .any(|&s| matches!(bound.bindings.targets[s as usize], Target::Muscle(_) | Target::Body(_)))
            || weighted.contains(&(t.layer as u32))
        {
            continue;
        }
        let g = an.layers[t.layer].group;
        match groups.iter_mut().find(|(group, _)| *group == g) {
            // The collapsed layer takes the first toggle's place: a later toggle joins only if no layer between
            // them drives its parameter.
            Some((_, ts)) => {
                if ts[0].holds == t.holds && !(ts[0].layer..t.layer).any(|l| driven[l].contains(&t.param)) {
                    ts.push(t);
                }
            }
            None => groups.push((g, vec![t])),
        }
    }
    // Toggles that hold need a second layer for it, see below.
    groups.retain(|(_, ts)| ts.len() > 1 + usize::from(ts[0].holds));
    if groups.is_empty() {
        return 0;
    }

    let an = a.animator.as_mut().expect("checked above");
    let mut name = format!("{COMPILER_PARAMETER_PREFIX}One");
    while a.state.find(&name).is_some() {
        name.push('_');
    }
    let one = a.state.entries.len() as EntryIndex;
    a.state.entries.push(Entry::new(name, EntryKind::Float, 1.0));
    let mut replace: HashMap<usize, Layer> = HashMap::new();
    let mut removed = HashSet::new();
    let (mut holds, mut empty) = (HashMap::new(), None);
    for (group, ts) in &groups {
        removed.extend(ts.iter().map(|t| t.layer));
        replace.insert(ts[0].layer, layer(*group, ts, one));
        // Playing Write Defaults off motions, the toggles held every slot of their controller nobody writes (ADR 0185):
        // a layer playing an empty clip goes on doing it.
        if ts[0].holds {
            let clip = *empty.get_or_insert_with(|| {
                a.clips.push(Clip {
                    name: format!("{COMPILER_PARAMETER_PREFIX}Hold"),
                    length: 0.0,
                    looping: false,
                    root: None,
                    reference_time: 0.0,
                    curves: Vec::new(),
                });
                (a.clips.len() - 1) as ClipIndex
            });
            let hold = State {
                unwritten: Unwritten::Hold,
                ..state("Hold", Some(Motion::Clip { clip }), Vec::new())
            };
            holds.insert(ts[0].layer, single("Hold", *group, hold));
        }
    }
    let old = std::mem::take(&mut an.layers);
    let old_len = old.len();
    let mut map = vec![0u32; old.len()];
    for (i, l) in old.into_iter().enumerate() {
        map[i] = an.layers.len() as u32;
        if let Some(l) = replace.remove(&i) {
            an.layers.extend(holds.remove(&i));
            an.layers.push(l);
        } else if !removed.contains(&i) {
            an.layers.push(l);
        }
    }
    for b in an
        .layers
        .iter_mut()
        .flat_map(|l| &mut l.state_machine.states)
        .flat_map(|s| &mut s.actions)
    {
        if let Action::LayerWeight { layer, .. } = b {
            *layer = map[*layer as usize];
        }
    }
    old_len - an.layers.len()
}

/// The toggle a layer is, if it is one: an override layer at weight 1 without a mask, two states each playing a
/// constant clip with one zero-duration transition to the other on the same bool (`If` from off, `IfNot` from on),
/// no exit times, entry or any-state transitions, and no actions.
fn toggle(an: &Animator, entries: &[Entry], clips: &[Clip], li: usize) -> Option<Toggle> {
    let l = &an.layers[li];
    let sm = &l.state_machine;
    if l.blending != LayerBlending::Override
        || l.mask.is_some()
        || l.weight != 1.0
        || sm.states.len() != 2
        || !sm.entry_transitions.is_empty()
        || !sm.any_state_transitions.is_empty()
        || !sm.junctions.is_empty()
    {
        return None;
    }
    let mut arms = [None; 2];
    for (s, st) in sm.states.iter().enumerate() {
        let (Some(Motion::Clip { clip }), [t]) = (&st.motion, st.transitions.as_slice()) else {
            return None;
        };
        let [c] = t.conditions.as_slice() else { return None };
        if !st.actions.is_empty()
            || st.mirror
            || st.mirror_param.is_some()
            || t.dest != (TransitionDest::State { state: 1 - s as u32 })
            || t.has_exit_time
            || t.duration != 0.0
            || !constant(&clips[*clip as usize])
        {
            return None;
        }
        arms[s] = Some((*clip, c.param, c.mode));
    }
    let [Some((c0, p0, m0)), Some((c1, p1, m1))] = arms else {
        return None;
    };
    if p0 != p1 || entries[p0 as usize].kind != EntryKind::Bool {
        return None;
    }
    let (off, on) = match (m0, m1) {
        (ConditionMode::If, ConditionMode::IfNot) => (c0, c1),
        (ConditionMode::IfNot, ConditionMode::If) => (c1, c0),
        _ => return None,
    };
    let holds = sm.states[0].unwritten == Unwritten::Hold;
    if holds != (sm.states[1].unwritten == Unwritten::Hold) {
        return None;
    }
    Some(Toggle {
        holds,
        layer: li,
        param: p0,
        off,
        on,
    })
}

/// Whether every curve of a clip has the same value at any time: one key, or equal keys with stepped segments.
/// Hermite segments between equal keys can differ from the key by rounding, and the collapsed layer samples its
/// clips at other times than the toggle's states did.
fn constant(clip: &Clip) -> bool {
    clip.curves.iter().all(|c| {
        c.keys
            .windows(2)
            .all(|k| k[0].value == k[1].value && !(k[0].out_tangent.is_finite() && k[1].in_tangent.is_finite()))
    })
}

/// The collapsed layer: `Toggles` plays each toggle's clip for its bool through a 1D tree, from the first frame, as
/// each toggle layer takes its transition on its first update (ADR 0065). Every child weighs 1 by the constant
/// parameter `one`, and Write Defaults is on so each slot gets exactly its one clip's value (ADR 0010).
fn layer(group: u32, ts: &[Toggle], one: EntryIndex) -> Layer {
    let child = |motion, threshold, direct_param| civbb_format::animator::ChildMotion {
        motion,
        threshold,
        position: [0.0; 2],
        direct_param,
        time_scale: 1.0,
        mirror: false,
        cycle_offset: 0.0,
    };
    let direct = |children| {
        Some(Motion::BlendTree(Box::new(BlendTree {
            kind: BlendTreeKind::Direct,
            children,
            normalize: false,
        })))
    };
    let toggles = ts
        .iter()
        .map(|t| {
            let tree = BlendTree {
                kind: BlendTreeKind::Simple1D { param: t.param },
                children: vec![
                    child(Motion::Clip { clip: t.off }, 0.0, None),
                    child(Motion::Clip { clip: t.on }, 1.0, None),
                ],
                normalize: false,
            };
            child(Motion::BlendTree(Box::new(tree)), 0.0, Some(one))
        })
        .collect();
    single("Toggles", group, state("Toggles", direct(toggles), Vec::new()))
}

/// An override layer with one state.
fn single(name: &str, group: u32, state: State) -> Layer {
    Layer {
        name: name.into(),
        group,
        weight: 1.0,
        blending: LayerBlending::Override,
        mask: None,
        state_machine: StateMachine {
            states: vec![state],
            default_state: 0,
            entry_transitions: Vec::new(),
            any_state_transitions: Vec::new(),
            junctions: Vec::new(),
        },
    }
}

fn state(name: &str, motion: Option<Motion>, transitions: Vec<Transition>) -> State {
    State {
        name: name.into(),
        motion,
        speed: 1.0,
        speed_param: None,
        cycle_offset: 0.0,
        cycle_offset_param: None,
        time_param: None,
        unwritten: Unwritten::Rest,
        mirror: false,
        mirror_param: None,
        transitions,
        actions: Vec::new(),
    }
}

/// Appends every clip a motion plays.
fn motion_clips(m: &Motion, out: &mut Vec<ClipIndex>) {
    match m {
        Motion::Clip { clip: c } => out.push(*c),
        Motion::BlendTree(t) => t.children.iter().for_each(|c| motion_clips(&c.motion, out)),
    }
}
