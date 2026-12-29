//! The world role: what a document that is a world says about it, its rules and stations (ADRs 0270, 0271).

use serde::{Deserialize, Serialize};

use crate::animator::ClipIndex;
use crate::blob::BlobId;
use crate::hierarchy::NodeIndex;
use crate::material::MaterialField;
use crate::math::Vec3;
use crate::mesh::MeshIndex;

/// The parts only a world has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct World {
    /// What the world allows its visitors; a world that says nothing allows none of it.
    #[serde(default)]
    pub rules: Rules,
    /// The seats that visitors use (ADR 0271).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stations: Vec<Station>,
    /// Where players start (ADR 0289): a point on the ground; its +Z, on the ground, is where who starts there looks.
    /// Without it the origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawn: Option<NodeIndex>,
    /// What moves the world's nodes as it is shown (ADRs 0278, 0281).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts: Option<Scripts>,
}

/// A world's compiled scripts. Untrusted like the rest of the package: a client runs them only in its sandbox.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scripts {
    /// The blob holding the Wasm module.
    pub module: BlobId,
    /// What the scripts may name (ADR 0294): `assets[i]` is the module's asset number `i + 1`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<Asset>,
    /// The objects that have components, ascending by node.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<ScriptObject>,
    /// The property names of Unity's shaders that scripts may set materials by (ADR 0311), ascending by material and name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<MaterialName>,
}

impl Scripts {
    /// A module that names no assets and whose objects have no components.
    pub fn new(module: BlobId) -> Self {
        Self {
            module,
            assets: Vec::new(),
            objects: Vec::new(),
            names: Vec::new(),
        }
    }
}

/// An asset of the document that scripts may name, by its index in the document's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Asset {
    /// Of `materials`.
    Material(u32),
    /// Of `meshes`.
    Mesh(MeshIndex),
    /// Of `textures`.
    Texture(u32),
    /// An audio clip.
    Clip(ClipIndex),
}

/// The components a script finds on one node and what they start with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptObject {
    /// Whose components these are.
    pub node: NodeIndex,
    /// A bit per component (ADR 0291's numbers).
    pub kinds: u32,
    /// Property (ADR 0291's number) and start value, where it is not the default. Vectors are in Unity's axes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<(u32, StartValue)>,
}

/// What one of Unity's property names means for a material that scripts may name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialName {
    /// An index into [`Scripts::assets`], of a material.
    pub material: u32,
    /// The property's name, `_Color` for one.
    pub name: String,
    /// What a value set under the name changes.
    pub means: Meaning,
    /// What a script reads before it sets one: a number, a colour or a texture asset; `None` where there is no texture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<StartValue>,
}

/// What a value set on a material changes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Meaning {
    /// A colour, Unity's RGBA.
    Color {
        /// The colour that takes it.
        field: MaterialField,
        /// Unity gives the shader the value decoded from sRGB; else as it is (`[HDR]`).
        srgb: bool,
        /// Factors the import multiplied in.
        tint: Vec3,
        /// The colour is also multiplied by the value's alpha.
        by_alpha: bool,
        /// The shade colour is this times the new base colour.
        shade: Option<Vec3>,
    },
    /// A number, Unity's value; roughness is 1 minus it.
    Number(MaterialField),
    /// The main texture.
    BaseTexture {
        /// The shaded side takes the texture too.
        shade: bool,
    },
    /// The emission texture.
    EmissionTexture,
}

/// A property's start value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartValue {
    /// Any number, a bool or an enum among them.
    Number(f32),
    /// A vector or a colour.
    Vector(Vec3),
    /// A material's colour, RGBA as Unity saves it.
    Color([f32; 4]),
    /// An index into [`Scripts::assets`].
    Asset(u32),
    /// A text component's text and the like.
    Text(String),
}

/// A seat. Its nodes count as they are at rest.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    /// A point on the seat's surface, below the sitter's hips; its +Z, on the ground, is where the sitter faces. Where
    /// `seated` is false, the avatar's origin goes there.
    pub seat: NodeIndex,
    /// Where the player stands after leaving.
    pub exit: NodeIndex,
    /// The avatar sits; else it keeps its locomotion pose.
    #[serde(default = "seated")]
    pub seated: bool,
}

fn seated() -> bool {
    true
}

/// A world's rules. Each is a field with a default, so that a later one reads from a world made before it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// Visitors may fly (ADR 0119).
    #[serde(default)]
    pub flight: bool,
    /// The eye heights visitors are held to; `None` holds them to none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eye_height: Option<EyeHeights>,
}

/// A range of eye heights in metres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EyeHeights {
    /// The lowest.
    pub min: f32,
    /// The highest.
    pub max: f32,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::package::{ContentKind, Header, Package, Platform, ReadLimits};
    use crate::testutil::sample_avatar;
    use crate::{BlobId, Caps, Document, FORMAT_VERSION, Role, SigningKey, validate};

    fn sample() -> Document {
        let mut world = sample_avatar();
        world.role = Role::World(World {
            rules: Rules {
                flight: true,
                eye_height: Some(EyeHeights { min: 0.5, max: 2.0 }),
            },
            stations: vec![
                Station {
                    seat: 0,
                    exit: 1,
                    seated: true,
                },
                Station {
                    seat: 1,
                    exit: 0,
                    seated: false,
                },
            ],
            spawn: Some(1),
            scripts: None,
        });
        world
    }

    fn through_a_package(world: &Document) -> Document {
        let header = Header {
            format_version: FORMAT_VERSION,
            compiler: "test".into(),
            kind: ContentKind::World,
            platform: Platform::Desktop,
            root: BlobId([0; 32]),
            cost: None,
        };
        let package = Package {
            header,
            blobs: Default::default(),
        };
        let package = package.with_document(world);
        package.document(&ReadLimits::of(ContentKind::World)).unwrap()
    }

    #[test]
    fn a_world_round_trips_through_a_package() {
        let world = sample();
        let package = Package {
            header: Header {
                format_version: FORMAT_VERSION,
                compiler: "test".into(),
                kind: ContentKind::Avatar,
                platform: Platform::Desktop,
                root: BlobId([0; 32]),
                cost: None,
            },
            blobs: Default::default(),
        };
        let package = package.with_document(&world);
        let key = SigningKey::from_bytes(&[7; 32]);
        let limits = ReadLimits::of(ContentKind::World);
        let back = Package::decode_verified(&package.encode_signed(&key), &key.verifying_key(), &limits).unwrap();
        assert_eq!(back.header.kind, ContentKind::World);
        let read = back.document(&limits).unwrap();
        assert_eq!(read, world);
        assert_eq!(read.kind(), ContentKind::World);
        assert!(read.avatar().is_none() && read.item().is_none());
        assert!(read.world().is_some_and(|w| w.rules.flight));
        assert!(sample_avatar().world().is_none());
        validate(&read, &Caps::of(ContentKind::World), |_| true).unwrap();
    }

    #[test]
    fn a_world_without_a_spawn_round_trips_and_leaves_it_out() {
        let mut world = sample();
        let Role::World(role) = &mut world.role else {
            panic!("a world");
        };
        role.spawn = None;
        let value = serde_json::to_value(&world).unwrap();
        assert!(
            value["role"].get("spawn").is_none(),
            "an old world's bytes must not change"
        );
        let read: Role = serde_json::from_value(value["role"].clone()).unwrap();
        assert_eq!(read, world.role);
    }

    #[test]
    fn what_scripts_may_name_round_trips_and_is_left_out_when_empty() {
        let mut world = sample();
        let Role::World(role) = &mut world.role else {
            panic!("a world");
        };
        let module = BlobId::of(b"module");
        role.scripts = Some(Scripts::new(module));
        let empty = serde_json::to_value(&world).unwrap();
        assert_eq!(empty["role"]["scripts"], json!({"module": module}));
        assert_eq!(through_a_package(&world), world);

        let Role::World(role) = &mut world.role else {
            panic!("a world");
        };
        let scripts = role.scripts.as_mut().unwrap();
        scripts.assets = vec![Asset::Material(0), Asset::Mesh(1), Asset::Texture(2), Asset::Clip(3)];
        scripts.objects = vec![
            ScriptObject {
                node: 0,
                kinds: 5,
                values: Vec::new(),
            },
            ScriptObject {
                node: 1,
                kinds: 1 << 10,
                values: vec![
                    (0, StartValue::Number(2.0)),
                    (13, StartValue::Vector([0.0, 1.0, 0.0])),
                    (15, StartValue::Asset(0)),
                    (18, StartValue::Text("Hi".into())),
                ],
            },
        ];
        let written = serde_json::to_value(&world).unwrap();
        let scripts = &written["role"]["scripts"];
        assert_eq!(scripts["assets"][1], json!({"mesh": 1}));
        assert_eq!(scripts["objects"][0], json!({"node": 0, "kinds": 5}));
        assert_eq!(scripts["objects"][1]["values"][3], json!([18, {"text": "Hi"}]));
        assert_eq!(through_a_package(&world), world);
    }

    #[test]
    fn material_names_round_trip_and_are_left_out_when_empty() {
        let mut world = sample();
        let Role::World(role) = &mut world.role else {
            panic!("a world");
        };
        let module = BlobId::of(b"module");
        let mut scripts = Scripts::new(module);
        scripts.assets = vec![Asset::Material(0), Asset::Texture(2)];
        role.scripts = Some(scripts);
        let without = serde_json::to_value(&world).unwrap();
        assert!(
            without["role"]["scripts"].get("names").is_none(),
            "an old world's bytes must not change"
        );

        let Role::World(role) = &mut world.role else {
            panic!("a world");
        };
        let name = |name: &str, means, start| MaterialName {
            material: 0,
            name: name.into(),
            means,
            start,
        };
        let color = Meaning::Color {
            field: MaterialField::BaseColor,
            srgb: true,
            tint: [1.0; 3],
            by_alpha: false,
            shade: Some([0.5; 3]),
        };
        role.scripts.as_mut().unwrap().names = vec![
            name("_Color", color, Some(StartValue::Color([0.5, 0.25, 1.0, 0.5]))),
            name(
                "_Cutoff",
                Meaning::Number(MaterialField::Cutoff),
                Some(StartValue::Number(0.5)),
            ),
            name("_EmissionMap", Meaning::EmissionTexture, None),
            name(
                "_MainTex",
                Meaning::BaseTexture { shade: true },
                Some(StartValue::Asset(1)),
            ),
        ];
        let written = serde_json::to_value(&world).unwrap();
        let names = &written["role"]["scripts"]["names"];
        assert_eq!(names[0]["start"], json!({"color": [0.5, 0.25, 1.0, 0.5]}));
        assert_eq!(names[1]["means"], json!({"number": "cutoff"}));
        assert_eq!(
            names[2],
            json!({"material": 0, "name": "_EmissionMap", "means": "emission_texture"})
        );
        assert_eq!(through_a_package(&world), world);
    }

    #[test]
    fn a_worlds_module_round_trips_and_is_left_out_when_absent() {
        let without = serde_json::to_value(sample()).unwrap();
        assert!(
            without["role"].get("scripts").is_none(),
            "an old world's bytes must not change"
        );
        let mut world = sample();
        let Role::World(role) = &mut world.role else {
            panic!("a world");
        };
        let module = BlobId::of(b"module");
        role.scripts = Some(Scripts::new(module));
        let mut package = Package {
            header: Header {
                format_version: FORMAT_VERSION,
                compiler: "test".into(),
                kind: ContentKind::World,
                platform: Platform::Desktop,
                root: BlobId([0; 32]),
                cost: None,
            },
            blobs: Default::default(),
        };
        package.blobs.insert(module, b"module".to_vec());
        let package = package.with_document(&world);
        let key = SigningKey::from_bytes(&[7; 32]);
        let limits = ReadLimits::of(ContentKind::World);
        let back = Package::decode_verified(&package.encode_signed(&key), &key.verifying_key(), &limits).unwrap();
        assert_eq!(back.document(&limits).unwrap(), world);
        assert_eq!(back.blob(module), Some(&b"module"[..]));
    }

    #[test]
    fn a_world_without_rules_allows_no_flight_and_unknown_rules_are_refused() {
        let read = serde_json::from_value::<Role>;
        for bare in [json!({"type": "world"}), json!({"type": "world", "rules": {}})] {
            assert_eq!(read(bare).unwrap(), Role::World(World::default()));
        }
        assert!(!World::default().rules.flight);
        assert!(World::default().rules.eye_height.is_none() && World::default().stations.is_empty());
        assert!(read(json!({"type": "world", "rules": {"flight": true, "noclip": true}})).is_err());
        assert!(read(json!({"type": "world", "gravity": 1})).is_err());
        let station = |s| read(json!({"type": "world", "stations": [s]}));
        let Ok(Role::World(world)) = station(json!({"seat": 1, "exit": 2})) else {
            panic!("a station");
        };
        assert!(world.stations[0].seated, "a station seats unless it says otherwise");
        assert!(station(json!({"seat": 1, "exit": 2, "locked": true})).is_err());
        let heights = |h| read(json!({"type": "world", "rules": {"eye_height": h}}));
        assert!(heights(json!({"min": 1.0, "max": 2.0})).is_ok());
        assert!(heights(json!({"min": 1.0, "max": 2.0, "fixed": 1.0})).is_err());
    }
}
