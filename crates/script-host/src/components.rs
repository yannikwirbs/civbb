//! What components, assets and sounds of a world its scripts read and change (ADR 0291).

use std::collections::{HashMap, HashSet};

use civbb_format::math::Vec3;

/// UTF-16 units of a text; a longer one stops the module.
pub(crate) const TEXT_UNITS: usize = 16 * 1024;
/// Names of material values.
pub(crate) const NAMES: usize = 4096;
/// Blend shapes an object has room for.
pub(crate) const SHAPES: u32 = 1024;
/// Material values kept; a new one past them is ignored.
const MATERIAL_VALUES: usize = 65_536;
/// Deeds kept until they are taken; more are only counted.
const DEEDS: usize = 256;

/// A component on an object. The numbers are part of the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    /// `MeshRenderer`.
    MeshRenderer = 0,
    /// `SkinnedMeshRenderer`.
    SkinnedMeshRenderer,
    /// `MeshFilter`.
    MeshFilter,
    /// `BoxCollider`.
    BoxCollider,
    /// `SphereCollider`.
    SphereCollider,
    /// `CapsuleCollider`.
    CapsuleCollider,
    /// `MeshCollider`.
    MeshCollider,
    /// `Rigidbody`.
    Rigidbody,
    /// `AudioSource`.
    AudioSource,
    /// `ReflectionProbe`.
    ReflectionProbe,
    /// UI text.
    Text,
    /// `VRC_Pickup`: something a hand can take (ADR 0303).
    Pickup,
}

impl Kind {
    /// Its bit in a mask of kinds.
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// Every kind's bit.
const ALL_KINDS: u32 = (Kind::Pickup.bit() << 1) - 1;

/// What an asset of the world's list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    /// A material.
    Material,
    /// A mesh.
    Mesh,
    /// A texture.
    Texture,
    /// A sound.
    Clip,
}

/// The type of a property's value, with the default of numbers and vectors (the same in all three parts).
#[derive(Clone, Copy)]
pub(crate) enum Type {
    Number(f32),
    Vector(f32),
    Asset(AssetKind),
    Text,
}

/// A property of a component. The numbers are part of the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Property {
    /// `Renderer.enabled`.
    RendererEnabled = 0,
    /// `Collider.enabled`.
    ColliderEnabled,
    /// `Collider.isTrigger`.
    ColliderIsTrigger,
    /// `Rigidbody.isKinematic`.
    RigidbodyIsKinematic,
    /// `AudioSource.volume`.
    AudioVolume,
    /// `AudioSource.pitch`.
    AudioPitch,
    /// `AudioSource.loop`.
    AudioLoop,
    /// `ReflectionProbe.mode`.
    ProbeMode,
    /// `ReflectionProbe.refreshMode`.
    ProbeRefreshMode,
    /// `ReflectionProbe.timeSlicingMode`.
    ProbeTimeSlicingMode,
    /// `SphereCollider.radius`.
    SphereRadius,
    /// `Rigidbody.velocity`.
    Velocity,
    /// `Rigidbody.angularVelocity`.
    AngularVelocity,
    /// `BoxCollider.center`.
    BoxCenter,
    /// `BoxCollider.size`.
    BoxSize,
    /// `Renderer.sharedMaterial`.
    SharedMaterial,
    /// `MeshFilter.sharedMesh`.
    SharedMesh,
    /// `AudioSource.clip`.
    AudioClip,
    /// `Text.text`.
    Text,
    /// `VRC_Pickup.pickupable`.
    Pickupable,
    /// `VRC_Pickup.DisallowTheft`.
    DisallowTheft,
    /// `VRC_Pickup.InteractionText`.
    InteractionText,
    /// `VRC_Pickup.UseText`.
    UseText,
    /// The number of the player who holds it, 0 for nobody; the host's, see [`Property::is_hosts`].
    Holder,
    /// The hand that holds it: 1 left, 2 right, 0 for none; the host's.
    Hand,
}

const RENDERERS: u32 = Kind::MeshRenderer.bit() | Kind::SkinnedMeshRenderer.bit();
const COLLIDERS: u32 =
    Kind::BoxCollider.bit() | Kind::SphereCollider.bit() | Kind::CapsuleCollider.bit() | Kind::MeshCollider.bit();
const BODY: u32 = Kind::Rigidbody.bit();
const AUDIO: u32 = Kind::AudioSource.bit();
const PROBE: u32 = Kind::ReflectionProbe.bit();
const BOX: u32 = Kind::BoxCollider.bit();
const PICKUP: u32 = Kind::Pickup.bit();

/// The kinds and the type of each property, by its number.
const TABLE: [(u32, Type); Property::ALL.len()] = [
    (RENDERERS, Type::Number(1.0)),
    (COLLIDERS, Type::Number(1.0)),
    (COLLIDERS, Type::Number(0.0)),
    (BODY, Type::Number(0.0)),
    (AUDIO, Type::Number(1.0)),
    (AUDIO, Type::Number(1.0)),
    (AUDIO, Type::Number(0.0)),
    (PROBE, Type::Number(0.0)),
    (PROBE, Type::Number(0.0)),
    (PROBE, Type::Number(0.0)),
    (Kind::SphereCollider.bit(), Type::Number(0.5)),
    (BODY, Type::Vector(0.0)),
    (BODY, Type::Vector(0.0)),
    (BOX, Type::Vector(0.0)),
    (BOX, Type::Vector(1.0)),
    (RENDERERS, Type::Asset(AssetKind::Material)),
    (Kind::MeshFilter.bit(), Type::Asset(AssetKind::Mesh)),
    (AUDIO, Type::Asset(AssetKind::Clip)),
    (Kind::Text.bit(), Type::Text),
    (PICKUP, Type::Number(1.0)),
    (PICKUP, Type::Number(0.0)),
    (PICKUP, Type::Text),
    (PICKUP, Type::Text),
    (PICKUP, Type::Number(0.0)),
    (PICKUP, Type::Number(0.0)),
];

impl Property {
    /// Every property, in the order of its numbers.
    pub const ALL: [Self; 25] = [
        Self::RendererEnabled,
        Self::ColliderEnabled,
        Self::ColliderIsTrigger,
        Self::RigidbodyIsKinematic,
        Self::AudioVolume,
        Self::AudioPitch,
        Self::AudioLoop,
        Self::ProbeMode,
        Self::ProbeRefreshMode,
        Self::ProbeTimeSlicingMode,
        Self::SphereRadius,
        Self::Velocity,
        Self::AngularVelocity,
        Self::BoxCenter,
        Self::BoxSize,
        Self::SharedMaterial,
        Self::SharedMesh,
        Self::AudioClip,
        Self::Text,
        Self::Pickupable,
        Self::DisallowTheft,
        Self::InteractionText,
        Self::UseText,
        Self::Holder,
        Self::Hand,
    ];

    /// The property of this number.
    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL.get(number as usize).copied()
    }

    /// The kinds that have it, as a mask.
    pub fn kinds(self) -> u32 {
        TABLE[self as usize].0
    }

    /// Whether the host alone writes it, through [`Frame::held`](crate::Frame::held): scripts only read it.
    pub fn is_hosts(self) -> bool {
        matches!(self, Self::Holder | Self::Hand)
    }

    pub(crate) fn value_type(self) -> Type {
        TABLE[self as usize].1
    }

    /// The value where nobody has filled one in, as Unity has it.
    pub fn default(self) -> Value {
        match self.value_type() {
            Type::Number(n) => Value::Number(n),
            Type::Vector(n) => Value::Vector([n; 3]),
            Type::Asset(_) => Value::Asset(None),
            Type::Text => Value::Text(String::new()),
        }
    }
}

/// The value of a property, a blend shape or a material value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A number; bools are 0 and 1, enums their number.
    Number(f32),
    /// Three numbers.
    Vector([f32; 3]),
    /// Four numbers: a material's vector or colour.
    Color([f32; 4]),
    /// An asset by its index in the list, or none.
    Asset(Option<u32>),
    /// A text.
    Text(String),
    /// A material's matrix, column after column.
    Matrix([f32; 16]),
}

impl Value {
    fn finite(&self) -> bool {
        let all = |v: &[f32]| v.iter().all(|c| c.is_finite());
        match self {
            Self::Number(n) => n.is_finite(),
            Self::Vector(v) => all(v),
            Self::Color(v) => all(v),
            Self::Matrix(v) => all(v),
            Self::Asset(_) | Self::Text(_) => true,
        }
    }
}

/// What of a scene has a value; objects and assets by index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A property of an object's component.
    Property(u32, Property),
    /// The weight of an object's blend shape.
    BlendShape(u32, u32),
    /// A material's value of this name.
    Material(u32, String),
}

/// Something the scripts did that is not a value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    /// `AudioSource.Play` on this object.
    Play(u32),
    /// `AudioSource.Stop` on this object.
    Stop(u32),
    /// `AudioSource.PlayOneShot`.
    OneShot {
        /// The object with the source.
        object: u32,
        /// The sound.
        clip: u32,
        /// How loud.
        volume: f32,
    },
    /// `AudioSource.PlayClipAtPoint`.
    PlayAt {
        /// The sound.
        clip: u32,
        /// Where, in the scene's axes.
        at: Vec3,
        /// How loud.
        volume: f32,
    },
    /// `ReflectionProbe.RenderProbe` on this object.
    RenderProbe(u32),
    /// `VRC_Pickup.Drop`: the hand that holds this object is to let go of it.
    Drop(u32),
    /// `VRCPlayerApi.PlayHapticEventInHand` for the local player.
    Pulse {
        /// 1 left, 2 right.
        hand: u32,
        /// How long.
        seconds: f32,
        /// How strong.
        amplitude: f32,
        /// How fast it shakes, in Hz.
        frequency: f32,
    },
}

/// The deeds since they were last taken.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deeds {
    /// The first ones, in order.
    pub list: Vec<Deed>,
    /// How many more there were.
    pub dropped: u64,
}

/// A value's place, with a material value's name as its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Property(u32, Property),
    Shape(u32, u32),
    Material(u32, u32),
}

/// The components of a scene's objects, its world's assets, and the values that have been set.
#[derive(Clone, Debug, Default)]
pub struct Components {
    kinds: Vec<u32>,
    assets: Vec<AssetKind>,
    values: HashMap<(u32, Property), Value>,
    shapes: HashMap<(u32, u32), f32>,
    material: HashMap<(u32, u32), Value>,
    names: Vec<String>,
    numbers: HashMap<String, u32>,
    changed: Vec<Key>,
    is_changed: HashSet<Key>,
    deeds: Deeds,
}

impl Components {
    /// `kinds` has a mask for each object; the caller has checked the lengths.
    pub(crate) fn new(kinds: Vec<u32>, assets: Vec<AssetKind>) -> Option<Self> {
        kinds.iter().all(|k| k & !ALL_KINDS == 0).then(|| Self {
            kinds,
            assets,
            ..Self::default()
        })
    }

    /// Whether the object has a component of one of these kinds.
    pub(crate) fn has(&self, object: u32, kinds: u32) -> bool {
        self.kinds.get(object as usize).is_some_and(|k| k & kinds != 0)
    }

    /// The type of the asset at this index.
    pub(crate) fn asset(&self, index: u32) -> Option<AssetKind> {
        self.assets.get(index as usize).copied()
    }

    /// The number of this name, from 0, given now if it is new; `None` if there is no room for another.
    pub(crate) fn name_number(&mut self, name: String) -> Option<u32> {
        if let Some(&number) = self.numbers.get(&name) {
            return Some(number);
        }
        if self.names.len() >= NAMES {
            return None;
        }
        let number = self.names.len() as u32;
        self.names.push(name.clone());
        self.numbers.insert(name, number);
        Some(number)
    }

    /// Whether a name has this number.
    pub(crate) fn is_name(&self, number: u32) -> bool {
        (number as usize) < self.names.len()
    }

    /// What has been set at this place.
    pub(crate) fn value(&self, key: Key) -> Option<Value> {
        match key {
            Key::Property(o, p) => self.values.get(&(o, p)).cloned(),
            Key::Shape(o, s) => self.shapes.get(&(o, s)).map(|&w| Value::Number(w)),
            Key::Material(m, n) => self.material.get(&(m, n)).cloned(),
        }
    }

    /// The text of a text property, without a copy.
    pub(crate) fn text(&self, object: u32, property: Property) -> &str {
        match self.values.get(&(object, property)) {
            Some(Value::Text(text)) => text,
            _ => "",
        }
    }

    /// Keeps a value that fits its place. False if there is no room for it.
    fn put(&mut self, key: Key, value: Value) -> bool {
        match (key, value) {
            (Key::Property(o, p), value) => {
                self.values.insert((o, p), value);
            }
            (Key::Shape(o, s), Value::Number(weight)) => {
                self.shapes.insert((o, s), weight);
            }
            (Key::Shape(..), _) => return false,
            (Key::Material(m, n), value) => {
                if self.material.len() >= MATERIAL_VALUES && !self.material.contains_key(&(m, n)) {
                    return false;
                }
                self.material.insert((m, n), value);
            }
        }
        true
    }

    /// Says who holds an object and with which hand, 0 and 0 for nobody; nothing for an object without a pickup.
    /// It is not listed as a change.
    pub(crate) fn hold(&mut self, object: u32, player: u32, hand: u32) {
        if self.has(object, Kind::Pickup.bit()) {
            for (property, number) in [(Property::Holder, player), (Property::Hand, hand)] {
                self.put(Key::Property(object, property), Value::Number(number as f32));
            }
        }
    }

    /// A script's write of a value whose type the caller has checked; what is not finite is ignored.
    pub(crate) fn write(&mut self, key: Key, value: Value) {
        if value.finite() && self.put(key, value) && self.is_changed.insert(key) {
            self.changed.push(key);
        }
    }

    pub(crate) fn deed(&mut self, deed: Deed) {
        let finite = match deed {
            Deed::OneShot { volume, .. } => volume.is_finite(),
            Deed::PlayAt { at, volume, .. } => volume.is_finite() && at.iter().all(|c| c.is_finite()),
            Deed::Pulse {
                seconds,
                amplitude,
                frequency,
                ..
            } => [seconds, amplitude, frequency].iter().all(|v| v.is_finite()),
            Deed::Play(_) | Deed::Stop(_) | Deed::RenderProbe(_) | Deed::Drop(_) => true,
        };
        if !finite {
        } else if self.deeds.list.len() < DEEDS {
            self.deeds.list.push(deed);
        } else {
            self.deeds.dropped += 1;
        }
    }

    /// Whether `value` is an asset of this type, or none.
    fn is_asset(&self, value: &Value, kind: AssetKind) -> bool {
        matches!(value, Value::Asset(a) if a.is_none_or(|i| self.asset(i) == Some(kind)))
    }

    /// Sets a value from the host's side; it is not listed by [`Components::take_changes`]. False, and nothing set, if
    /// the target does not exist, the value's type does not fit it, it is not finite, or there is no room for it. So is a property that [`Property::is_hosts`]: what a file says
    /// must not decide who holds a thing.
    pub fn set(&mut self, target: &Target, value: Value) -> bool {
        if !value.finite() {
            return false;
        }
        let key = match *target {
            Target::Property(o, p) => {
                let fits = match (p.value_type(), &value) {
                    (Type::Number(_), Value::Number(_)) | (Type::Vector(_), Value::Vector(_)) => true,
                    (Type::Asset(kind), value) => self.is_asset(value, kind),
                    (Type::Text, Value::Text(t)) => t.encode_utf16().count() <= TEXT_UNITS,
                    _ => false,
                };
                (fits && !p.is_hosts() && self.has(o, p.kinds())).then_some(Key::Property(o, p))
            }
            Target::BlendShape(o, s) => {
                let fits = matches!(value, Value::Number(_)) && s < SHAPES;
                (fits && self.has(o, Kind::SkinnedMeshRenderer.bit())).then_some(Key::Shape(o, s))
            }
            Target::Material(m, ref name) => {
                let fits = matches!(value, Value::Number(_) | Value::Color(_) | Value::Matrix(_))
                    || self.is_asset(&value, AssetKind::Texture);
                (fits && self.asset(m) == Some(AssetKind::Material))
                    .then(|| self.name_number(name.clone()))
                    .flatten()
                    .map(|n| Key::Material(m, n))
            }
        };
        key.is_some_and(|key| self.put(key, value))
    }

    /// The value of a target: what was set, else the default. `None` for a target that does not exist and for a
    /// material value nobody has set.
    pub fn get(&self, target: &Target) -> Option<Value> {
        match *target {
            Target::Property(o, p) => self
                .has(o, p.kinds())
                .then(|| self.value(Key::Property(o, p)).unwrap_or_else(|| p.default())),
            Target::BlendShape(o, s) => (s < SHAPES && self.has(o, Kind::SkinnedMeshRenderer.bit()))
                .then(|| self.value(Key::Shape(o, s)).unwrap_or(Value::Number(0.0))),
            Target::Material(m, ref name) => self.value(Key::Material(m, *self.numbers.get(name)?)),
        }
    }

    /// The values the scripts wrote since the last call, each once with its value now, in the order of the first write.
    pub fn take_changes(&mut self) -> Vec<(Target, Value)> {
        self.is_changed.clear();
        let changed = std::mem::take(&mut self.changed);
        changed
            .into_iter()
            .filter_map(|key| {
                let target = match key {
                    Key::Property(o, p) => Target::Property(o, p),
                    Key::Shape(o, s) => Target::BlendShape(o, s),
                    Key::Material(m, n) => Target::Material(m, self.names.get(n as usize)?.clone()),
                };
                Some((target, self.value(key)?))
            })
            .collect()
    }

    /// The deeds since the last call.
    pub fn take_deeds(&mut self) -> Deeds {
        std::mem::take(&mut self.deeds)
    }
}
