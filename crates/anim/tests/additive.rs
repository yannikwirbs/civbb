//! Additive layer groups (ADR 0197) where the golden cases cannot look: the rest pose's height and material slots.

use civbb_anim::{Controller, Instance, Target, muscle};
use civbb_format::Document;
use civbb_format::animator::Target as CurveTarget;
use civbb_format::animator::*;

/// An override group playing clip 0 below an additive one at `weight` playing clip 1; the first slot of `target`.
fn play(doc: &mut Document, clips: [Vec<(CurveTarget, f32)>; 2], weight: f32, target: Target) -> f32 {
    doc.clips = (clips.into_iter())
        .map(|curves| Clip {
            name: String::new(),
            length: 1.0,
            looping: false,
            root: None,
            reference_time: 0.0,
            curves: (curves.into_iter())
                .map(|(target, value)| Curve {
                    target,
                    keys: vec![Key {
                        time: 0.0,
                        value,
                        in_tangent: 0.0,
                        out_tangent: 0.0,
                    }],
                })
                .collect(),
        })
        .collect();
    let group = |name: &str, weight, blending| LayerGroup {
        name: name.into(),
        weight,
        blending,
    };
    let layer = |i| Layer {
        name: String::new(),
        group: i,
        weight: 1.0,
        blending: LayerBlending::Override,
        mask: None,
        state_machine: StateMachine {
            states: vec![State {
                name: String::new(),
                motion: Some(Motion::Clip { clip: i }),
                speed: 1.0,
                speed_param: None,
                cycle_offset: 0.0,
                cycle_offset_param: None,
                time_param: None,
                unwritten: Unwritten::Rest,
                mirror: false,
                mirror_param: None,
                transitions: Vec::new(),
                actions: Vec::new(),
            }],
            default_state: 0,
            entry_transitions: Vec::new(),
            any_state_transitions: Vec::new(),
            junctions: Vec::new(),
        },
    };
    doc.animator = Some(Animator {
        groups: vec![
            group("Base", 1.0, LayerBlending::Override),
            group("Additive", weight, LayerBlending::Additive),
        ],
        layers: vec![layer(0), layer(1)],
    });
    let c = Controller::new(doc).expect("an animator");
    assert!(c.bound.unbound.is_empty(), "{:?}", c.bound.unbound);
    let mut i = Instance::new(&c, true);
    i.update(&c, 0.1);
    let slot = c.bound.bindings.targets.iter().position(|t| *t == target);
    i.pose()[slot.expect("a slot")]
}

/// A layer with muscles writes the rest pose's body pose where its clips have none (ADR 0194): added to the groups
/// below, that would lift the avatar by its own height.
#[test]
fn muscles_in_an_additive_group_leave_the_body_where_it_is() {
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    let hierarchy = doc.hierarchy.clone();
    let humanoid = doc.avatar_mut().and_then(|r| r.humanoid.as_mut()).expect("a humanoid");
    humanoid.muscle_frames = civbb_anim::frames::derive(&hierarchy, humanoid);
    let arm = CurveTarget::Humanoid {
        property: muscle::property(muscle::find("Left Arm Down-Up").expect("a muscle")),
    };
    let height = CurveTarget::Humanoid {
        property: HumanoidProperty::Body { component: 1 },
    };
    let below = vec![(arm.clone(), 0.1), (height, 0.7)];
    let y = play(&mut doc, [below, vec![(arm, 0.2)]], 1.0, Target::Body(1));
    assert_eq!(y, 0.7);
}

/// A slot holds a material's index, which must not be added: Unity replaces the material, and shows the renderer's own up
/// to half the weight (recorded, ADR 0205).
#[test]
fn a_material_in_an_additive_group_replaces_the_one_below() {
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    let more = doc.materials[0].clone();
    doc.materials.resize(4, more);
    let slot = CurveTarget::Mesh {
        mesh: 0,
        property: MeshProperty::MaterialSlot { submesh: 0 },
    };
    for (weight, material) in [(1.0, 1.0), (0.4, 0.0)] {
        let clips = [vec![(slot.clone(), 2.0)], vec![(slot.clone(), 1.0)]];
        assert_eq!(play(&mut doc, clips, weight, Target::MaterialSlot(0, 0)), material);
    }
}
