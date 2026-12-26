//! Validation of the item role, and the limits that are smaller for an item than for an avatar (ADR 0217).

use crate::item::Item;
use crate::package::{ContentKind, ReadLimits};

use super::{Caps, MAX_LENGTH, V};

impl Caps {
    /// The caps for content of this kind.
    pub fn of(kind: ContentKind) -> Self {
        match kind {
            ContentKind::Avatar | ContentKind::World => Self::default(),
            ContentKind::Item => Self::item(),
        }
    }

    /// For one item. An instance shows 64 of them, beside its avatars.
    fn item() -> Self {
        Self {
            nodes: 256,
            meshes: 32,
            vertices: 65_536,
            indices: 600_000,
            submeshes: 64,
            joints: 1024,
            blend_shapes: 32,
            shape_deltas: 65_536,
            materials: 16,
            textures: 32,
            parameters: 64,
            layers: 8,
            states: 128,
            transitions: 512,
            conditions: 1024,
            actions: 256,
            mask_nodes: 1024,
            clips: 64,
            curves: 1024,
            keys: 65_536,
            blend_tree_children: 64,
            played_curves: 4096,
            freeform_children: 16,
            // Nothing syncs an item's state.
            synced_bits: 0,
            chains: 16,
            chain_ignored: 64,
            chain_colliders: 64,
            colliders: 16,
            contacts: 16,
            constraints: 32,
            constraint_sources: 64,
            audio_clips: 8,
            audio_sources: 8,
            audio_actions: 32,
            audio_seconds: 60,
            audio_bytes: 1 << 20,
            string_len: 256,
            ..Self::default()
        }
    }
}

impl ReadLimits {
    /// The limits for a package that holds content of this kind.
    pub fn of(kind: ContentKind) -> Self {
        match kind {
            ContentKind::Avatar | ContentKind::World => Self::default(),
            ContentKind::Item => Self {
                max_manifest_bytes: 64 << 10,
                max_blobs: 64,
                max_blob_bytes: 16 << 20,
                max_total_bytes: 32 << 20,
                max_root_bytes: 16 << 20,
                max_decoded_bytes: 32 << 20,
            },
        }
    }
}

impl V {
    pub(super) fn item(&mut self, item: &Item) {
        let path = || "item.grip".to_owned();
        self.bounded(&item.grip.position, MAX_LENGTH, path);
        self.rotation(&item.grip.rotation, path);
    }
}

#[cfg(test)]
mod tests {
    use crate::item::Grip;
    use crate::testutil::sample_avatar;
    use crate::{Document, Role, cbor, validate};

    use super::*;

    fn sample() -> Document {
        let mut item = sample_avatar();
        item.state.entries[0].sync = crate::state::SyncMode::None;
        item.role = Role::Item(Item {
            grip: Grip {
                position: [0.0, 0.1, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
        });
        item
    }

    fn errors(item: &Document) -> String {
        match validate(item, &Caps::of(ContentKind::Item), |_| true) {
            Ok(()) => String::new(),
            Err(errors) => errors.iter().map(|e| format!("{e}\n")).collect(),
        }
    }

    #[test]
    fn an_item_is_no_avatar() {
        let mut item = sample();
        assert_eq!(errors(&item), "");
        assert_eq!(item.kind(), ContentKind::Item);
        assert!(item.avatar().is_none() && item.avatar_mut().is_none());
        assert!(item.item().is_some() && sample_avatar().item().is_none());
        let bytes = cbor::to_vec(&item);
        assert_eq!(cbor::from_slice::<Document>(&bytes, 1 << 20, 1 << 20).unwrap(), item);
    }

    #[test]
    fn a_hostile_role_is_refused() {
        let cases: [(&str, [f32; 3], [f32; 4]); 4] = [
            ("item.grip", [f32::NAN, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
            ("item.grip", [0.0, 2.0 * MAX_LENGTH, 0.0], [0.0, 0.0, 0.0, 1.0]),
            ("item.grip: rotation", [0.0; 3], [0.0; 4]),
            ("item.grip: rotation", [0.0; 3], [0.0, 0.0, f32::INFINITY, 1.0]),
        ];
        for (why, position, rotation) in cases {
            let mut item = sample();
            item.role = Role::Item(Item {
                grip: Grip { position, rotation },
            });
            assert!(errors(&item).contains(why), "{position:?} {rotation:?}");
        }
        // Fields no reader knows, and a role nobody has heard of.
        let whole = serde_json::to_value(sample()).unwrap();
        for (at, field) in [("/role", "worn"), ("/role/grip", "scale")] {
            let mut v = whole.clone();
            v.pointer_mut(at).unwrap()[field] = 1.into();
            assert!(serde_json::from_value::<Document>(v).is_err(), "{at} {field}");
        }
        let mut v = whole;
        v["role"]["type"] = "pet".into();
        assert!(serde_json::from_value::<Document>(v).is_err());
    }

    #[test]
    fn an_item_may_hold_less_than_an_avatar() {
        let (item, avatar) = (Caps::of(ContentKind::Item), Caps::of(ContentKind::Avatar));
        let mut big = sample();
        let mesh = &mut big.meshes[0];
        let n = item.vertices + 1;
        mesh.positions.resize(n, [0.0; 3]);
        mesh.normals.resize(n, [0.0; 3]);
        mesh.uv0.clear();
        mesh.skin = None;
        assert!(n <= avatar.vertices);
        assert!(errors(&big).contains("vertices"), "{}", errors(&big));
        let mut synced = sample();
        synced.state = sample_avatar().state;
        assert!(errors(&synced).contains("synced bits"), "{}", errors(&synced));
        let (item, avatar) = (ReadLimits::of(ContentKind::Item), ReadLimits::of(ContentKind::Avatar));
        assert!(item.max_total_bytes < avatar.max_total_bytes && item.max_decoded_bytes < avatar.max_decoded_bytes);
    }
}
