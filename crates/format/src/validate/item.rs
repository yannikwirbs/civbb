//! Validation of the item role, and the limits that are smaller for an item than for an avatar (ADR 0217).

use crate::item::{Item, Wear};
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
            // Hands are an avatar's: who may touch whom is asked of players, not of things (ADR 0256).
            global_colliders: 0,
            shared_colliders: 0,
            contacts: 16,
            stations: 0,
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

/// The furthest that an item's own space may have the point where it is worn, in metres.
const MAX_WORN: f32 = 10.0;
/// The widths in metres that a worn item may be made for: it is scaled by the wearer's own width through this one.
const WIDTHS: std::ops::RangeInclusive<f32> = 0.01..=10.0;
/// What an effect's share may be, and how many waves a wobble may have.
const SHARE: std::ops::RangeInclusive<f32> = 0.0..=1.0;
const WAVES: std::ops::RangeInclusive<f32> = 1.0..=10.0;

impl V {
    pub(super) fn item(&mut self, item: &Item, textures: usize) {
        let path = || "item.grip".to_owned();
        self.bounded(&item.grip.position, MAX_LENGTH, path);
        self.rotation(&item.grip.rotation, path);
        if let Some(Wear {
            position,
            rotation,
            width,
            ..
        }) = &item.wear
        {
            let path = || "item.wear".to_owned();
            self.bounded(position, MAX_WORN, path);
            self.rotation(rotation, path);
            self.ensure(WIDTHS.contains(width), path, "width outside 0.01 to 10 m");
        }
        if let Some(e) = &item.effects {
            let path = || "item.effects".to_owned();
            let shares = [
                e.hue,
                e.hue_speed,
                e.grey,
                e.wobble,
                e.blur,
                e.blocks,
                e.edges,
                e.wobble_speed,
            ];
            self.ensure(shares.iter().all(|v| SHARE.contains(v)), path, "a share outside 0 to 1");
            self.ensure(WAVES.contains(&e.waves), path, "waves outside 1 to 10");
            if let Some(i) = &e.image {
                let path = || "item.effects.image".to_owned();
                self.index(i.texture as usize, textures, path, "texture");
                let shares = [i.opacity, i.size, i.spin, i.pulse, i.zoom, i.speed];
                self.ensure(shares.iter().all(|v| SHARE.contains(v)), path, "a share outside 0 to 1");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::item::{Grip, Part};
    use crate::material::{ColorSpace, ImageFormat, Texture};
    use crate::testutil::sample_avatar;
    use crate::{BlobId, Document, Role, cbor, validate};

    use super::*;
    use crate::item::{Effects, Image};

    fn sample() -> Document {
        let mut item = sample_avatar();
        item.state.entries[0].sync = crate::state::SyncMode::None;
        item.role = Role::Item(Item {
            grip: Grip {
                position: [0.0, 0.1, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
            wear: None,
            effects: None,
        });
        item
    }

    /// [`sample`], worn on the head.
    fn worn(position: [f32; 3], rotation: [f32; 4], width: f32) -> Document {
        let mut item = sample();
        if let Role::Item(i) = &mut item.role {
            i.wear = Some(Wear {
                part: Part::Head,
                position,
                rotation,
                width,
            });
        }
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
        let hat = worn([0.0, 0.05, 0.0], [0.0, 0.0, 0.0, 1.0], 0.18);
        assert_eq!(errors(&hat), "");
        for item in [item, hat] {
            let bytes = cbor::to_vec(&item);
            assert_eq!(cbor::from_slice::<Document>(&bytes, 1 << 20, 1 << 20).unwrap(), item);
        }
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
                wear: None,
                effects: None,
            });
            assert!(errors(&item).contains(why), "{position:?} {rotation:?}");
        }
        let unit = [0.0, 0.0, 0.0, 1.0];
        for (why, position, rotation, width) in [
            ("item.wear", [0.0, f32::INFINITY, 0.0], unit, 0.2),
            ("item.wear", [0.0, 11.0, 0.0], unit, 0.2),
            ("item.wear: rotation", [0.0; 3], [1.0; 4], 0.2),
            ("item.wear: width", [0.0; 3], unit, 0.0),
            ("item.wear: width", [0.0; 3], unit, -0.2),
            ("item.wear: width", [0.0; 3], unit, 11.0),
            ("item.wear: width", [0.0; 3], unit, f32::NAN),
        ] {
            let all = errors(&worn(position, rotation, width));
            assert!(all.contains(why), "{position:?} {rotation:?} {width}: {all}");
        }
        // Fields no reader knows, a part nobody has, and a role nobody has heard of.
        // Only the role: a whole document's blob ids don't come back from JSON.
        let whole = serde_json::to_value(worn([0.0; 3], unit, 0.2).role).unwrap();
        assert!(serde_json::from_value::<Role>(whole.clone()).is_ok());
        for (at, field) in [("", "worn"), ("/grip", "scale"), ("/wear", "part"), ("/wear", "of")] {
            let mut v = whole.clone();
            v.pointer_mut(at).unwrap()[field] = 1.into();
            assert!(serde_json::from_value::<Role>(v).is_err(), "{at} {field}");
        }
        let mut v = whole;
        v["type"] = "pet".into();
        assert!(serde_json::from_value::<Role>(v).is_err());
    }

    /// [`sample`] with effects, `change`d.
    fn drugged(change: impl Fn(&mut Effects)) -> Document {
        let mut effects = Effects {
            hue: 1.0,
            hue_speed: 0.0,
            grey: 0.5,
            wobble: 1.0,
            blur: 0.0,
            blocks: 0.25,
            edges: 1.0,
            waves: 10.0,
            wobble_speed: 1.0,
            image: None,
        };
        change(&mut effects);
        let mut item = sample();
        if let Role::Item(i) = &mut item.role {
            i.effects = Some(effects);
        }
        item
    }

    #[test]
    fn effects_are_checked_and_cost_nothing_where_there_are_none() {
        let item = drugged(|e| e.waves = 1.0);
        assert_eq!(errors(&item), "");
        assert_eq!(errors(&drugged(|_| {})), "");
        let bytes = cbor::to_vec(&item);
        assert_eq!(cbor::from_slice::<Document>(&bytes, 1 << 20, 1 << 20).unwrap(), item);
        // Without effects there is no key, so a package is the bytes that it was, and a document without it reads.
        let plain = serde_json::to_value(sample()).unwrap();
        assert!(plain["role"].get("effects").is_none(), "{}", plain["role"]);
        assert!(!cbor::to_vec(&sample()).windows(7).any(|w| w == b"effects"));
        let bytes = cbor::to_vec(&sample());
        assert_eq!(
            cbor::from_slice::<Document>(&bytes, 1 << 20, 1 << 20).unwrap(),
            sample()
        );

        let shares: [fn(&mut Effects) -> &mut f32; 8] = [
            |e| &mut e.hue,
            |e| &mut e.hue_speed,
            |e| &mut e.grey,
            |e| &mut e.wobble,
            |e| &mut e.blur,
            |e| &mut e.blocks,
            |e| &mut e.edges,
            |e| &mut e.wobble_speed,
        ];
        for (k, share) in shares.iter().enumerate() {
            for bad in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
                let all = errors(&drugged(|e| *share(e) = bad));
                assert!(all.contains("item.effects: a share"), "{k} {bad}: {all}");
            }
        }
        for bad in [f32::NAN, f32::INFINITY, 0.0, 11.0] {
            let all = errors(&drugged(|e| e.waves = bad));
            assert!(all.contains("item.effects: waves"), "{bad}: {all}");
        }
        let mut unknown = serde_json::to_value(drugged(|_| {})).unwrap()["role"]["effects"].take();
        assert!(serde_json::from_value::<Effects>(unknown.clone()).is_ok());
        unknown["strobe"] = 1.into();
        assert!(serde_json::from_value::<Effects>(unknown).is_err());
    }

    /// [`sample`] with a texture and effects that show it, `change`d.
    fn pictured(change: impl Fn(&mut Image)) -> Document {
        let mut image = Image {
            texture: 0,
            opacity: 1.0,
            size: 0.0,
            spin: 1.0,
            pulse: 0.5,
            zoom: 1.0,
            speed: 0.0,
        };
        change(&mut image);
        let mut item = drugged(|e| e.image = Some(image));
        item.textures = vec![Texture {
            name: "stars".into(),
            format: ImageFormat::Png,
            color_space: ColorSpace::Srgb,
            blob: BlobId([1; 32]),
        }];
        item
    }

    #[test]
    fn an_image_is_checked_and_survives_the_bytes() {
        let item = pictured(|_| {});
        assert_eq!(errors(&item), "");
        let bytes = cbor::to_vec(&item);
        assert_eq!(cbor::from_slice::<Document>(&bytes, 1 << 20, 1 << 20).unwrap(), item);
        // Without an image there is no key, so effects are the bytes that they were.
        let plain = serde_json::to_value(drugged(|_| {})).unwrap();
        assert!(plain["role"]["effects"].get("image").is_none(), "{}", plain["role"]);
        assert!(!cbor::to_vec(&drugged(|_| {})).windows(5).any(|w| w == b"image"));

        for bad in [1, u32::MAX] {
            let all = errors(&pictured(|i| i.texture = bad));
            assert!(all.contains("item.effects.image"), "{bad}: {all}");
        }
        let shares: [fn(&mut Image) -> &mut f32; 6] = [
            |i| &mut i.opacity,
            |i| &mut i.size,
            |i| &mut i.spin,
            |i| &mut i.pulse,
            |i| &mut i.zoom,
            |i| &mut i.speed,
        ];
        for (k, share) in shares.iter().enumerate() {
            for bad in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
                let all = errors(&pictured(|i| *share(i) = bad));
                assert!(all.contains("item.effects.image: a share"), "{k} {bad}: {all}");
            }
        }
        let effects = serde_json::to_value(item).unwrap()["role"]["effects"].take();
        let mut unknown = effects["image"].clone();
        assert!(serde_json::from_value::<Image>(unknown.clone()).is_ok());
        unknown["flash"] = 1.into();
        assert!(serde_json::from_value::<Image>(unknown).is_err());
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
        let mut pushing = sample();
        pushing.dynamics.global = sample_avatar().dynamics.colliders;
        assert!(!pushing.dynamics.global.is_empty());
        assert!(errors(&pushing).contains("dynamics.global"), "{}", errors(&pushing));
        let (item, avatar) = (ReadLimits::of(ContentKind::Item), ReadLimits::of(ContentKind::Avatar));
        assert!(item.max_total_bytes < avatar.max_total_bytes && item.max_decoded_bytes < avatar.max_decoded_bytes);
    }
}
