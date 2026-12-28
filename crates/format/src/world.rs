//! The world role: what a document that is a world says about it, its rules (ADR 0270).

use serde::{Deserialize, Serialize};

/// The parts only a world has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct World {
    /// What the world allows its visitors; a world that says nothing allows none of it.
    #[serde(default)]
    pub rules: Rules,
}

/// A world's rules. Each is a field with a default, so that a later one reads from a world made before it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// Visitors may fly (ADR 0119).
    #[serde(default)]
    pub flight: bool,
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
            rules: Rules { flight: true },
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
    fn a_world_without_rules_allows_no_flight_and_unknown_rules_are_refused() {
        let read = serde_json::from_value::<Role>;
        for bare in [json!({"type": "world"}), json!({"type": "world", "rules": {}})] {
            assert_eq!(read(bare).unwrap(), Role::World(World::default()));
        }
        assert!(!World::default().rules.flight);
        assert!(read(json!({"type": "world", "rules": {"flight": true, "noclip": true}})).is_err());
        assert!(read(json!({"type": "world", "gravity": 1})).is_err());
    }
}
