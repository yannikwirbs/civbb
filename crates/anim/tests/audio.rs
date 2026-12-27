//! Audio events of the animator (ADR 0162): when states enter and exit, as recorded in Unity, and which clip and
//! settings an action picks.

use civbb_anim::action::{AudioEvent, Setting};
use civbb_anim::{Controller, Instance};
use civbb_format::animator::*;
use civbb_format::audio::*;
use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::math::Transform;
use civbb_format::state::{Entry, EntryKind, StateTable};
use civbb_format::{BlobId, Document};

const DT: f32 = 1.0 / 60.0;

/// Plays `source` on entry and stops it on exit.
fn on_off(source: u32) -> AudioAction {
    AudioAction {
        source,
        clip: None,
        volume: None,
        pitch: None,
        looping: None,
        stop_on_enter: false,
        play_on_enter: true,
        delay: 0.0,
        stop_on_exit: true,
        play_on_exit: false,
    }
}

fn state(action: AudioAction, transitions: Vec<Transition>) -> State {
    State {
        name: String::new(),
        motion: None,
        speed: 1.0,
        speed_param: None,
        cycle_offset: 0.0,
        cycle_offset_param: None,
        time_param: None,
        unwritten: Unwritten::Hold,
        mirror: false,
        mirror_param: None,
        transitions,
        actions: vec![Action::Audio(action)],
    }
}

/// To state `to` over `duration` seconds when trigger `param` is set.
fn on(param: u32, to: u32, duration: f32, interruption: InterruptionSource) -> Transition {
    Transition {
        dest: TransitionDest::State { state: to },
        conditions: vec![Condition {
            param,
            mode: ConditionMode::If,
            threshold: 0.0,
        }],
        has_exit_time: false,
        exit_time: 0.0,
        fixed_duration: true,
        duration,
        offset: 0.0,
        interruption,
        ordered_interruption: true,
        can_transition_to_self: true,
    }
}

/// One layer of `states`, five sources and five clips.
fn controller(entries: Vec<Entry>, states: Vec<State>) -> Controller {
    let source = AudioSource {
        enabled: true,
        node: 0,
        clip: Some(0),
        play_on_active: false,
        looping: false,
        volume: 1.0,
        pitch: 1.0,
        spatial_blend: 1.0,
        rolloff: Rolloff::Logarithmic,
        min_distance: 1.0,
        max_distance: 10.0,
        doppler: 1.0,
    };
    let clip = AudioClip {
        name: String::new(),
        format: ClipFormat::Opus,
        blob: BlobId([0; 32]),
    };
    let doc = Document {
        state: StateTable { entries },
        hierarchy: Hierarchy {
            nodes: vec![Node {
                name: "Root".into(),
                parent: None,
                rest: Transform::IDENTITY,
                active: true,
            }],
        },
        audio: Audio {
            clips: vec![clip; 5],
            sources: vec![source; 5],
        },
        animator: Some(Animator {
            groups: vec![LayerGroup {
                name: "FX".into(),
                weight: 1.0,
                blending: LayerBlending::Override,
            }],
            layers: vec![Layer {
                name: String::new(),
                group: 0,
                weight: 1.0,
                blending: LayerBlending::Override,
                mask: None,
                state_machine: StateMachine {
                    states,
                    default_state: 0,
                    entry_transitions: Vec::new(),
                    any_state_transitions: Vec::new(),
                    junctions: Vec::new(),
                },
            }],
        }),
        ..Document::default()
    };
    civbb_format::validate(&doc, &Default::default(), |_| true).unwrap();
    Controller::new(&doc).unwrap()
}

fn trigger(name: &str) -> Entry {
    Entry::new(name, EntryKind::Trigger, 0.0)
}

/// Unity 2022.3.22f1's `OnStateEnter` and `OnStateExit` for this controller, stepped the same way: a state exits when
/// the cross-fade out of it ends, or at once when an interruption gives up the fade into it; without a cross-fade it
/// exits before the next one enters.
#[test]
fn states_enter_and_exit_as_in_unity() {
    use InterruptionSource::{Destination, None as Never};
    let names = ["ab", "bc", "cd", "de", "ee"];
    let c = controller(
        names.map(trigger).to_vec(),
        vec![
            state(on_off(0), vec![on(0, 1, 0.1, Never)]),
            state(on_off(1), vec![on(1, 2, 0.0, Never)]),
            state(on_off(2), vec![on(2, 3, 0.2, Destination)]),
            state(on_off(3), vec![on(3, 4, 0.1, Never)]),
            state(on_off(4), vec![on(4, 4, 0.05, Never)]),
        ],
    );
    let mut i = Instance::new(&c, true);
    let capacity = i.audio.capacity();
    let mut log = Vec::new();
    for frame in 1..60 {
        if let Some(p) = [5, 20, 25, 30, 45].iter().position(|&f| f == frame) {
            i.params[p] = 1.0;
        }
        i.update(&c, DT);
        for e in &i.audio {
            assert_ne!(e.stop, e.play.is_some());
            let what = if e.stop { "exit" } else { "enter" };
            log.push(format!(
                "{frame}: {what} {}",
                ["A", "B", "C", "D", "E"][e.source as usize]
            ));
        }
    }
    assert_eq!(
        log,
        [
            "1: enter A",
            "5: enter B",
            "11: exit A",
            "20: exit B",
            "20: enter C",
            "25: enter D",
            "30: exit D",
            "30: enter E",
            "36: exit C",
            "45: enter E",
            "48: exit E",
        ]
    );
    assert_eq!(i.audio.capacity(), capacity, "an update grew the event list");
}

/// The events of entering a one-state layer `n` times; entry 0 holds 0, 1, 2, ... at each entry.
fn entries(action: AudioAction, n: usize) -> Vec<AudioEvent> {
    let kinds = vec![Entry::new("pick", EntryKind::Float, 0.0), trigger("again")];
    let c = controller(
        kinds,
        vec![state(action, vec![on(1, 0, 0.0, InterruptionSource::None)])],
    );
    let mut i = Instance::new(&c, false);
    (0..n)
        .map(|k| {
            i.params[0] = k as f32;
            // The first update enters the start state; the transition enters it again in each later one.
            i.params[1] = if k == 0 { 0.0 } else { 1.0 };
            i.update(&c, DT);
            assert_eq!(i.audio.len(), 1, "{:?}", i.audio);
            i.audio[0]
        })
        .collect()
}

fn choosing(order: ClipOrder) -> AudioAction {
    AudioAction {
        clip: Some(ClipChoice {
            clips: vec![4, 2, 3],
            order,
            if_stopped: true,
        }),
        stop_on_exit: false,
        ..on_off(1)
    }
}

#[test]
fn clips_are_picked_in_the_stated_order() {
    let picks = |order, n| -> Vec<Option<u32>> {
        let events = entries(choosing(order), n);
        for e in &events {
            assert_eq!(e.play.is_some(), e.clip.is_some(), "plays exactly what it picked");
        }
        events.iter().map(|e| e.clip.map(|c| c.value)).collect()
    };
    assert_eq!(picks(ClipOrder::Cycle, 5), [4, 2, 3, 4, 2].map(Some));
    assert_eq!(
        picks(ClipOrder::Entry { entry: 0 }, 5),
        [Some(4), Some(2), Some(3), None, None]
    );
    let random = picks(ClipOrder::Random, 300);
    let count = |v: &[Option<u32>], c| v.iter().filter(|&&x| x == Some(c)).count();
    assert!([4, 2, 3].iter().all(|&c| (70..130).contains(&count(&random, c))));
    assert!(random.windows(2).any(|w| w[0] == w[1]));
    let varied = picks(ClipOrder::RandomNoRepeat, 300);
    assert!([4, 2, 3].iter().all(|&c| (70..130).contains(&count(&varied, c))));
    assert!(varied.windows(2).all(|w| w[0] != w[1]));
}

#[test]
fn settings_are_drawn_from_their_ranges() {
    let action = AudioAction {
        volume: Some(RandomRange {
            min: 0.25,
            max: 0.5,
            if_stopped: false,
        }),
        pitch: Some(RandomRange {
            min: 1.5,
            max: 1.5,
            if_stopped: true,
        }),
        looping: Some(LoopSetting {
            looping: true,
            if_stopped: true,
        }),
        stop_on_enter: true,
        delay: 2.0,
        stop_on_exit: false,
        ..on_off(1)
    };
    let events = entries(action, 100);
    let volumes: Vec<f32> = events.iter().map(|e| e.volume.unwrap().value).collect();
    assert!(volumes.iter().all(|v| (0.25..=0.5).contains(v)));
    assert!(volumes.iter().any(|&v| v < 0.3) && volumes.iter().any(|&v| v > 0.45));
    for e in &events {
        assert_eq!(
            *e,
            AudioEvent {
                source: 1,
                stop: true,
                clip: None,
                volume: e.volume.filter(|v| !v.if_stopped),
                pitch: Some(Setting {
                    value: 1.5,
                    if_stopped: true
                }),
                looping: Some(Setting {
                    value: true,
                    if_stopped: true
                }),
                play: Some(2.0),
            }
        );
    }
}
