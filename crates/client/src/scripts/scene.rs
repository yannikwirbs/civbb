//! What of a world's script list the client works with: what the scripts start from, and what their changes mean
//! (ADR 0296).

use std::collections::HashMap;

use civbb_format::Document;
use civbb_format::audio::AudioClipIndex;
use civbb_format::world::{Asset, StartValue};
use civbb_script_host::{AssetKind, Error, Property, Scene, Target, Value};

use super::paint::Paint;
use crate::island::Change;

/// Why a node's meshes don't block: its collider is off, or a trigger.
pub(super) const OFF: u8 = 1;
pub(super) const TRIGGER: u8 = 2;

/// What one value means for what is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sorted {
    Island(Change),
    /// Whether this reason ([`OFF`], [`TRIGGER`]) keeps the node from blocking.
    Passable(u32, u8, bool),
    /// Whether a hand can take the node.
    Pickupable(u32, bool),
    /// Nothing shows this yet.
    NotShown(&'static str),
}

/// The part of the list that goes to the scripts' thread.
#[derive(Default)]
pub(super) struct Start {
    /// Per node, the mask of its components.
    kinds: Vec<u32>,
    assets: Vec<AssetKind>,
    values: Vec<(Target, Value)>,
}

impl Start {
    /// Per node, the mask of its components.
    pub(super) fn kinds(&self) -> &[u32] {
        &self.kinds
    }

    /// `scene` with the components and their start values.
    pub(super) fn fill(self, scene: Scene) -> Result<Scene, Error> {
        let mut scene = scene.with_components(self.kinds, self.assets)?;
        for (target, value) in self.values {
            // What does not fit is left out (ADR 0294).
            scene.components_mut().set(&target, value);
        }
        Ok(scene)
    }
}

/// A start value of the list as the scripts have it.
fn started(value: &StartValue) -> Value {
    match value {
        StartValue::Number(n) => Value::Number(*n),
        StartValue::Vector(v) => Value::Vector(*v),
        StartValue::Color(c) => Value::Color(*c),
        StartValue::Asset(a) => Value::Asset(Some(*a)),
        StartValue::Text(t) => Value::Text(t.clone()),
    }
}

/// The part the client keeps.
#[derive(Default)]
pub(super) struct Listed {
    pub(super) assets: Vec<Asset>,
    /// The materials scripts can set values of.
    pub(super) paint: Paint,
    /// Per node with a mesh at the start, its asset.
    meshes: HashMap<u32, u32>,
    /// The nodes that carry a mesh for the list alone.
    spare: Vec<u32>,
}

impl Listed {
    /// The list of `world`, split.
    pub(super) fn of(world: &Document) -> (Self, Option<Start>) {
        let Some(scripts) = world.world().and_then(|w| w.scripts.as_ref()) else {
            return Default::default();
        };
        let mut listed = Self {
            assets: scripts.assets.clone(),
            paint: Paint::of(world, &scripts.assets, &scripts.names),
            meshes: HashMap::new(),
            spare: (scripts.assets.iter())
                .filter_map(|a| match *a {
                    Asset::Mesh(mesh) => Some(world.meshes.get(mesh as usize)?.node),
                    _ => None,
                })
                .filter(|node| scripts.objects.binary_search_by_key(node, |o| o.node).is_err())
                .collect(),
        };
        let mut start = Start {
            kinds: vec![0; world.hierarchy.nodes.len()],
            assets: (scripts.assets.iter())
                .map(|a| match a {
                    Asset::Material(_) => AssetKind::Material,
                    Asset::Mesh(_) => AssetKind::Mesh,
                    Asset::Texture(_) => AssetKind::Texture,
                    Asset::Clip(_) => AssetKind::Clip,
                })
                .collect(),
            values: Vec::new(),
        };
        for object in &scripts.objects {
            let Some(kinds) = start.kinds.get_mut(object.node as usize) else {
                continue;
            };
            *kinds = object.kinds;
            for (number, value) in &object.values {
                let Some(property) = Property::from_number(*number) else {
                    continue;
                };
                if property.kinds() & object.kinds == 0 {
                    continue;
                }
                let value = started(value);
                if let (Property::SharedMesh, &Value::Asset(Some(a))) = (property, &value) {
                    listed.meshes.insert(object.node, a);
                }
                start.values.push((Target::Property(object.node, property), value));
            }
        }
        for name in &scripts.names {
            if let Some(value) = &name.start {
                let target = Target::Material(name.material, name.name.clone());
                start.values.push((target, started(value)));
            }
        }
        // Unity's blendshape weights go to 100.
        for mesh in &world.meshes {
            for (i, shape) in (0..).zip(&mesh.blend_shapes) {
                let weight = Value::Number(shape.default_weight * 100.0);
                start.values.push((Target::BlendShape(mesh.node, i), weight));
            }
        }
        (listed, Some(start))
    }

    /// The index in the document of the clip that asset `index` is.
    pub(super) fn clip(&self, index: u32) -> Option<AudioClipIndex> {
        match self.assets.get(index as usize) {
            Some(&Asset::Clip(clip)) => Some(clip),
            _ => None,
        }
    }

    /// Frees the meshes that only the list names: they hang from a node of their own, which is none of the scripts'
    /// objects and never shows them (ADR 0294), so that an object can.
    pub(super) fn spare(&self) -> Vec<Change> {
        self.spare.iter().map(|&node| Change::Mesh(node, Some(None))).collect()
    }

    /// The nodes whose start values keep them from blocking, with the reason.
    pub(super) fn passable<'a>(&'a self, start: &'a Start) -> impl Iterator<Item = (u32, u8)> + 'a {
        (start.values.iter()).filter_map(|(target, value)| match self.sort(target, value) {
            Some(Sorted::Passable(node, why, true)) => Some((node, why)),
            _ => None,
        })
    }

    /// What the start values say about whether nodes can be taken.
    pub(super) fn pickupable<'a>(&'a self, start: &'a Start) -> impl Iterator<Item = (u32, bool)> + 'a {
        (start.values.iter()).filter_map(|(target, value)| match self.sort(target, value) {
            Some(Sorted::Pickupable(node, on)) => Some((node, on)),
            _ => None,
        })
    }

    /// What `value` at `target` means; `None` for what needs nothing here.
    pub(super) fn sort(&self, target: &Target, value: &Value) -> Option<Sorted> {
        let (node, property) = match *target {
            Target::BlendShape(node, shape) => {
                let &Value::Number(weight) = value else { return None };
                return Some(Sorted::Island(Change::Weight(node, shape, weight / 100.0)));
            }
            // `Paint` takes these.
            Target::Material(..) => return None,
            Target::Property(node, property) => (node, property),
        };
        let set = matches!(value, &Value::Number(n) if n != 0.0);
        let asset = match *value {
            Value::Asset(a) => a,
            _ => None,
        };
        let listed = asset.and_then(|a| self.assets.get(a as usize));
        Some(match property {
            Property::RendererEnabled => Sorted::Island(Change::Enabled(node, set)),
            Property::ColliderEnabled => Sorted::Passable(node, OFF, !set),
            Property::ColliderIsTrigger => Sorted::Passable(node, TRIGGER, set),
            Property::SharedMaterial => {
                let material = match listed {
                    Some(&Asset::Material(m)) => Some(m),
                    _ => None,
                };
                Sorted::Island(Change::Material(node, material))
            }
            Property::SharedMesh => {
                let mesh = match listed {
                    Some(&Asset::Mesh(m)) => Some(m),
                    _ => None,
                };
                let own = self.meshes.get(&node).copied() == asset;
                Sorted::Island(Change::Mesh(node, (!own).then_some(mesh)))
            }
            // `sound::hear` takes these.
            Property::AudioVolume | Property::AudioPitch | Property::AudioLoop | Property::AudioClip => return None,
            Property::RigidbodyIsKinematic | Property::Velocity | Property::AngularVelocity => {
                Sorted::NotShown("a rigidbody")
            }
            Property::ProbeMode | Property::ProbeRefreshMode | Property::ProbeTimeSlicingMode => {
                Sorted::NotShown("a reflection probe")
            }
            Property::SphereRadius => Sorted::NotShown("a sphere collider's radius"),
            Property::BoxCenter => Sorted::NotShown("a box collider's center"),
            Property::BoxSize => Sorted::NotShown("a box collider's size"),
            Property::Text => Sorted::NotShown("a text"),
            Property::InteractionText | Property::UseText => Sorted::NotShown("a pickup's text"),
            Property::Pickupable => Sorted::Pickupable(node, set),
            // Theft has no rule here yet, and scripts cannot write the other two.
            Property::DisallowTheft | Property::Holder | Property::Hand => return None,
        })
    }
}
