//! What a world's scripts may name (ADR 0294): from `X_scripts` through `civbb build --world` into the package, with
//! the compiler's stages keeping those assets as they are.

use std::io::Cursor;
use std::path::PathBuf;

use civbb_client::package::load_world;
use civbb_corpus::gltf::to_source_glb;
use civbb_format::material::{AlphaMode, Material, MaterialModel, Unlit};
use civbb_format::mesh::{BlendShape, Mesh, ShapeDelta, Submesh};
use civbb_format::world::{Asset, ScriptObject, StartValue};
use civbb_format::{Document, Role};
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{Value, json};

use crate::cli::{civbb, scratch};
use crate::world::{build, error, keys, model};

const WITH: &str = "name = \"W\"\nscripts = \"turntable.wasm\"\n";
const WITHOUT: &str = "name = \"W\"\n";

/// A material that shows its texture as it is.
fn unlit(name: &str) -> Material {
    Material {
        name: name.into(),
        model: MaterialModel::Unlit(Unlit {
            color: [1.0; 4],
            color_tex: None,
        }),
        alpha: AlphaMode::Opaque,
        double_sided: false,
        order: 0,
    }
}

/// The corpus world with a textured quad on a node of its own for each of `quads`, and the materials `spare` that
/// nothing draws.
fn world_with(quads: &[&str], spare: &[&str]) -> Document {
    let mut world = model();
    for name in quads {
        let material = world.materials.len() as u32;
        world.materials.push(unlit(name));
        let node = world.hierarchy.nodes.len() as u32;
        let mut n = world.hierarchy.nodes[0].clone();
        n.name = format!("{name} quad");
        n.parent = Some(0);
        world.hierarchy.nodes.push(n);
        world.meshes.push(Mesh {
            name: format!("{name} quad"),
            node,
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uv0: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
            indices: vec![0, 1, 2, 2, 1, 3],
            submeshes: vec![Submesh {
                first_index: 0,
                index_count: 6,
                material,
            }],
            ..Mesh::default()
        });
    }
    world.materials.extend(spare.iter().map(|n| unlit(n)));
    world
}

/// The number the file gives the material, node or mesh node called `name`.
fn node(world: &Document, name: &str) -> u32 {
    let at = world.hierarchy.nodes.iter().position(|n| n.name == name);
    at.unwrap_or_else(|| panic!("no node {name}")) as u32
}

fn material(world: &Document, name: &str) -> u32 {
    let at = world.materials.iter().position(|m| m.name == name);
    at.unwrap_or_else(|| panic!("no material {name}")) as u32
}

/// A GLB's JSON and its binary chunk.
struct Glb {
    json: Value,
    bin: Vec<u8>,
}

impl Glb {
    fn open(glb: &[u8]) -> Self {
        let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        Self {
            json: serde_json::from_slice(&glb[20..20 + length]).unwrap(),
            bin: glb[28 + length..].to_vec(),
        }
    }

    /// Appends `bytes` as a buffer view and returns its number.
    fn view(&mut self, bytes: &[u8]) -> usize {
        let offset = self.bin.len();
        self.bin.extend_from_slice(bytes);
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        self.json["buffers"][0]["byteLength"] = json!(self.bin.len());
        self.push(
            "bufferViews",
            json!({"buffer": 0, "byteOffset": offset, "byteLength": bytes.len()}),
        )
    }

    fn push(&mut self, list: &str, item: Value) -> usize {
        let list = &mut self.json[list];
        if list.is_null() {
            *list = json!([]);
        }
        let list = list.as_array_mut().unwrap();
        list.push(item);
        list.len() - 1
    }

    /// A texture called `name`, of one colour.
    fn texture(&mut self, name: &str, shade: u8) -> usize {
        let mut png = Cursor::new(Vec::new());
        let image = RgbaImage::from_pixel(16, 16, Rgba([shade, 0, 0, 255]));
        image.write_to(&mut png, ImageFormat::Png).unwrap();
        let view = self.view(png.get_ref());
        let image = self.push("images", json!({"bufferView": view, "mimeType": "image/png"}));
        self.push("textures", json!({"source": image, "name": name}))
    }

    /// Gives material `material` the texture `texture` as its colour.
    fn paint(&mut self, material: u32, texture: usize) {
        let pbr = &mut self.json["materials"][material as usize]["pbrMetallicRoughness"];
        pbr["baseColorTexture"] = json!({"index": texture});
    }

    /// `X_audio` with one clip and no source.
    fn clip(&mut self, name: &str) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut wav = Cursor::new(Vec::new());
        let mut writer = hound::WavWriter::new(&mut wav, spec).unwrap();
        (0..480).for_each(|i| writer.write_sample((i % 48) as i16 * 100).unwrap());
        writer.finalize().unwrap();
        let view = self.view(wav.get_ref());
        let clip = json!({"name": name, "buffer_view": view, "mime_type": "audio/wav"});
        self.extension("X_audio", json!({"clips": [clip]}));
    }

    fn extension(&mut self, name: &str, value: Value) {
        self.json["extensions"][name] = value;
        self.push("extensionsUsed", json!(name));
    }

    fn close(mut self) -> Vec<u8> {
        let mut json = serde_json::to_vec(&self.json).unwrap();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let total = 12 + 8 + json.len() + 8 + self.bin.len();
        let mut out = b"glTF".to_vec();
        out.extend(2u32.to_le_bytes());
        out.extend((total as u32).to_le_bytes());
        for (kind, chunk) in [(b"JSON", &mut json), (b"BIN\0", &mut self.bin)] {
            out.extend((chunk.len() as u32).to_le_bytes());
            out.extend(kind);
            out.append(chunk);
        }
        out
    }
}

/// A folder with the module and a key, and in it `glb` as `world.glb`.
fn folder(name: &str, glb: Glb) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let keys = keys(&dir);
    std::fs::write(dir.join("turntable.wasm"), civbb_corpus::TURNTABLE).unwrap();
    std::fs::write(dir.join("world.glb"), glb.close()).unwrap();
    (dir, keys)
}

/// Builds `world.glb` and loads the world; also what the build printed to stderr.
fn built(dir: &(PathBuf, PathBuf), settings: &str) -> (Document, String) {
    let (dir, keys) = dir;
    std::fs::write(dir.join("w.toml"), settings).unwrap();
    let o = build(dir, "world.glb", "w.toml");
    let warnings = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(o.status.success(), "{warnings}");
    let checked = civbb(dir, &["validate", "world.civpkg", "--key", "host.key"]);
    assert!(checked.status.success(), "{checked:?}");
    let world = load_world(&dir.join("world.civpkg"), keys, None).unwrap();
    (world.avatar.clone(), warnings)
}

fn scripts(world: &Document) -> (&[Asset], &[ScriptObject]) {
    let Role::World(w) = &world.role else {
        panic!("a world");
    };
    let s = w.scripts.as_ref().expect("scripts");
    (&s.assets, &s.objects)
}

/// The names of what the assets are.
fn names(world: &Document) -> Vec<String> {
    let name = |a: &Asset| match *a {
        Asset::Material(i) => format!("material {}", world.materials[i as usize].name),
        Asset::Mesh(i) => {
            let node = world.meshes[i as usize].node;
            format!("mesh {}", world.hierarchy.nodes[node as usize].name)
        }
        Asset::Texture(i) => {
            let t = &world.textures[i as usize];
            format!("texture {} {:?}", t.name, t.color_space)
        }
        Asset::Clip(i) => format!("clip {}", world.audio.clips[i as usize].name),
    };
    scripts(world).0.iter().map(name).collect()
}

#[test]
fn assets_reach_the_package() {
    let source = world_with(&["Red"], &["Gone", "Spare"]);
    let mut glb = Glb::open(&to_source_glb(&source));
    let paint = glb.texture("Paint", 10);
    let data = glb.texture("Data", 20);
    glb.clip("Ding");
    let (quad, table) = (node(&source, "Red quad"), node(&source, "Turntable"));
    glb.extension(
        "X_scripts",
        json!({
            "assets": [
                {"material": material(&source, "Spare")},
                {"mesh": quad},
                {"texture": paint, "srgb": true},
                {"texture": data, "srgb": false},
                {"clip": 0},
            ],
            "objects": [
                {"node": table, "kinds": 5},
                {"node": quad, "kinds": 1, "values": [
                    [0, {"number": 2.0}], [13, {"vector": [0, 1, 0]}], [15, {"asset": 4}], [18, {"text": "Hi"}],
                ]},
            ],
        }),
    );
    let (world, _) = built(&folder("world-assets", glb), WITH);
    assert_eq!(
        names(&world),
        [
            "material Spare",
            "mesh Red quad",
            "texture Paint Srgb",
            "texture Data Linear",
            "clip Ding"
        ]
    );
    let objects = scripts(&world).1;
    assert_eq!(objects.len(), 2);
    assert_eq!((objects[0].node, objects[0].kinds), (table, 5));
    assert!(objects[0].values.is_empty());
    assert_eq!((objects[1].node, objects[1].kinds), (quad, 1));
    assert_eq!(
        objects[1].values,
        [
            (0, StartValue::Number(2.0)),
            (13, StartValue::Vector([0.0, 1.0, 0.0])),
            (15, StartValue::Asset(4)),
            (18, StartValue::Text("Hi".into())),
        ]
    );
}

#[test]
fn an_asset_is_kept_as_it_is() {
    let source = world_with(&["Kept", "First", "Second"], &["Gone", "TwinA", "TwinB"]);
    let mut glb = Glb::open(&to_source_glb(&source));
    for (name, shade) in [("Kept", 10), ("First", 20), ("Second", 30)] {
        let texture = glb.texture(name, shade);
        glb.paint(material(&source, name), texture);
    }
    let unused = glb.texture("Unused", 40);
    let asset = |name| json!({"material": material(&source, name)});
    glb.extension(
        "X_scripts",
        json!({"assets": [asset("Kept"), asset("TwinA"), asset("TwinB"), {"texture": unused, "srgb": true}]}),
    );
    let (world, _) = built(&folder("world-kept", glb), WITH);
    assert_eq!(
        names(&world),
        [
            "material Kept",
            "material TwinA",
            "material TwinB",
            "texture Unused Srgb"
        ]
    );
    assert!(world.materials.iter().all(|m| m.name != "Gone"));
    let texture = |quad: &str| {
        let at = node(&world, quad);
        let mesh = world.meshes.iter().find(|m| m.node == at).unwrap();
        let MaterialModel::Unlit(u) = &world.materials[mesh.submeshes[0].material as usize].model else {
            let MaterialModel::Pbr(p) = &world.materials[mesh.submeshes[0].material as usize].model else {
                panic!("{quad}: neither unlit nor PBR");
            };
            return world.textures[p.base_color_tex.unwrap().texture as usize].name.clone();
        };
        world.textures[u.color_tex.unwrap().texture as usize].name.clone()
    };
    assert_eq!(texture("Kept quad"), "Kept");
    for quad in ["First quad", "Second quad"] {
        assert!(texture(quad).starts_with("atlas"), "{}", texture(quad));
    }
}

#[test]
fn material_names_survive_the_compiler() {
    let quads = ["Second", "Third", "Named"];
    let source = world_with(&quads, &["Spare"]);
    let mut glb = Glb::open(&to_source_glb(&source));
    // The named material's texture comes last, so atlasing and pruning renumber it.
    for (name, shade) in quads.into_iter().zip([10, 20, 30]) {
        let texture = glb.texture(name, shade);
        let x = json!({"shader": "Unlit/Texture", "textures": {"_MainTex": {"index": texture, "scale_offset": [1, 1, 0, 0]}}});
        glb.json["materials"][material(&source, name) as usize]["extensions"]["X_toon_material"] = x;
    }
    glb.push("extensionsUsed", json!("X_toon_material"));
    let asset = |name| json!({"material": material(&source, name)});
    glb.extension("X_scripts", json!({"assets": [asset("Spare"), asset("Named")]}));
    let (world, warnings) = built(&folder("world-material-names", glb), WITH);
    let Role::World(w) = &world.role else {
        panic!("a world");
    };
    let s = w.scripts.as_ref().expect("scripts");
    let found: Vec<(u32, &str)> = s.names.iter().map(|n| (n.material, n.name.as_str())).collect();
    // The spare one has no `X_toon_material`, so no names.
    assert_eq!(found, [(1, "_Color"), (1, "_MainTex")], "{warnings}");
    let Asset::Material(named) = s.assets[1] else {
        panic!("{:?}", s.assets);
    };
    assert_eq!(world.materials[named as usize].name, "Named");
    let Some(StartValue::Asset(start)) = s.names[1].start else {
        panic!("{:?}", s.names[1]);
    };
    assert_eq!(start, 2, "added at the end");
    let Asset::Texture(t) = s.assets[start as usize] else {
        panic!("{:?}", s.assets);
    };
    assert_eq!(world.textures[t as usize].name, "Named");
    assert!(
        world.textures.iter().any(|t| t.name.starts_with("atlas")),
        "the others were atlased"
    );
}

#[test]
fn shapes_of_a_scripted_mesh_stay() {
    let mut source = world_with(&["Face"], &[]);
    let quad = node(&source, "Face quad");
    source.meshes.last_mut().unwrap().blend_shapes = vec![BlendShape {
        name: "Smile".into(),
        default_weight: 0.0,
        deltas: vec![ShapeDelta {
            vertex: 0,
            position: [0.0, 0.1, 0.0],
            normal: [0.0; 3],
        }],
    }];
    let shapes = |name: &str, objects: Value| {
        let mut glb = Glb::open(&to_source_glb(&source));
        glb.extension("X_scripts", json!({"objects": objects}));
        let (world, _) = built(&folder(name, glb), WITH);
        let at = node(&world, "Face quad");
        world.meshes.iter().find(|m| m.node == at).unwrap().blend_shapes.len()
    };
    // Bit 1 is the skinned mesh renderer.
    assert_eq!(shapes("world-shapes", json!([{"node": quad, "kinds": 2}])), 1);
    assert_eq!(shapes("world-no-shapes", json!([{"node": quad, "kinds": 1}])), 0);
    assert_eq!(shapes("world-unlisted", json!([])), 0);
}

#[test]
fn x_scripts_without_a_module_is_dropped() {
    let source = world_with(&["Red"], &[]);
    let quad = node(&source, "Red quad");
    let with = |name: &str, x: Value| {
        let mut glb = Glb::open(&to_source_glb(&source));
        glb.extension("X_scripts", x);
        folder(name, glb)
    };
    let dir = with("world-unscripted", json!({"assets": [{"mesh": quad}]}));
    let (world, warnings) = built(&dir, WITHOUT);
    assert!(warnings.contains("X_scripts without scripts"), "{warnings}");
    assert!(matches!(&world.role, Role::World(w) if w.scripts.is_none()));

    let cases = [
        (json!({"assets": [{"mesh": 0}]}), "asset 0: node 0 has no mesh"),
        (json!({"assets": [{"material": 999}]}), "material 999 does not exist"),
        (
            json!({"assets": [{"texture": 0, "srgb": true}]}),
            "texture 0 does not exist",
        ),
        (json!({"assets": [{"clip": 0}]}), "clip 0 does not exist"),
        (json!({"assets": [{"texture": 0}]}), "not one of"),
        (json!({"assets": [{"material": 0, "clip": 0}]}), "not one of"),
        (
            json!({"objects": [{"node": 9999, "kinds": 1}]}),
            "node 9999 is not in the scene",
        ),
        (json!({"objects": [], "more": 1}), "unknown field `more`"),
        (json!({"assets": [{"shader": 0}]}), "unknown field `shader`"),
    ];
    for (i, (x, text)) in cases.into_iter().enumerate() {
        let (dir, _) = with(&format!("world-bad-{i}"), x);
        let found = error(&dir, "world.glb", WITHOUT);
        assert!(found.contains(text), "{text}: {found}");
    }
}

#[test]
fn a_mesh_has_tangents_for_a_normal_map_only_a_script_can_bring() {
    let source = world_with(&["Named", "Seen", "Other"], &["Bumpy"]);
    let mut glb = Glb::open(&to_source_glb(&source));
    let bumps = glb.texture("Bumps", 10);
    let bumpy = material(&source, "Bumpy");
    glb.json["materials"][bumpy as usize] = json!({"name": "Bumpy", "normalTexture": {"index": bumps}});
    glb.extension(
        "X_scripts",
        json!({
            "assets": [{"material": bumpy}, {"mesh": node(&source, "Named quad")}],
            "objects": [{"node": node(&source, "Seen quad"), "kinds": 5}],
        }),
    );
    let (world, _) = built(&folder("world-tangents", glb), WITH);
    let tangents = |name: &str| {
        let at = node(&world, name);
        let mesh = world.meshes.iter().find(|m| m.node == at).expect("its mesh");
        mesh.tangents.clone()
    };
    for name in ["Named quad", "Seen quad"] {
        let tangents = tangents(name);
        assert_eq!(tangents.len(), 4, "{name}");
        assert!(tangents.iter().all(|t| t[0].abs() > 0.99), "{name}: {tangents:?}");
    }
    assert!(tangents("Other quad").is_empty());
}
