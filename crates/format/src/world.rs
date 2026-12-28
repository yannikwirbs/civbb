//! The world role: what a document that is a world says about it, its rules and stations (ADRs 0270, 0271).

use serde::{Deserialize, Serialize};

use crate::blob::BlobId;
use crate::hierarchy::NodeIndex;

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
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scripts {
    /// The blob holding the Wasm module.
    pub module: BlobId,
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
        role.scripts = Some(Scripts { module });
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
