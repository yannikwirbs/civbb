//! What a world's scripts change on renderers, materials, meshes, blendshapes and colliders, as the client shows it
//! (ADR 0296).

use civbb_client::controls::Controls;
use civbb_client::frame::Runtime;
use civbb_format::hierarchy::Hierarchy;
use civbb_format::math::Vec3;
use civbb_format::mesh::BlendShape;
use civbb_format::world::{Asset, MaterialName, ScriptObject, Scripts as Listed, StartValue, World};
use civbb_format::{BlobId, Document, Role};
use civbb_script_host::{Kind, Limits, Property};

use crate::scripts::{
    DT, HELD, WALL, close, module, node, point, press, runtime, scripted, scripts, settle, until, walk_on,
};

/// The handle of the asset at `index` of a world's list.
pub(crate) fn asset(index: u32) -> i32 {
    (1 << 30) + index as i32 + 1
}

/// The corpus world's ground on its root, a mesh of the quad [`WALL`] on each of the nodes at `places`, numbered from
/// 1, and a second material. Each quad has its own number of submeshes, two.
pub(crate) fn quads(places: &[Vec3]) -> Document {
    let mut document = civbb_corpus::world();
    let mut all = vec![document.hierarchy.nodes[0].clone()];
    all.extend(places.iter().map(|&at| node(at, 0)));
    document.hierarchy = Hierarchy { nodes: all };
    document.meshes.truncate(1);
    let mut second = document.materials[0].clone();
    second.name = "second".into();
    document.materials.push(second);
    for i in 1..=places.len() as u32 {
        let mut quad = document.meshes[0].clone();
        quad.node = i;
        quad.positions = WALL.to_vec();
        document.meshes.push(quad);
    }
    document
}

/// `document` as a world whose scripts find `objects` (node, components and start values) and `assets`, run by `wasm`.
fn listed(document: Document, assets: Vec<Asset>, objects: Vec<ScriptObject>, wasm: Vec<u8>) -> Runtime {
    named(document, assets, objects, Vec::new(), wasm)
}

/// As [`listed`], with these names of material values.
pub(crate) fn named(
    mut document: Document,
    assets: Vec<Asset>,
    objects: Vec<ScriptObject>,
    names: Vec<MaterialName>,
    wasm: Vec<u8>,
) -> Runtime {
    let mut scripts_of = Listed::new(BlobId::of(&wasm));
    (scripts_of.assets, scripts_of.objects, scripts_of.names) = (assets, objects, names);
    document.role = Role::World(World {
        scripts: Some(scripts_of),
        ..World::default()
    });
    let mut runtime = runtime(&scripted(document, wasm, Limits::default()));
    until(&mut runtime, DT, |r| scripts(r).ready());
    runtime
}

pub(crate) fn object(node: u32, kinds: &[Kind], values: &[(Property, StartValue)]) -> ScriptObject {
    ScriptObject {
        node,
        kinds: kinds.iter().fold(0, |mask, k| mask | k.bit()),
        values: values.iter().map(|(p, v)| (*p as u32, v.clone())).collect(),
    }
}

/// An update that does `then` while the E key is held and `other` while it isn't.
pub(crate) fn keyed(imports: &[&str], then: &str, other: &str) -> Vec<u8> {
    let body = format!(
        r#"(func (export "update") (if (i32.and (call $key (i32.const 101)) (i32.const 1))
             (then {then}) (else {other})))"#
    );
    module(&[&["key"], imports].concat(), &body)
}

pub(crate) fn hold(runtime: &mut Runtime, held: bool) {
    runtime.world.resource_mut::<Controls>().set(101, held);
}

#[test]
fn a_script_finds_the_components_of_its_object() {
    // Node 2 (handle 3) goes to what it found: the component, the asset and the weights.
    let body = format!(
        r#"(func (export "update")
             (call $set_local_position (i32.const 3)
               (f32.convert_i32_s (call $component (i32.const 2) (i32.const {})))
               (f32.convert_i32_s (i32.sub (call $get_asset (i32.const 2) (i32.const {})) (i32.const {})))
               (call $blend_shape (i32.const 2) (i32.const 0))))"#,
        Kind::MeshFilter.bit(),
        Property::SharedMesh as u32,
        1 << 30,
    );
    let wasm = module(&["component", "get_asset", "blend_shape", "set_local_position"], &body);
    let mut document = quads(&[[0.0; 3], [0.0; 3]]);
    document.meshes[1].blend_shapes = vec![BlendShape {
        name: "open".into(),
        default_weight: 0.25,
        deltas: Vec::new(),
    }];
    let kinds = [Kind::MeshFilter, Kind::SkinnedMeshRenderer];
    let found = object(1, &kinds, &[(Property::SharedMesh, StartValue::Asset(1))]);
    let assets = vec![Asset::Material(0), Asset::Mesh(1)];
    let mut runtime = listed(document, assets, vec![found], wasm);
    // Unity's x is our -x.
    until(&mut runtime, DT, |r| close(point(r, 2, [0.0; 3]), [-2.0, 2.0, 25.0]));
}

#[test]
fn a_renderer_switched_off_is_not_drawn_but_still_blocks() {
    let set = |on| format!("(call $set_number (i32.const 2) (i32.const 0) (f32.const {on}))");
    let wasm = keyed(&["set_number"], &set(0), &set(1));
    let wall = object(1, &[Kind::MeshRenderer], &[]);
    let mut runtime = listed(quads(&[[0.0, 0.0, 1.5]]), Vec::new(), vec![wall], wasm);
    settle(&mut runtime);
    assert_eq!(runtime.islands()[0].drawn(), [true, true]);
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| r.islands()[0].drawn() == [true, false]);
    let z = walk_on(&mut runtime);
    assert!((z - HELD).abs() < 1e-2, "{z}");
    hold(&mut runtime, false);
    until(&mut runtime, DT, |r| r.islands()[0].drawn() == [true, true]);
}

/// The materials the submeshes of `mesh` of `document` draw with.
pub(crate) fn materials(runtime: &Runtime, document: &Document, mesh: usize) -> Vec<u32> {
    let mut out = Vec::new();
    runtime.islands()[0].submesh_materials(document, mesh as u32, &mut out);
    if out.is_empty() {
        out.extend(document.meshes[mesh].submeshes.iter().map(|s| s.material));
    }
    out
}

#[test]
fn a_script_gives_a_renderer_another_material() {
    let set = |a| format!("(call $set_asset (i32.const 2) (i32.const 15) (i32.const {a}))");
    let wasm = keyed(&["set_asset"], &set(asset(1)), &set(asset(0)));
    let mut document = quads(&[[0.0; 3]]);
    let half = {
        let mesh = &mut document.meshes[1];
        let mut half = mesh.submeshes[0];
        half.index_count = 3;
        mesh.submeshes = vec![half, half];
        mesh.submeshes[1].first_index = 3;
        half.material
    };
    assert_eq!(half, 0);
    let wall = object(1, &[Kind::MeshRenderer], &[]);
    let assets = vec![Asset::Material(0), Asset::Material(1)];
    let drawn = document.clone();
    let mut runtime = listed(document, assets, vec![wall], wasm);
    assert_eq!(materials(&runtime, &drawn, 1), [0, 0]);
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| materials(r, &drawn, 1) == [1, 0]);
    assert!(runtime.islands()[0].drawn().iter().all(|&d| d));
    hold(&mut runtime, false);
    until(&mut runtime, DT, |r| materials(r, &drawn, 1) == [0, 0]);
    // With no material the renderer isn't drawn.
    let wasm = keyed(&["set_asset"], &set(0), "");
    let wall = object(1, &[Kind::MeshRenderer], &[]);
    let mut runtime = listed(drawn, Vec::new(), vec![wall], wasm);
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| r.islands()[0].drawn() == [true, false]);
}

/// What the render thread is given as the place of `mesh`; `None` where it isn't drawn.
fn shown_at(runtime: &mut Runtime, mesh: usize) -> Option<Vec3> {
    runtime.step(DT);
    let snapshot = runtime.world.resource::<civbb_client::extract::Snapshot>();
    let joints = snapshot.islands[0].joints[mesh].as_ref()?;
    Some([joints[0][12], joints[0][13], joints[0][14]])
}

/// Two quads, 1 to the left and right, whose `MeshFilter`s name their own meshes, run by `wasm`.
fn pair(wasm: Vec<u8>) -> Runtime {
    let objects = (1..=2).map(|n| {
        let start = [(Property::SharedMesh, StartValue::Asset(n - 1))];
        object(n, &[Kind::MeshFilter], &start)
    });
    let assets = vec![Asset::Mesh(1), Asset::Mesh(2)];
    let mut runtime = listed(quads(&[LEFT, RIGHT]), assets, objects.collect(), wasm);
    runtime.extract_to_snapshot();
    runtime
}

const LEFT: Vec3 = [-1.0, 0.0, 0.0];
const RIGHT: Vec3 = [1.0, 0.0, 0.0];

/// Gives the objects of handles 2 and 3 these meshes.
fn meshes(a: i32, b: i32) -> String {
    format!(
        "(call $set_asset (i32.const 2) (i32.const 16) (i32.const {a}))
         (call $set_asset (i32.const 3) (i32.const 16) (i32.const {b}))"
    )
}

#[test]
fn a_script_gives_an_object_another_mesh() {
    let wasm = keyed(&["set_asset"], &meshes(asset(1), asset(0)), &meshes(asset(0), asset(1)));
    let mut runtime = pair(wasm);
    assert_eq!(shown_at(&mut runtime, 1), Some(LEFT));
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| r.islands()[0].place_of(1) == Some(2));
    assert_eq!(shown_at(&mut runtime, 1), Some(RIGHT));
    assert_eq!(shown_at(&mut runtime, 2), Some(LEFT));
    hold(&mut runtime, false);
    until(&mut runtime, DT, |r| r.islands()[0].place_of(1) == Some(1));
    assert_eq!(shown_at(&mut runtime, 1), Some(LEFT));
    assert_eq!(shown_at(&mut runtime, 2), Some(RIGHT));
    assert!(scripts(&runtime).unshown().is_empty());
}

#[test]
fn a_mesh_two_objects_want_is_drawn_at_one() {
    let wasm = keyed(&["set_asset"], &meshes(asset(0), asset(0)), "");
    let mut runtime = pair(wasm);
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| !scripts(r).unshown().is_empty());
    settle(&mut runtime);
    assert_eq!(scripts(&runtime).unshown(), ["a mesh two objects want"]);
    assert_eq!(shown_at(&mut runtime, 1), Some(LEFT));
    assert_eq!(shown_at(&mut runtime, 2), None);
    assert_eq!(scripts(&runtime).trouble(), None);
}

#[test]
fn a_blend_shape_follows_the_script() {
    // Node 2 (handle 3) shows what the script reads of the shape nobody writes.
    let body = r#"(func (export "update")
        (call $set_local_position (i32.const 3) (f32.const 0) (call $blend_shape (i32.const 2) (i32.const 1)) (f32.const 0))
        (if (i32.and (call $key (i32.const 101)) (i32.const 1)) (then
          (call $set_blend_shape (i32.const 2) (i32.const 0) (f32.const 50))
          (call $set_blend_shape (i32.const 2) (i32.const 9) (f32.const 50)))))"#;
    let imports = ["key", "blend_shape", "set_blend_shape", "set_local_position"];
    let mut document = quads(&[[0.0; 3], [0.0; 3]]);
    let shape = |w| BlendShape {
        name: "shape".into(),
        default_weight: w,
        deltas: Vec::new(),
    };
    document.meshes[1].blend_shapes = vec![shape(0.25), shape(0.75)];
    let skinned = object(1, &[Kind::SkinnedMeshRenderer], &[]);
    let mut runtime = listed(document, Vec::new(), vec![skinned], module(&imports, body));
    let weights = |r: &Runtime| {
        let mut out = Vec::new();
        r.islands()[0].shape_weights(&mut out);
        out[1].clone()
    };
    until(&mut runtime, DT, |r| close(point(r, 2, [0.0; 3]), [0.0, 75.0, 0.0]));
    assert_eq!(weights(&runtime), [0.25, 0.75]);
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| weights(r) == [0.5, 0.75]);
}

/// The wall on node 1, 1.5 m ahead, with a box collider that starts with `values`, and a second object without one.
fn walled(values: &[(Property, StartValue)], wasm: Vec<u8>) -> Runtime {
    let wall = object(1, &[Kind::MeshRenderer, Kind::BoxCollider], values);
    listed(quads(&[[0.0, 0.0, 1.5]]), Vec::new(), vec![wall], wasm)
}

/// Sets `property` of the wall to `held` while the E key is held, else to `free`.
fn collider(property: Property, held: u32, free: u32) -> Vec<u8> {
    let set = |v| {
        format!(
            "(call $set_number (i32.const 2) (i32.const {}) (f32.const {v}))",
            property as u32
        )
    };
    keyed(&["set_number"], &set(held), &set(free))
}

fn blocks_then_lets_through_then_blocks(mut runtime: Runtime) {
    settle(&mut runtime);
    let z = walk_on(&mut runtime);
    assert!((z - HELD).abs() < 1e-2, "{z}");
    press(&mut runtime, 101, true);
    settle(&mut runtime);
    let z = walk_on(&mut runtime);
    assert!(z > 2.5, "{z}");
    assert!(runtime.islands()[0].drawn().iter().all(|&d| d));
    press(&mut runtime, 101, false);
    settle(&mut runtime);
    let z = walk_on(&mut runtime);
    assert!((z - HELD).abs() < 1e-2, "{z}");
}

#[test]
fn a_collider_switched_off_lets_the_player_through() {
    blocks_then_lets_through_then_blocks(walled(&[], collider(Property::ColliderEnabled, 0, 1)));
}

#[test]
fn a_trigger_does_not_block() {
    blocks_then_lets_through_then_blocks(walled(&[], collider(Property::ColliderIsTrigger, 1, 0)));
    // A trigger from the start, and one no more.
    let start = [(Property::ColliderIsTrigger, StartValue::Number(1.0))];
    let body = keyed(
        &["set_number"],
        "(call $set_number (i32.const 2) (i32.const 2) (f32.const 0))",
        "",
    );
    let mut runtime = walled(&start, body);
    let z = walk_on(&mut runtime);
    assert!(z > 2.5, "{z}");
    press(&mut runtime, 101, true);
    settle(&mut runtime);
    let z = walk_on(&mut runtime);
    assert!((z - HELD).abs() < 1e-2, "{z}");
}

#[test]
fn what_cannot_be_shown_is_said_once() {
    let body = format!(
        r#"(global $n (mut f32) (f32.const 0))
        (func (export "update")
          (global.set $n (f32.add (global.get $n) (f32.const 1)))
          (call $set_number (i32.const 2) (i32.const {}) (global.get $n))
          (call $set_number (i32.const 2) (i32.const {}) (global.get $n))
          (call $set_number (i32.const 2) (i32.const {}) (global.get $n))
          (call $set_local_position (i32.const 2) (f32.const 0) (global.get $n) (f32.const 0)))"#,
        Property::SphereRadius as u32,
        Property::RigidbodyIsKinematic as u32,
        Property::AudioVolume as u32,
    );
    let wasm = module(&["set_number", "set_local_position"], &body);
    let kinds = [Kind::SphereCollider, Kind::Rigidbody, Kind::AudioSource];
    let all = object(1, &kinds, &[]);
    let mut runtime = listed(quads(&[[0.0; 3]]), Vec::new(), vec![all], wasm);
    until(&mut runtime, DT, |r| point(r, 1, [0.0; 3])[1] > 3.0);
    assert_eq!(
        scripts(&runtime).unshown(),
        [
            "a sphere collider's radius",
            "a rigidbody",
            "an audio source the world came without"
        ]
    );
    assert_eq!(scripts(&runtime).trouble(), None);
}

#[test]
fn a_mesh_only_the_list_names_is_shown_where_a_script_puts_it() {
    let wasm = keyed(
        &["set_asset"],
        &format!(
            "(call $set_asset (i32.const 2) (i32.const 16) (i32.const {}))",
            asset(1)
        ),
        "",
    );
    let mut document = quads(&[LEFT, RIGHT]);
    // As the exporter leaves it (ADR 0294): on a node that is off and none of the scripts' objects.
    document.hierarchy.nodes[2].active = false;
    let start = [(Property::SharedMesh, StartValue::Asset(0))];
    let objects = vec![object(1, &[Kind::MeshFilter], &start)];
    let mut runtime = listed(document, vec![Asset::Mesh(1), Asset::Mesh(2)], objects, wasm);
    runtime.extract_to_snapshot();
    assert_eq!(shown_at(&mut runtime, 1), Some(LEFT));
    assert_eq!(shown_at(&mut runtime, 2), None);
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| r.islands()[0].place_of(2) == Some(1));
    assert_eq!(shown_at(&mut runtime, 1), None);
    assert_eq!(shown_at(&mut runtime, 2), Some(LEFT));
    assert!(scripts(&runtime).unshown().is_empty());
}
