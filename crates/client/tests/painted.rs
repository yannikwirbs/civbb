//! The material values a world's scripts set, as the client shows them (ADR 0311).

use civbb_client::extract::Snapshot;
use civbb_client::frame::Runtime;
use civbb_format::material::{ColorSpace, ImageFormat, Material, MaterialField, MaterialModel, Texture, TextureSlot};
use civbb_format::world::{Asset, MaterialName, Meaning, StartValue};
use civbb_format::{BlobId, Document};
use civbb_script_host::{Kind, Property};

use crate::scripts::{DT, close, module, point, scripts, settle, until};
use crate::shown::{asset, hold, materials, named, object, quads};

/// Where each name lies in a module's memory.
const COLOR: (u32, &str) = (0, "_Color");
const TEXTURE: (u32, &str) = (64, "_MainTex");
const CLOTH: (u32, &str) = (128, "_ClothColour");

/// The number of `name`, as a module asks for it.
fn id((at, name): (u32, &str)) -> String {
    format!("(call $name_id (i32.const {at}) (i32.const {}))", name.len())
}

/// A module whose update is `body`, with the key to ask and the names in its memory.
fn wasm(imports: &[&str], body: &str) -> Vec<u8> {
    let data: String = [COLOR, TEXTURE, CLOTH]
        .iter()
        .map(|&(at, name)| {
            let utf16: String = name.chars().map(|c| format!("{c}\\00")).collect();
            format!(r#"(data (i32.const {at}) "{utf16}")"#)
        })
        .collect();
    let imports = [&["key", "name_id"], imports].concat();
    module(&imports, &format!(r#"{data} (func (export "update") {body})"#))
}

/// `then` while the E key is held, else `other`.
fn keyed(then: &str, other: &str) -> String {
    format!("(if (i32.and (call $key (i32.const 101)) (i32.const 1)) (then {then}) (else {other}))")
}

fn set_color(a: u32, name: (u32, &str), [r, g, b]: [f32; 3]) -> String {
    format!(
        "(call $set_material_vector (i32.const {}) {} (f32.const {r}) (f32.const {g}) (f32.const {b}) (f32.const 1))",
        asset(a),
        id(name)
    )
}

fn color(material: u32, start: [f32; 4]) -> MaterialName {
    MaterialName {
        material,
        name: COLOR.1.into(),
        means: Meaning::Color {
            field: MaterialField::BaseColor,
            srgb: false,
            tint: [1.0; 3],
            by_alpha: false,
            shade: None,
        },
        start: Some(StartValue::Color(start)),
    }
}

fn texture(material: u32, start: Option<u32>) -> MaterialName {
    MaterialName {
        material,
        name: TEXTURE.1.into(),
        means: Meaning::BaseTexture { shade: false },
        start: start.map(StartValue::Asset),
    }
}

/// Two quads of material 0, which shows the first of two textures, and material 1 with no mesh.
fn document() -> Document {
    let mut document = quads(&[[0.0; 3], [0.0; 3]]);
    document.textures = [1, 2]
        .map(|i| Texture {
            name: format!("texture {i}"),
            format: ImageFormat::Png,
            color_space: ColorSpace::Srgb,
            blob: BlobId([i; 32]),
        })
        .into();
    let MaterialModel::Pbr(p) = &mut document.materials[0].model else {
        panic!("PBR")
    };
    p.base_color_tex = Some(TextureSlot {
        texture: 0,
        uv_set: 0,
        scale_offset: [1.0, 1.0, 0.0, 0.0],
        scroll: [0.0; 2],
    });
    document
}

/// What the renderer is told of each material scripts can set, after the last step.
fn painted(runtime: &Runtime) -> Vec<Option<Material>> {
    let snapshot = runtime.world.resource::<Snapshot>();
    let painted = snapshot.islands[0].painted.iter();
    painted.map(|p| p.as_ref().map(|p| p.1.clone())).collect()
}

fn base(material: &Material) -> ([f32; 4], Option<u32>) {
    let MaterialModel::Pbr(p) = &material.model else {
        panic!("PBR")
    };
    (p.base_color, p.base_color_tex.map(|t| t.texture))
}

/// What the first painted material shows; `None` while it isn't painted.
fn first(runtime: &Runtime) -> Option<([f32; 4], Option<u32>)> {
    painted(runtime).first()?.as_ref().map(base)
}

#[test]
fn a_script_colours_a_material_wherever_it_is() {
    let body = keyed(&set_color(0, COLOR, [1.0, 0.0, 0.0]), "");
    let names = vec![color(0, [1.0; 4]), color(1, [1.0; 4])];
    let assets = vec![Asset::Material(0), Asset::Material(1)];
    let drawn = document();
    let mut runtime = named(
        document(),
        assets,
        Vec::new(),
        names,
        wasm(&["set_material_vector"], &body),
    );
    runtime.extract_to_snapshot();
    settle(&mut runtime);
    assert!(painted(&runtime).is_empty());
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| {
        first(r).is_some_and(|m| m.0 == [1.0, 0.0, 0.0, 1.0])
    });
    assert_eq!(painted(&runtime)[1], None);
    for mesh in [1, 2] {
        assert!(materials(&runtime, &drawn, mesh).iter().all(|&m| m == 0));
    }
    assert!(scripts(&runtime).unshown().is_empty());
}

#[test]
fn a_script_gives_a_material_another_texture() {
    let set = |handle: i32| {
        format!(
            "(call $set_material_asset (i32.const {}) {} (i32.const {handle}))",
            asset(0),
            id(TEXTURE)
        )
    };
    // The E key gives the second texture, else none.
    let body = keyed(&set(asset(2)), &set(0));
    let assets = vec![Asset::Material(0), Asset::Texture(0), Asset::Texture(1)];
    let names = vec![texture(0, Some(1))];
    let mut runtime = named(
        document(),
        assets.clone(),
        Vec::new(),
        names.clone(),
        wasm(&["set_material_asset"], &body),
    );
    runtime.extract_to_snapshot();
    let shows = |r: &Runtime, texture| first(r).is_some_and(|m| m.1 == texture);
    until(&mut runtime, DT, |r| shows(r, None));
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| shows(r, Some(1)));
    hold(&mut runtime, false);
    until(&mut runtime, DT, |r| shows(r, None));
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| shows(r, Some(1)));
    // And the first one.
    let body = keyed(&set(asset(1)), &set(asset(2)));
    let mut runtime = named(
        document(),
        assets,
        Vec::new(),
        names,
        wasm(&["set_material_asset"], &body),
    );
    runtime.extract_to_snapshot();
    until(&mut runtime, DT, |r| shows(r, Some(1)));
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| shows(r, Some(0)));
    assert!(scripts(&runtime).unshown().is_empty());
}

#[test]
fn a_material_given_to_a_renderer_later_has_its_colour() {
    let give = format!(
        "(call $set_asset (i32.const 2) (i32.const {}) (i32.const {}))",
        Property::SharedMaterial as u32,
        asset(1)
    );
    let body = keyed(&give, &set_color(1, COLOR, [0.0, 1.0, 0.0]));
    let assets = vec![Asset::Material(0), Asset::Material(1)];
    let wall = object(1, &[Kind::MeshRenderer], &[]);
    let drawn = document();
    let wasm = wasm(&["set_asset", "set_material_vector"], &body);
    let mut runtime = named(document(), assets, vec![wall], vec![color(1, [1.0; 4])], wasm);
    runtime.extract_to_snapshot();
    let green = |r: &Runtime| first(r).is_some_and(|m| m.0 == [0.0, 1.0, 0.0, 1.0]);
    until(&mut runtime, DT, green);
    assert_eq!(materials(&runtime, &drawn, 1)[0], 0);
    hold(&mut runtime, true);
    until(&mut runtime, DT, |r| materials(r, &drawn, 1)[0] == 1);
    assert!(green(&runtime));
}

#[test]
fn a_script_reads_a_materials_start_value() {
    // Node 2 (handle 3) goes to the colour's sum and the texture's asset.
    let body = format!(
        "i32.const 3
         (call $material_vector (i32.const {m}) {color}) f32.add f32.add f32.add
         (f32.convert_i32_s (i32.sub (call $material_asset (i32.const {m}) {texture}) (i32.const {})))
         f32.const 0
         call $set_local_position",
        1 << 30,
        m = asset(0),
        color = id(COLOR),
        texture = id(TEXTURE),
    );
    let assets = vec![Asset::Material(0), Asset::Texture(0)];
    let names = vec![color(0, [0.25, 0.5, 1.0, 2.0]), texture(0, Some(1))];
    let wasm = wasm(&["material_vector", "material_asset", "set_local_position"], &body);
    let mut runtime = named(document(), assets, Vec::new(), names, wasm);
    // Unity's x is our -x.
    until(&mut runtime, DT, |r| close(point(r, 2, [0.0; 3]), [-3.75, 2.0, 0.0]));
    assert!(scripts(&runtime).unshown().is_empty());
}

#[test]
fn a_name_the_material_does_not_have_is_said_once() {
    // Node 2 (handle 3) goes to what the script reads back.
    let cloth = format!(
        "{set}
         i32.const 3
         (call $material_vector (i32.const {m}) {name}) f32.add f32.add f32.add
         f32.const 0 f32.const 0
         call $set_local_position",
        set = set_color(0, CLOTH, [1.0, 2.0, 3.0]),
        m = asset(0),
        name = id(CLOTH),
    );
    let number = format!(
        "(call $set_material_number (i32.const {m}) {name} (f32.const 7))
         (call $set_local_position (i32.const 3) (call $material_number (i32.const {m}) {name})
           (f32.const 0) (f32.const 0))",
        m = asset(0),
        name = id(COLOR),
    );
    for (body, imports) in [
        (cloth, ["set_material_vector", "material_vector"]),
        (number, ["set_material_number", "material_number"]),
    ] {
        let wasm = wasm(&[imports[0], imports[1], "set_local_position"], &body);
        let names = vec![color(0, [1.0; 4])];
        let mut runtime = named(document(), vec![Asset::Material(0)], Vec::new(), names, wasm);
        runtime.extract_to_snapshot();
        until(&mut runtime, DT, |r| close(point(r, 2, [0.0; 3]), [-7.0, 0.0, 0.0]));
        settle(&mut runtime);
        assert_eq!(scripts(&runtime).unshown(), ["material values"]);
        assert!(painted(&runtime).is_empty());
        assert_eq!(scripts(&runtime).trouble(), None);
    }
}
