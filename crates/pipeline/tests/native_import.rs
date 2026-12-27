//! The native `CIVBB_*` extensions (ADRs 0086, 0101): the generated corpus round-trips through them, and
//! malformed or dangling ones fail the import with the extension's name.

use base64::Engine;
use civbb_format::animator::{Action, EntryOp, PartSource, PosePart, PoseSource, Remap, Unwritten};
use civbb_format::audio::{AudioAction, AudioSource, ClipFormat, LoopSetting, RandomRange, Rolloff};
use civbb_format::state::{Entry, EntryKind, Platform};
use civbb_pipeline::gltf_import::{Limits, import};
use serde_json::{Value, json};

fn no_files(_: &str) -> Option<Vec<u8>> {
    None
}

/// A `.gltf` of one triangle on node 1 below root node 0, with one material; `f` edits the JSON first.
fn triangle(f: &dyn Fn(&mut Value)) -> Vec<u8> {
    let bin: Vec<u8> = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let data = base64::engine::general_purpose::STANDARD.encode(&bin);
    let mut doc = json!({
        "asset": {"version": "2.0"},
        "scenes": [{"nodes": [0]}],
        "nodes": [{"children": [1]}, {"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "materials": [{}],
        "buffers": [{"byteLength": bin.len(), "uri": format!("data:application/octet-stream;base64,{data}")}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0]}],
    });
    f(&mut doc);
    serde_json::to_vec(&doc).unwrap()
}

/// The native `CIVBB_*` extensions (ADRs 0086, 0101) carry everything glTF lacks: the corpus avatars import equal
/// to the original.
#[test]
fn corpus_round_trips_through_native_extensions() {
    for spec in [civbb_corpus::lean(), civbb_corpus::bloated()] {
        let mut original = civbb_corpus::generate(&spec);
        // The generator makes no muscle frames; one with distinct values checks the field travels.
        let h = original.avatar_mut().and_then(|r| r.humanoid.as_mut()).unwrap();
        h.muscle_frames.push(civbb_format::hierarchy::MuscleFrame {
            bone: h.bones[0].bone,
            pre: [0.0, 0.6, 0.0, 0.8],
            post: [0.6, 0.0, 0.0, 0.8],
            sign: [1.0, -1.0, 1.0],
            min: [-40.0, -30.0, -20.0],
            max: [40.0, 30.0, 20.0],
            twist: 1.0,
        });
        original.meshes[0].hidden = true;
        // The generator makes no actions; every kind and both unwritten rules travel.
        let states = &mut original.animator.as_mut().unwrap().layers[0].state_machine.states;
        assert!(states.iter().any(|s| s.unwritten == Unwritten::Hold), "{}", spec.name);
        states[0].unwritten = Unwritten::Rest;
        states[0].actions = vec![
            Action::Entries {
                owner_only: true,
                ops: vec![
                    EntryOp::Set { param: 0, value: 1.0 },
                    EntryOp::Copy {
                        src: 0,
                        dst: 0,
                        remap: Some(Remap {
                            from: [0.0, 1.0],
                            to: [1.0, 0.0],
                        }),
                    },
                ],
            },
            Action::PoseSource {
                parts: vec![PartSource {
                    part: PosePart::LeftHand,
                    source: PoseSource::Animation,
                }],
            },
            Action::LayerWeight {
                layer: 0,
                goal: 0.5,
                duration: 0.25,
            },
            Action::GroupWeight {
                group: 0,
                goal: 0.0,
                duration: 1.0,
            },
            Action::Locomotion { disabled: true },
            Action::Audio(AudioAction {
                source: 0,
                clip: None,
                volume: Some(RandomRange {
                    min: 0.25,
                    max: 0.5,
                    if_stopped: true,
                }),
                pitch: None,
                looping: Some(LoopSetting {
                    looping: true,
                    if_stopped: false,
                }),
                stop_on_enter: true,
                play_on_enter: true,
                delay: 1.5,
                stop_on_exit: true,
                play_on_exit: false,
            }),
        ];
        original.audio.sources.push(AudioSource {
            enabled: true,
            node: 1,
            clip: None,
            play_on_active: true,
            looping: false,
            volume: 1.0,
            pitch: 1.0,
            spatial_blend: 1.0,
            min_distance: 1.0,
            max_distance: 10.0,
            rolloff: Rolloff::Linear,
            doppler: 1.0,
        });
        // A platform value travels (ADR 0096).
        let grounded = Platform::Grounded.name();
        (original.state.entries).push(Entry::new(grounded, EntryKind::Bool, 1.0));
        assert!(
            original.hierarchy.nodes.iter().any(|n| !n.active),
            "{}: no inactive node",
            spec.name
        );
        let glb = civbb_corpus::gltf::to_source_glb(&original);
        let imported = import(&glb, &Limits::default(), no_files).unwrap_or_else(|e| panic!("{}: {e}", spec.name));
        let a = imported.avatar;
        assert_eq!(a.hierarchy.nodes, original.hierarchy.nodes, "{}", spec.name);
        assert_eq!(a.meshes, original.meshes, "{}", spec.name);
        assert_eq!(a.materials, original.materials, "{}", spec.name);
        let (r, o) = (a.avatar().unwrap(), original.avatar().unwrap());
        assert!(
            o.humanoid.is_some() && o.face.is_some(),
            "{}: no humanoid or face",
            spec.name
        );
        assert_eq!(r, o, "{}", spec.name);
        assert_eq!(a.animator, original.animator, "{}", spec.name);
        assert_eq!(a.clips, original.clips, "{}", spec.name);
        assert_eq!(a.constraints, original.constraints, "{}", spec.name);
        assert_eq!(a.dynamics, original.dynamics, "{}", spec.name);
        assert_eq!(a.contacts, original.contacts, "{}", spec.name);
        assert_eq!(a.state, original.state, "{}", spec.name);
        assert_eq!(a.audio, original.audio, "{}", spec.name);
        assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    }
}

/// `CIVBB_*` extensions are checked: a missing or newer version, malformed JSON, node indices outside the scene,
/// mesh references to nodes without a mesh and textures that do not exist fail the import with the extension's name.
#[test]
fn hostile_native_extensions_are_rejected() {
    let reject = |expected: &str, f: &dyn Fn(&mut Value)| {
        let e = import(&triangle(f), &Limits::default(), no_files).expect_err(expected);
        assert!(e.to_string().contains(expected), "expected `{expected}`, got `{e}`");
    };
    let blink = |mesh: u32| {
        let face = json!({"visemes": [], "blink": [{"mesh": mesh, "shape": 0, "weight": 1.0}]});
        json!({"version": 1, "viewpoint": [0.0, 1.5, 0.0], "face": face})
    };
    reject("CIVBB_avatar: no version", &|d| {
        d["extensions"] = json!({"CIVBB_avatar": {}})
    });
    reject("CIVBB_state: version 2, this importer reads version 1 to 1", &|d| {
        d["extensions"] = json!({"CIVBB_state": {"version": 2, "entries": []}})
    });
    reject("CIVBB_dynamics", &|d| d["extensions"] = json!({"CIVBB_dynamics": []}));
    reject("CIVBB_avatar: node 0 has no mesh", &|d| {
        d["extensions"] = json!({"CIVBB_avatar": blink(0)})
    });
    reject("CIVBB_avatar: node 5 is not in the scene", &|d| {
        d["extensions"] = json!({"CIVBB_avatar": blink(5)})
    });
    reject("CIVBB_node: node 0 has no mesh", &|d| {
        d["nodes"][0]["extensions"] = json!({"CIVBB_node": {"version": 1, "first_person": "both"}})
    });
    reject("CIVBB_node: node 0 has no mesh", &|d| {
        d["nodes"][0]["extensions"] = json!({"CIVBB_node": {"version": 1, "hidden": true}})
    });
    let toon = |f: &dyn Fn(&mut Value)| {
        let lean = civbb_corpus::generate(&civbb_corpus::lean());
        let mut toon = match &lean.materials[0].model {
            civbb_format::material::MaterialModel::Toon(t) => serde_json::to_value(t).unwrap(),
            m => panic!("corpus material {m:?}"),
        };
        toon["version"] = json!(1);
        f(&mut toon);
        json!({"CIVBB_materials_toon": toon})
    };
    reject("CIVBB_materials_toon: texture 3 does not exist", &|d| {
        d["materials"][0]["extensions"] =
            toon(&|t| t["base_color_tex"] = json!({"texture": 3, "uv_set": 0, "scale_offset": [1.0, 1.0, 0.0, 0.0]}));
    });
    reject("CIVBB_materials_toon: unknown field", &|d| {
        d["materials"][0]["extensions"] = toon(&|t| t["unknown"] = json!(1));
    });
    reject("CIVBB_node: unknown field", &|d| {
        d["nodes"][0]["extensions"] = json!({"CIVBB_node": {"version": 1, "unknown": 1}})
    });
    reject(
        "more than one of VRM, X_* and CIVBB_*",
        &|d| {
            d["extensions"] =
                json!({"CIVBB_state": {"version": 1, "entries": []}, "X_contacts": {"senders": [], "receivers": []}})
        },
    );
}

/// The format takes unit rotations only; Unity normalises what a file holds, so the importer does too. A good one keeps its
/// bits.
#[test]
fn rotations_are_normalised() {
    let imported = |rotation: [f32; 4]| {
        let gltf = triangle(&|d| {
            let volume = json!({"node": 0, "component": null, "shape": {"type": "sphere", "radius": 0.1},
                "position": [0, 0, 0], "rotation": rotation});
            let sender = json!({"volume": volume, "tags": [], "local_only": false});
            d["nodes"][1]["rotation"] = json!(rotation);
            d["extensions"] = json!({"CIVBB_contacts": {"version": 1, "senders": [sender], "receivers": []}});
        });
        let a = import(&gltf, &Limits::default(), no_files).expect("imports").avatar;
        [
            a.hierarchy.nodes[1].rest.rotation,
            a.contacts.senders[0].volume.rotation,
        ]
    };
    assert_eq!(imported([0.0, 3.0, 0.0, 4.0]), [[0.0, 0.6, 0.0, 0.8]; 2]);
    assert_eq!(imported([0.0; 4]), [[0.0, 0.0, 0.0, 1.0]; 2]);
    let good = [0.0, 0.600_01, 0.0, 0.8];
    assert_eq!(imported(good), [good; 2]);
}

/// Clips come from buffer views, two of the same bytes sharing a blob, and sources follow their nodes; a view that
/// does not exist, lies outside its buffer or holds no WAV file fails the import, as do too many clips.
#[test]
fn audio_clips_come_from_buffer_views() {
    let wav = b"RIFF\x04\0\0\0WAVE";
    let doc = |clips: Value, edit: &dyn Fn(&mut Value)| {
        triangle(&|d| {
            let uri = base64::engine::general_purpose::STANDARD.encode(wav);
            let uri = format!("data:application/octet-stream;base64,{uri}");
            let push = |list: &mut Value, v: Value| list.as_array_mut().unwrap().push(v);
            push(&mut d["buffers"], json!({"byteLength": wav.len(), "uri": uri}));
            push(&mut d["bufferViews"], json!({"buffer": 1, "byteLength": wav.len()}));
            let source = json!({
                "node": 1, "clip": 1, "play_on_active": true, "looping": true, "volume": 0.5, "pitch": 1.0,
                "spatial_blend": 1.0, "rolloff": {"type": "linear"}, "min_distance": 1.0, "max_distance": 5.0,
                "doppler": 0.0
            });
            d["extensions"] = json!({"CIVBB_audio": {"version": 1, "clips": clips, "sources": [source]}});
            edit(d);
        })
    };
    let clip = |view: u32| json!({"name": "c", "buffer_view": view, "mime_type": "audio/wav"});
    let imported = import(&doc(json!([clip(1), clip(1)]), &|_| {}), &Limits::default(), no_files).unwrap();
    let audio = &imported.avatar.audio;
    assert_eq!(audio.clips.len(), 2);
    assert_eq!(audio.clips[0], audio.clips[1]);
    assert_eq!(audio.clips[0].format, ClipFormat::Wav);
    assert_eq!(imported.blobs.get(&audio.clips[0].blob), Some(&wav.to_vec()));
    assert_eq!((audio.sources[0].node, audio.sources[0].clip), (1, Some(1)));

    let reject = |expected: &str, clips: Value, edit: &dyn Fn(&mut Value)| {
        let e = import(&doc(clips, edit), &Limits::default(), no_files).expect_err(expected);
        assert!(e.to_string().contains(expected), "expected `{expected}`, got `{e}`");
    };
    let same = |_: &mut Value| {};
    reject("CIVBB_audio: clip \"c\": not a WAV file", json!([clip(0)]), &same);
    reject("buffer view does not exist", json!([clip(9)]), &same);
    reject("CIVBB_audio", json!([clip(1), clip(1)]), &|d| {
        d["extensions"]["CIVBB_audio"]["clips"][0]["mime_type"] = json!("audio/mpeg");
    });
    reject("exceeds cap", json!(vec![clip(1); 257]), &same);
    reject("node 7 is not in the scene", json!([clip(1), clip(1)]), &|d| {
        d["extensions"]["CIVBB_audio"]["sources"][0]["node"] = json!(7);
    });
    // One clip, and the source names the second.
    reject("audio", json!([clip(1)]), &same);
}
