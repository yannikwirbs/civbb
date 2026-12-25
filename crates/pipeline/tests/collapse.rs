//! Toggle collapsing (ADR 0028): the corpus avatars' toggle layers become one direct blend tree layer, layers that
//! are not plain toggles stay, and islands before and after produce the same pose, node activity and parameters
//! every frame under random toggling, parameters set before the first frame and parameter drivers.

use std::sync::Arc;

use civbb_client::{Island, Model, frame};
use civbb_core::math::Pose;
use civbb_format::animator::{
    Action, Condition, ConditionMode, EntryOp, InterruptionSource, Key, Layer, LayerBlending, Motion, State,
    StateMachine, Transition, TransitionDest, Unwritten,
};
use civbb_format::state::{Entry, EntryKind};
use civbb_format::{Caps, Document, validate};
use civbb_pipeline::collapse;

fn valid(a: &Document) {
    if let Err(e) = validate(a, &Caps::default(), |_| true) {
        panic!("{e:?}");
    }
}

fn bloated() -> Document {
    civbb_corpus::generate(&civbb_corpus::bloated())
}

/// Collapses a copy, checks it stays valid and behaves the same, and returns how many layers went.
fn collapsed(before: &Document) -> (Document, usize) {
    let mut a = before.clone();
    let removed = collapse(&mut a);
    valid(&a);
    same_pose(before, &a);
    (a, removed)
}

#[test]
fn corpus_toggle_layers_collapse_into_one() {
    // Two toggles with Write Defaults off would need two layers again.
    let mut a = civbb_corpus::generate(&civbb_corpus::lean());
    assert_eq!(collapsed(&a).1, 0);
    rest(&mut a);
    let (a, removed) = collapsed(&a);
    assert_eq!((removed, a.animator.unwrap().layers.len()), (1, 1));
    let before = bloated();
    let (a, removed) = collapsed(&before);
    assert_eq!(removed, 46);
    // Every state was a toggle's, with Write Defaults off: `Hold` holds what they held (ADR 0185).
    let layers = &a.animator.as_ref().unwrap().layers;
    let names: Vec<_> = layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Hold", "Toggles"]);
    assert_eq!(a.state.entries.last().unwrap().name, "civbb/One");
    let mut again = a.clone();
    assert_eq!(collapse(&mut again), 0);
}

#[test]
fn layers_that_are_not_plain_toggles_stay() {
    // A curve between equal keys with finite tangents can round differently at other times.
    let mut a = bloated();
    let clip = layer_clip(&a, 3, 1);
    a.clips[clip].curves[0].keys = vec![key(0.0, 1.0), key(1.0 / 60.0, 1.0)];
    assert_eq!(collapsed(&a).1, 45);

    // A float parameter's conditions are not a bool's.
    let mut a = bloated();
    let p = toggle_param(&a, 7);
    a.state.entries[p].kind = EntryKind::Float;
    assert_eq!(collapsed(&a).1, 45);

    // An additive layer adds to what toggles with Write Defaults off hold (ADR 0184), which `Hold` goes on holding.
    let mut a = bloated();
    a.animator.as_mut().unwrap().layers[47].blending = LayerBlending::Additive;
    assert_eq!(collapsed(&a).1, 45);
    rest(&mut a);
    assert_eq!(collapsed(&a).1, 46);

    // In an additive group (ADR 0197) toggles collapse as in any other.
    let mut a = bloated();
    a.animator.as_mut().unwrap().groups[0].blending = LayerBlending::Additive;
    assert_eq!(collapsed(&a).1, 46);

    // Toggles that hold and toggles that don't stay apart: the first one decides.
    let mut a = bloated();
    let layer = &mut a.animator.as_mut().unwrap().layers[20];
    let states = layer.state_machine.states.iter_mut();
    states.for_each(|s| s.unwritten = Unwritten::Rest);
    assert_eq!(collapsed(&a).1, 45);

    // Layer 11's on clip also writes layer 10's node: both stay, as summing them is not layering them.
    let mut a = bloated();
    let target = a.clips[layer_clip(&a, 10, 1)].curves[0].target.clone();
    let clip = layer_clip(&a, 11, 1);
    let mut curve = a.clips[clip].curves[0].clone();
    curve.target = target;
    a.clips[clip].curves.push(curve);
    assert_eq!(collapsed(&a).1, 44);

    // A driver between the first toggle and toggle 5 sets its bool whenever the `Drive` bool turns on: toggle 5
    // sees it that frame, the collapsed layer (in the first toggle's place) only next frame, so toggle 5 stays. The
    // driver layer's weight behaviour follows its layer to its new index.
    let mut a = bloated();
    let p = toggle_param(&a, 5) as u32;
    let drive = a.state.entries.len() as u32;
    a.state.entries.push(Entry::new("Drive", EntryKind::Bool, 0.0));
    let an = a.animator.as_mut().unwrap();
    let go = |dest, mode| Transition {
        dest: TransitionDest::State { state: dest },
        conditions: vec![Condition {
            param: drive,
            mode,
            threshold: 0.0,
        }],
        has_exit_time: false,
        exit_time: 0.0,
        fixed_duration: true,
        duration: 0.0,
        offset: 0.0,
        interruption: InterruptionSource::None,
        ordered_interruption: true,
        can_transition_to_self: false,
    };
    let state = |name: &str, transition, actions| State {
        name: name.into(),
        motion: None,
        speed: 1.0,
        speed_param: None,
        cycle_offset: 0.0,
        cycle_offset_param: None,
        time_param: None,
        unwritten: Unwritten::Hold,
        mirror: false,
        mirror_param: None,
        transitions: vec![transition],
        actions,
    };
    an.layers.insert(
        2,
        Layer {
            name: "Driver".into(),
            group: 0,
            weight: 1.0,
            blending: LayerBlending::Override,
            mask: None,
            state_machine: StateMachine {
                states: vec![
                    state("Idle", go(1, ConditionMode::If), Vec::new()),
                    state(
                        "Set",
                        go(0, ConditionMode::IfNot),
                        vec![
                            Action::Entries {
                                owner_only: false,
                                ops: vec![EntryOp::Set { param: p, value: 1.0 }],
                            },
                            Action::LayerWeight {
                                layer: 2,
                                goal: 1.0,
                                duration: 0.0,
                            },
                        ],
                    ),
                ],
                default_state: 0,
                entry_transitions: Vec::new(),
                any_state_transitions: Vec::new(),
                junctions: Vec::new(),
            },
        },
    );
    let (a, removed) = collapsed(&a);
    assert_eq!(removed, 45);
    let names: Vec<_> = a
        .animator
        .as_ref()
        .unwrap()
        .layers
        .iter()
        .map(|l| l.name.as_str())
        .collect();
    assert_eq!(names, ["Hold", "Toggles", "Driver", "Outfit_5"]);
    let driver = &a.animator.as_ref().unwrap().layers[2].state_machine.states[1];
    assert!(matches!(driver.actions[1], Action::LayerWeight { layer: 2, .. }));
}

/// Gives every state Write Defaults on.
fn rest(a: &mut Document) {
    let layers = a.animator.as_mut().unwrap().layers.iter_mut();
    let states = layers.flat_map(|l| &mut l.state_machine.states);
    states.for_each(|s| s.unwritten = Unwritten::Rest);
}

fn key(time: f32, value: f32) -> Key {
    Key {
        time,
        value,
        in_tangent: 0.0,
        out_tangent: 0.0,
    }
}

/// The clip a corpus toggle layer's state plays.
fn layer_clip(a: &Document, layer: usize, state: usize) -> usize {
    match a.animator.as_ref().unwrap().layers[layer].state_machine.states[state].motion {
        Some(Motion::Clip { clip: c }) => c as usize,
        _ => unreachable!("corpus toggles play clips"),
    }
}

fn toggle_param(a: &Document, layer: usize) -> usize {
    a.animator.as_ref().unwrap().layers[layer].state_machine.states[0].transitions[0].conditions[0].param as usize
}

/// Steps islands of both avatars through the same frames, some bools set before the first, then random flips and
/// frame times, and compares every slot of the animator's pose, node activity and local transforms, and the
/// parameters `before` declares.
fn same_pose(before: &Document, after: &Document) {
    let island = |a: &Document| Island::new(Arc::new(Model::new(a)), 1, true, Pose::IDENTITY);
    let (mut b, mut a) = (island(before), island(after));
    let bools: Vec<usize> = (before.state.entries.iter())
        .enumerate()
        .filter(|(_, p)| p.kind == EntryKind::Bool)
        .map(|(i, _)| i)
        .collect();
    let n = before.state.entries.len();
    let mut rng = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move |m: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % m as u64) as usize
    };
    for f in 0..240 {
        let flips = if f == 0 { 5 } else { next(3) };
        let picks: Vec<usize> = (0..flips).map(|_| bools[next(bools.len())]).collect();
        let dt = [0.0, 1.0 / 90.0, 1.0 / 60.0, 1.0 / 30.0][next(4)];
        for island in [&mut b, &mut a] {
            let params = &mut island.animator_mut().unwrap().params;
            for &p in &picks {
                params[p] = 1.0 - params[p];
            }
            frame::step(std::slice::from_mut(island), |_, _| true, dt);
        }
        let (pb, pa) = (
            b.animator_mut().unwrap().pose().to_vec(),
            a.animator_mut().unwrap().pose().to_vec(),
        );
        assert!(pb == pa, "frame {f}: poses differ");
        assert!(b.active() == a.active(), "frame {f}: node activity differs");
        assert!(b.locals() == a.locals(), "frame {f}: local transforms differ");
        let (qb, qa) = (
            b.animator_mut().unwrap().params.clone(),
            a.animator_mut().unwrap().params.clone(),
        );
        assert_eq!(qb[..n], qa[..n], "frame {f}: parameters differ");
    }
}
