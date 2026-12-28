//! What a module does with components, assets, material values, texts and sounds (ADR 0291).

use civbb_script_host::{Actor, AssetKind, Deed, Frame, Host, Kind, Property, Scene, Stop, Target, Value};

use crate::{at, module, patient};

/// The first asset's handle; the list is [`ASSETS`].
const A: i32 = (1 << 30) + 1;
const MATERIAL: i32 = A;
const MESH: i32 = A + 1;
const TEXTURE: i32 = A + 2;
const CLIP: i32 = A + 3;
const ASSETS: [AssetKind; 4] = [
    AssetKind::Material,
    AssetKind::Mesh,
    AssetKind::Texture,
    AssetKind::Clip,
];
const ALL: u32 = (Kind::Pickup.bit() << 1) - 1;

/// An actor over object 1 with every component and object 2 with none.
fn with(wasm: &[u8], assets: &[AssetKind]) -> Actor {
    let host = Host::new(patient()).expect("a host");
    let loaded = host.load(wasm, None).expect("loads");
    let scene = Scene::new(vec![at(None, [0.0; 3]), at(None, [0.0; 3])])
        .and_then(|s| s.with_components(vec![ALL, 0], assets.to_vec()))
        .expect("a scene");
    Actor::new(&host, &loaded, scene, 1).expect("an actor")
}

/// A module whose `update` is `body`, with a local `$i` and `data` at 0.
fn updating(imports: &[&str], data: &str, body: &str) -> Vec<u8> {
    module(
        imports,
        &format!(r#"(data (i32.const 0) "{data}") (func (export "update") (local $i i32) {body})"#),
    )
}

/// An actor that has run one update without being stopped.
fn ran(imports: &[&str], data: &str, body: &str) -> Actor {
    let mut actor = with(&updating(imports, data, body), &ASSETS);
    actor.update(Frame::default());
    assert_eq!(actor.stopped(), None, "{body}");
    actor
}

fn stops(imports: &[&str], body: &str) {
    let mut actor = with(&updating(imports, r"a\00", body), &ASSETS);
    actor.update(Frame::default());
    assert!(
        matches!(actor.stopped(), Some(Stop::Call(_))),
        "{body}: {:?}",
        actor.stopped()
    );
}

fn changes(actor: &mut Actor) -> Vec<(Target, Value)> {
    actor.scene_mut().components_mut().take_changes()
}

fn get(actor: &Actor, target: Target) -> Option<Value> {
    actor.scene().components().get(&target)
}

fn set(actor: &mut Actor, target: Target, value: Value) -> bool {
    actor.scene_mut().components_mut().set(&target, value)
}

fn x(actor: &Actor) -> [f32; 3] {
    actor.scene().object(0).expect("it").local.translation
}

#[test]
fn component_gives_the_object_or_nothing() {
    let wasm = updating(
        &["component", "set_local_position"],
        "",
        "i32.const 1
         i32.const 1 i32.const 1152 call $component f32.convert_i32_s
         i32.const 1 i32.const 0 call $component f32.convert_i32_s
         i32.const 2 i32.const 4095 call $component f32.convert_i32_s
         call $set_local_position",
    );
    let host = Host::new(patient()).expect("a host");
    let loaded = host.load(&wasm, None).expect("loads");
    let objects = || vec![at(None, [9.0; 3]), at(None, [0.0; 3])];
    let kinds = vec![Kind::Rigidbody.bit(), 0];
    let scene = Scene::new(objects()).and_then(|s| s.with_components(kinds, vec![]));
    let mut actor = Actor::new(&host, &loaded, scene.expect("a scene"), 1).expect("an actor");
    actor.update(Frame::default());
    assert_eq!((actor.stopped(), x(&actor)), (None, [1.0, 0.0, 0.0]));

    for handle in [0, 3, -1, A] {
        stops(
            &["component"],
            &format!("i32.const {handle} i32.const 1 call $component drop"),
        );
    }
    let scene = || Scene::new(objects()).expect("a scene");
    assert!(scene().with_components(vec![0], vec![]).is_err());
    assert!(scene().with_components(vec![0, ALL + 1], vec![]).is_err());
}

#[test]
fn properties_have_unitys_defaults_and_keep_what_is_set() {
    // The host's own are read-only: tests/pickups.rs.
    for property in Property::ALL.into_iter().filter(|p| !p.is_hosts()) {
        let n = property as u32;
        assert_eq!(Property::from_number(n), Some(property));
        let at = format!("i32.const 1 i32.const {n}");
        // Writes back what it reads.
        let (imports, body): (&[&str], String) = match property.default() {
            Value::Number(_) => (
                &["get_number", "set_number"],
                format!("{at} {at} call $get_number call $set_number"),
            ),
            Value::Vector(_) => (
                &["get_vector", "set_vector"],
                format!("{at} {at} call $get_vector call $set_vector"),
            ),
            Value::Asset(_) => (
                &["get_asset", "set_asset"],
                format!("{at} {at} call $get_asset call $set_asset"),
            ),
            _ => (
                &["text_length", "get_text", "set_text"],
                format!("{at} i32.const 0 call $get_text {at} i32.const 0 {at} call $text_length call $set_text"),
            ),
        };
        let mut actor = ran(imports, "", &body);
        let target = Target::Property(0, property);
        assert_eq!(
            changes(&mut actor),
            [(target.clone(), property.default())],
            "{property:?}"
        );

        let value = match property.default() {
            Value::Number(d) => Value::Number(d + 2.5),
            Value::Vector(_) => Value::Vector([1.0, -2.0, 3.0]),
            Value::Asset(_) => {
                let fits = [0, 1, 3]
                    .into_iter()
                    .find(|&i| set(&mut actor, target.clone(), Value::Asset(Some(i))));
                Value::Asset(Some(fits.expect("an asset of its type")))
            }
            _ => Value::Text("kept".into()),
        };
        assert!(set(&mut actor, target.clone(), value.clone()), "{property:?}");
        assert_eq!(changes(&mut actor), []);
        actor.update(Frame::default());
        assert_eq!(actor.stopped(), None);
        assert_eq!(changes(&mut actor), [(target.clone(), value.clone())], "{property:?}");
        assert_eq!(get(&actor, target), Some(value));
        assert_eq!(get(&actor, Target::Property(1, property)), None);
    }
    assert_eq!(Property::from_number(Property::ALL.len() as u32), None);
    let defaults: Vec<f32> = Property::ALL
        .iter()
        .filter_map(|p| match p.default() {
            Value::Number(n) => Some(n),
            Value::Vector(v) => Some(v[0]),
            _ => None,
        })
        .collect();
    assert_eq!(
        defaults,
        [
            1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0
        ]
    );
}

#[test]
fn a_property_of_a_missing_component_stops_the_module() {
    let number = |object: i32, property: i32| {
        stops(
            &["get_number"],
            &format!("i32.const {object} i32.const {property} call $get_number drop"),
        );
    };
    number(2, 0);
    number(1, 25);
    number(1, -1);
    number(1, 11);
    number(MATERIAL, 0);
    stops(
        &["get_vector"],
        "i32.const 1 i32.const 0 call $get_vector drop drop drop",
    );
    stops(&["set_number"], "i32.const 1 i32.const 15 f32.const 1 call $set_number");
    stops(&["text_length"], "i32.const 1 i32.const 0 call $text_length drop");
    // A mesh for a material, past the list, and an object for an asset.
    for value in [MESH, A + 4, 1] {
        stops(
            &["set_asset"],
            &format!("i32.const 1 i32.const 15 i32.const {value} call $set_asset"),
        );
    }
    let name = "i32.const 0 i32.const 1 call $name_id drop";
    for material in [0, 1, MESH, A + 4] {
        stops(
            &["name_id", "material_number"],
            &format!("{name} i32.const {material} i32.const 1 call $material_number drop"),
        );
    }
    for number in [0, 2, -1] {
        stops(
            &["name_id", "material_number"],
            &format!("{name} i32.const {MATERIAL} i32.const {number} call $material_number drop"),
        );
    }
    stops(
        &["name_id", "set_material_asset"],
        &format!("{name} i32.const {MATERIAL} i32.const 1 i32.const {CLIP} call $set_material_asset"),
    );
    stops(
        &["name_id", "set_material_matrix"],
        &format!(
            "{name} i32.const {MATERIAL} i32.const 1 i32.const 4 f32.const 0 f32.const 0 f32.const 0 f32.const 0
             call $set_material_matrix"
        ),
    );
    stops(&["play"], "i32.const 2 call $play");
    stops(&["stop"], "i32.const 2 call $stop");
    stops(&["render_probe"], "i32.const 2 call $render_probe");
    stops(
        &["play_one_shot"],
        &format!("i32.const 2 i32.const {CLIP} f32.const 1 call $play_one_shot"),
    );
    stops(
        &["play_at"],
        &format!("i32.const {MESH} f32.const 0 f32.const 0 f32.const 0 f32.const 1 call $play_at"),
    );
}

#[test]
fn an_asset_says_its_kind() {
    let body: String = [(0, 0), (MATERIAL, 1), (MESH, 2), (TEXTURE, 3), (CLIP, 4)]
        .iter()
        .map(|(handle, kind)| {
            format!("i32.const {handle} call $asset_kind i32.const {kind} i32.ne if unreachable end ")
        })
        .collect();
    ran(&["asset_kind"], "", &body);
    // an object, past the list, the bit alone
    for handle in [1, -1, A - 1, A + 4] {
        stops(&["asset_kind"], &format!("i32.const {handle} call $asset_kind drop"));
    }
}

#[test]
fn changes_are_told_once_with_the_last_value() {
    let mut actor = ran(
        &["set_number", "set_blend_shape"],
        "",
        "(loop $l
             i32.const 1 i32.const 4 local.get $i f32.convert_i32_s call $set_number
             local.get $i i32.const 1 i32.add local.tee $i i32.const 1000 i32.lt_u br_if $l)
         i32.const 1 i32.const 7 f32.const 0.25 call $set_blend_shape
         i32.const 1 i32.const 0 f32.const 0 call $set_number
         i32.const 1 i32.const 4 f32.const 5 call $set_number",
    );
    assert_eq!(
        changes(&mut actor),
        [
            (Target::Property(0, Property::AudioVolume), Value::Number(5.0)),
            (Target::BlendShape(0, 7), Value::Number(0.25)),
            (Target::Property(0, Property::RendererEnabled), Value::Number(0.0)),
        ]
    );
    assert_eq!(changes(&mut actor), []);
    assert!(set(&mut actor, Target::BlendShape(0, 1), Value::Number(1.0)));
    assert_eq!(changes(&mut actor), []);
}

#[test]
fn material_values_go_by_name() {
    // Objects' positions carry the answers out.
    let mut actor = ran(
        &[
            "name_id",
            "material_number",
            "set_material_number",
            "material_vector",
            "set_material_vector",
            "material_asset",
            "set_material_asset",
            "set_material_matrix",
            "set_local_position",
        ],
        r"a\00b\00",
        &format!(
            "i32.const 1
             i32.const 0 i32.const 1 call $name_id f32.convert_i32_s
             i32.const 0 i32.const 1 call $name_id f32.convert_i32_s
             i32.const 2 i32.const 1 call $name_id f32.convert_i32_s
             call $set_local_position
             i32.const 2
             i32.const {MATERIAL} i32.const 1 call $material_number
             i32.const {MATERIAL} i32.const 1 call $material_asset f32.convert_i32_s
             i32.const {MATERIAL} i32.const 1 call $material_vector f32.add f32.add f32.add
             call $set_local_position
             i32.const {MATERIAL} i32.const 1 f32.const 3 call $set_material_number
             i32.const {MATERIAL} i32.const 2 f32.const 1 f32.const 2 f32.const 3 f32.const 4 call $set_material_vector"
        ),
    );
    assert_eq!(x(&actor), [1.0, 1.0, 2.0]);
    let second = actor.scene().object(1).expect("it").local.translation;
    assert_eq!(second, [0.0; 3]);
    let of = |name: &str| Target::Material(0, name.into());
    assert_eq!(
        changes(&mut actor),
        [
            (of("a"), Value::Number(3.0)),
            (of("b"), Value::Color([1.0, 2.0, 3.0, 4.0])),
        ]
    );
    // The host's side shares the names.
    assert!(set(&mut actor, of("c"), Value::Asset(Some(2))));
    assert!(!set(&mut actor, of("c"), Value::Asset(Some(1))));
    assert!(!set(&mut actor, of("c"), Value::Text("no".into())));
    assert!(!set(&mut actor, Target::Material(1, "c".into()), Value::Number(1.0)));
    assert_eq!(get(&actor, of("c")), Some(Value::Asset(Some(2))));
    assert_eq!(get(&actor, of("d")), None);

    let mut actor = ran(
        &["name_id", "set_material_asset", "material_asset", "set_material_matrix"],
        r"a\00",
        &format!(
            "i32.const 0 i32.const 1 call $name_id drop
             i32.const {MATERIAL} i32.const 1
             i32.const {MATERIAL} i32.const 1
             i32.const {MATERIAL} i32.const 1 i32.const {TEXTURE} call $set_material_asset
             call $material_asset call $set_material_asset
             i32.const 0 i32.const 2 call $name_id drop"
        ),
    );
    assert_eq!(changes(&mut actor), [(of("a"), Value::Asset(Some(2)))]);

    let column = |c: i32| {
        format!(
            "i32.const {MATERIAL} i32.const 1 i32.const {c} f32.const 1 f32.const 2 f32.const 3 f32.const {c}
             call $set_material_matrix"
        )
    };
    let body = format!("i32.const 0 i32.const 1 call $name_id drop {} {}", column(2), column(0));
    let mut actor = ran(&["name_id", "set_material_matrix"], r"a\00", &body);
    let mut matrix = [0.0; 16];
    matrix[..4].copy_from_slice(&[1.0, 2.0, 3.0, 0.0]);
    matrix[8..12].copy_from_slice(&[1.0, 2.0, 3.0, 2.0]);
    assert_eq!(changes(&mut actor), [(of("a"), Value::Matrix(matrix))]);
}

#[test]
fn the_names_and_the_values_of_materials_are_bounded() {
    // Gives 4,096 names, the two units of a counter.
    let names = "(loop $l
        i32.const 0 local.get $i i32.store
        i32.const 0 i32.const 2 call $name_id drop
        local.get $i i32.const 1 i32.add local.tee $i i32.const 4096 i32.lt_u br_if $l)";
    let mut actor = ran(
        &["name_id"],
        "",
        &format!("{names} i32.const 0 i32.const 2 call $name_id drop"),
    );
    actor.update(Frame::default());
    assert_eq!(actor.stopped(), None);
    stops(
        &["name_id"],
        &format!(
            "(local.set $i (i32.const 0)) {names} i32.const 0 i32.const 4097 i32.store i32.const 0 i32.const 2 call $name_id drop"
        ),
    );

    // 16 materials of 4,096 names are all the values there is room for.
    let body = format!(
        "{names}
         (local.set $i (i32.const 0))
         (loop $l
             local.get $i i32.const 12 i32.shr_u i32.const {A} i32.add
             local.get $i i32.const 4095 i32.and i32.const 1 i32.add
             f32.const 1 call $set_material_number
             local.get $i i32.const 1 i32.add local.tee $i i32.const 65536 i32.lt_u br_if $l)
         i32.const {last} i32.const 1 f32.const 5 call $set_material_number
         i32.const {A} i32.const 1 f32.const 7 call $set_material_number
         i32.const 1
         i32.const {last} i32.const 1 call $material_number
         i32.const {A} i32.const 1 call $material_number
         f32.const 0 call $set_local_position",
        last = A + 16
    );
    let imports = [
        "name_id",
        "set_material_number",
        "material_number",
        "set_local_position",
    ];
    let wasm = module(&imports, &format!(r#"(func (export "start") (local $i i32) {body})"#));
    let mut actor = with(&wasm, &[AssetKind::Material; 17]);
    actor.start(Frame::default());
    assert_eq!(actor.stopped(), None);
    assert_eq!(x(&actor), [0.0, 7.0, 0.0]);
    assert_eq!(changes(&mut actor).len(), 65_536);
}

#[test]
fn text_goes_both_ways() {
    let text = Target::Property(0, Property::Text);
    // "h", then U+1F600 as its two units, then a lone surrogate.
    let mut actor = ran(
        &["set_text"],
        r"h\00\3d\d8\00\de\00\d8",
        "i32.const 1 i32.const 18 i32.const 0 i32.const 4 call $set_text",
    );
    let value = Value::Text("h\u{1F600}\u{FFFD}".into());
    assert_eq!(changes(&mut actor), [(text.clone(), value)]);

    let body = "i32.const 1 i32.const 18 i32.const 100 call $get_text
        i32.const 100 i32.const 1 i32.const 18 call $text_length call $log";
    let mut actor = ran(&["text_length", "get_text", "log"], "", body);
    assert!(set(&mut actor, text.clone(), Value::Text("a\u{1F600}b".into())));
    actor.take_log();
    actor.update(Frame::default());
    assert_eq!(actor.take_log().lines, ["a\u{1F600}b"]);

    let long = |n| Value::Text("x".repeat(n));
    assert!(set(&mut actor, text.clone(), long(16_384)));
    assert!(!set(&mut actor, text.clone(), long(16_385)));

    ran(
        &["set_text"],
        "",
        "i32.const 1 i32.const 18 i32.const 0 i32.const 16384 call $set_text",
    );
    stops(
        &["set_text"],
        "i32.const 1 i32.const 18 i32.const 0 i32.const 16385 call $set_text",
    );
    stops(
        &["set_text"],
        "i32.const 1 i32.const 18 i32.const 65534 i32.const 2 call $set_text",
    );
    for target in [1, 65534, 65536, -2] {
        let wasm = updating(
            &["get_text"],
            "",
            &format!("i32.const 1 i32.const 18 i32.const {target} call $get_text"),
        );
        let mut actor = with(&wasm, &ASSETS);
        assert!(set(&mut actor, text.clone(), Value::Text("ab".into())));
        actor.update(Frame::default());
        assert!(matches!(actor.stopped(), Some(Stop::Call(_))), "{target}");
    }
}

#[test]
fn deeds_are_listed_and_counted() {
    let at = |clip: i32, x: &str, volume: &str| {
        format!("i32.const {clip} f32.const {x} f32.const 2 f32.const 3 f32.const {volume} call $play_at")
    };
    let shot = |clip: i32, volume: &str| format!("i32.const 1 i32.const {clip} f32.const {volume} call $play_one_shot");
    let body = [
        "i32.const 1 call $play i32.const 1 call $stop".into(),
        shot(CLIP, "0.5"),
        at(CLIP, "1", "0.25"),
        "i32.const 1 call $render_probe".into(),
        // None of these is kept.
        shot(0, "1"),
        shot(CLIP, "nan"),
        at(0, "1", "1"),
        at(CLIP, "inf", "1"),
        at(CLIP, "1", "nan"),
    ]
    .join(" ");
    let imports = ["play", "stop", "play_one_shot", "play_at", "render_probe"];
    let mut actor = ran(&imports, "", &body);
    let deeds = actor.scene_mut().components_mut().take_deeds();
    assert_eq!(
        deeds.list,
        [
            Deed::Play(0),
            Deed::Stop(0),
            Deed::OneShot {
                object: 0,
                clip: 3,
                volume: 0.5
            },
            Deed::PlayAt {
                clip: 3,
                at: [1.0, 2.0, 3.0],
                volume: 0.25
            },
            Deed::RenderProbe(0),
        ]
    );
    assert_eq!(deeds.dropped, 0);

    let body = "(loop $l i32.const 1 call $play
        local.get $i i32.const 1 i32.add local.tee $i i32.const 300 i32.lt_u br_if $l)";
    let mut actor = ran(&["play"], "", body);
    let deeds = actor.scene_mut().components_mut().take_deeds();
    assert_eq!((deeds.list.len(), deeds.dropped), (256, 44));
    assert_eq!(actor.scene_mut().components_mut().take_deeds(), Default::default());
}

#[test]
fn values_that_are_not_finite_are_ignored() {
    let body = format!(
        "i32.const 0 i32.const 1 call $name_id drop
         i32.const 1 i32.const 4 f32.const nan call $set_number
         i32.const 1 i32.const 11 f32.const 0 f32.const inf f32.const 0 call $set_vector
         i32.const 1 i32.const 0 f32.const -inf call $set_blend_shape
         i32.const {MATERIAL} i32.const 1 f32.const nan call $set_material_number
         i32.const {MATERIAL} i32.const 1 f32.const 0 f32.const 0 f32.const 0 f32.const inf call $set_material_vector
         i32.const {MATERIAL} i32.const 1 i32.const 0 f32.const nan f32.const 0 f32.const 0 f32.const 0
         call $set_material_matrix"
    );
    let imports = [
        "name_id",
        "set_number",
        "set_vector",
        "set_blend_shape",
        "set_material_number",
        "set_material_vector",
        "set_material_matrix",
    ];
    let mut actor = ran(&imports, r"a\00", &body);
    assert_eq!(changes(&mut actor), []);
    let volume = Target::Property(0, Property::AudioVolume);
    assert!(!set(&mut actor, volume.clone(), Value::Number(f32::NAN)));
    assert_eq!(get(&actor, volume), Some(Value::Number(1.0)));
}

#[test]
fn blend_shapes() {
    let mut actor = ran(
        &["blend_shape", "set_blend_shape", "set_local_position"],
        "",
        "i32.const 1 i32.const 1024 f32.const 1 call $set_blend_shape
         i32.const 1 i32.const -1 f32.const 1 call $set_blend_shape
         i32.const 1 i32.const 1023 f32.const 2 call $set_blend_shape
         i32.const 1
         i32.const 1 i32.const 1024 call $blend_shape
         i32.const 1 i32.const -1 call $blend_shape
         i32.const 1 i32.const 1023 call $blend_shape
         call $set_local_position",
    );
    assert_eq!(x(&actor), [0.0, 0.0, 2.0]);
    assert_eq!(changes(&mut actor), [(Target::BlendShape(0, 1023), Value::Number(2.0))]);
    assert_eq!(get(&actor, Target::BlendShape(0, 0)), Some(Value::Number(0.0)));
    assert!(!set(&mut actor, Target::BlendShape(0, 1024), Value::Number(1.0)));
    assert_eq!(get(&actor, Target::BlendShape(1, 0)), None);
    stops(&["blend_shape"], "i32.const 2 i32.const 0 call $blend_shape drop");
}
