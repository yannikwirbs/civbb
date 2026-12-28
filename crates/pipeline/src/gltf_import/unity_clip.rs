//! Unity dialect 1's clips and avatar masks lowered to typed targets (ADR 0089), with the mask VRChat gives FX (ADR 0262):
//! `/`-separated node paths and Unity properties resolve to nodes, meshes, blend shapes, state entries and constraints; curves that resolve to nothing
//! are reported and dropped.

use std::collections::{BTreeMap, HashMap, HashSet};

use civbb_format::animator::{
    Animator, AudioProperty, Clip, Curve, EulerOrder, HumanoidProperty, Key, Mask, MeshProperty, Motion, NodeProperty,
    RootSettings, Target, Unwritten,
};
use civbb_format::audio::AudioSource;
use civbb_format::constraint::{Constraint, ConstraintField, ConstraintType};
use civbb_format::hierarchy::{Node, NodeIndex};
use civbb_format::material::{Material, MaterialField};
use civbb_format::math::Vec3;
use civbb_format::mesh::{Mesh, MeshIndex};
use civbb_format::state::{Platform, StateTable};
use serde::Deserialize;
use serde_json::Value;

use super::unity_material::Family;

mod hdr;
mod material;
mod shade;

pub(super) use hdr::{Emitted, bound_hdr};
pub(super) use material::{Bake, bake};

/// A clip as dialect 1 writes it (`X_animator.clips`).
#[derive(Deserialize)]
pub(super) struct XClip {
    name: String,
    length: f32,
    looping: bool,
    #[serde(default)]
    root: Option<RootSettings>,
    #[serde(default)]
    reference_time: f32,
    curves: Vec<XCurve>,
}

#[derive(Deserialize)]
struct XCurve {
    binding: XBinding,
    keys: Vec<Key>,
}

/// A node path (names below the root joined by `/`; empty for the root and for parameters) and a property.
#[derive(Deserialize)]
struct XBinding {
    path: String,
    property: XProperty,
}

/// Dialect 1's properties, in its units: Euler degrees applied Z, X, Y, blend shape weights 0 to 100.
/// [`Unit`] converts them.
#[derive(Deserialize)]
enum XProperty {
    Position(u8),
    Rotation(u8),
    EulerRotation(u8),
    Scale(u8),
    Muscle(String),
    RootMotion(u8),
    BlendShape(String),
    Active,
    RendererEnabled,
    Material(String),
    MaterialSlot(u8),
    Parameter(String),
    Constraint {
        kind: ConstraintType,
        field: ConstraintField,
    },
    Component {
        component: String,
        property: String,
    },
}

/// What paths and names resolve against.
pub(super) struct Scope<'a> {
    pub nodes: &'a [Node],
    pub node_meshes: &'a HashMap<NodeIndex, usize>,
    pub meshes: &'a [Mesh],
    pub state: &'a StateTable,
    pub constraints: &'a [Constraint],
    pub audio: &'a [AudioSource],
    pub materials: &'a [Material],
    /// Each material's shader family, where it came from Unity.
    pub families: &'a [Option<Family>],
    /// Each material's emission colour and the factors on it, where there are any.
    pub emitted: &'a [Option<Emitted>],
    /// What each material's shade is, times its lit colour, where it has the lit colour in it.
    pub shaded: &'a [Option<Vec3>],
    /// The shade textures that have the main texture and `_Color` in them (`liltoon_shadow_tex`).
    pub mixed: &'a [u32],
    /// Longest name a path can match, in bytes.
    pub string_len: usize,
}

/// Each node's path, `None` when it is longer than `max` bytes (no binding can name it).
fn paths(nodes: &[Node], max: usize) -> Vec<Option<String>> {
    let mut paths: Vec<Option<String>> = Vec::with_capacity(nodes.len());
    for n in nodes {
        paths.push(match n.parent {
            None => Some(String::new()),
            Some(0) => Some(n.name.clone()),
            Some(p) => paths[p as usize].as_ref().map(|p| format!("{p}/{}", n.name)),
        });
        if paths.last().expect("pushed").as_ref().is_some_and(|p| p.len() > max) {
            *paths.last_mut().expect("pushed") = None;
        }
    }
    paths
}

/// The nodes whose renderer's `_UseEmission` a clip of `animator` (`X_animator`) animates.
pub(super) fn switchers(animator: &Value, nodes: &[Node], string_len: usize) -> HashSet<NodeIndex> {
    let mut names = HashSet::new();
    for clip in animator["clips"].as_array().into_iter().flatten() {
        for curve in clip["curves"].as_array().into_iter().flatten() {
            let binding = &curve["binding"];
            if binding["property"]["Material"] == "_UseEmission"
                && let Some(path) = binding["path"].as_str()
            {
                names.insert(path);
            }
        }
    }
    let mut found = HashSet::new();
    for (i, path) in paths(nodes, string_len).iter().enumerate() {
        // The first node of a path, as everywhere.
        if path.as_deref().is_some_and(|p| names.remove(p)) {
            found.insert(i as NodeIndex);
        }
    }
    found
}

/// Clips with typed targets, one warning per reason curves were dropped for, and the material values the clips imply
/// ([`bake`] them).
pub(super) fn lower(clips: Vec<XClip>, s: &Scope) -> (Vec<Clip>, Vec<String>, Vec<Bake>) {
    // Paths resolve to the first node with that path, as Unity's `Transform.Find` does.
    let mut by_path: HashMap<String, NodeIndex> = HashMap::new();
    for (i, p) in paths(s.nodes, s.string_len).into_iter().enumerate() {
        if let Some(p) = p {
            by_path.entry(p).or_insert(i as NodeIndex);
        }
    }
    let mut dropped: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut clips: Vec<Clip> = clips
        .into_iter()
        .map(|c| Clip {
            name: c.name,
            length: c.length,
            looping: c.looping,
            root: c.root,
            reference_time: c.reference_time,
            curves: (c.curves.into_iter())
                .filter_map(|x| match target(x.binding, s, &by_path) {
                    Ok((target, unit)) => Some(Curve {
                        target,
                        keys: x.keys.into_iter().map(|k| unit.key(k)).collect(),
                    }),
                    Err(reason) => {
                        *dropped.entry(reason).or_default() += 1;
                        None
                    }
                })
                .collect(),
        })
        .collect();
    let (bakes, lost) = material::finish(&mut clips, s);
    let warnings = (dropped.into_iter())
        .map(|(reason, n)| format!("X_animator: {n} curves dropped: {reason}"))
        .chain(material::moved_alone(&clips, s))
        .chain(lost)
        .collect();
    (clips, warnings, bakes)
}

/// How a dialect 1 value becomes a native one; keys are linear in it, so tangents convert like values.
#[derive(Clone, Copy)]
enum Unit {
    Same,
    /// Unity's 0 to 100 to 0 to 1.
    Percent,
    Degrees,
    /// Smoothness to roughness.
    OneMinus,
}

impl Unit {
    fn key(self, k: Key) -> Key {
        let f = |v: f32| match self {
            Unit::Same => v,
            Unit::Percent => v / 100.0,
            Unit::Degrees => v.to_radians(),
            Unit::OneMinus => -v,
        };
        Key {
            time: k.time,
            value: if let Unit::OneMinus = self {
                1.0 - k.value
            } else {
                f(k.value)
            },
            in_tangent: f(k.in_tangent),
            out_tangent: f(k.out_tangent),
        }
    }
}

fn target(b: XBinding, s: &Scope, by_path: &HashMap<String, NodeIndex>) -> Result<(Target, Unit), &'static str> {
    let unit = match b.property {
        XProperty::BlendShape(_) => Unit::Percent,
        XProperty::EulerRotation(_) => Unit::Degrees,
        _ => Unit::Same,
    };
    let t = resolve(b, s, by_path)?;
    let unit = match t {
        Target::Mesh {
            property:
                MeshProperty::Material {
                    field: MaterialField::Roughness,
                    ..
                },
            ..
        } => Unit::OneMinus,
        _ => unit,
    };
    Ok((t, unit))
}

fn resolve(b: XBinding, s: &Scope, by_path: &HashMap<String, NodeIndex>) -> Result<Target, &'static str> {
    match b.property {
        XProperty::Parameter(name) => {
            // VRChat's built-ins are platform values under native names (ADR 0096), read-only to content.
            let platform = Platform::from_vrchat_name(&name).and_then(|p| s.state.find(p.name()));
            if platform.is_some() || Platform::from_name(&name).is_some() {
                return Err("writes a platform value");
            }
            return s
                .state
                .find(&name)
                .map(|entry| Target::Entry { entry })
                .ok_or("no such parameter");
        }
        XProperty::Muscle(name) => {
            let m = civbb_anim::muscle::find(&name).ok_or("no such muscle")?;
            return Ok(Target::Humanoid {
                property: civbb_anim::muscle::property(m),
            });
        }
        XProperty::RootMotion(i) => {
            return Ok(Target::Humanoid {
                property: HumanoidProperty::Body { component: i },
            });
        }
        XProperty::Component {
            ref component,
            ref property,
        } if audio_property(component, property).is_none() => return Err("unsupported component property"),
        _ => {}
    }
    let node = *by_path.get(&b.path).ok_or("no node at path")?;
    let on_node = |property| Ok(Target::Node { node, property });
    let mesh = s.node_meshes.get(&node).map(|&m| m as MeshIndex);
    let on_mesh = |property| {
        let mesh = mesh.ok_or("no mesh at path")?;
        Ok(Target::Mesh { mesh, property })
    };
    match b.property {
        XProperty::Position(i) => on_node(NodeProperty::Translation { component: i }),
        XProperty::Rotation(i) => on_node(NodeProperty::Rotation { component: i }),
        XProperty::EulerRotation(axis) => on_node(NodeProperty::EulerRotation {
            axis,
            order: EulerOrder::Zxy,
        }),
        XProperty::Scale(i) => on_node(NodeProperty::Scale { component: i }),
        XProperty::Active => on_node(NodeProperty::Active),
        XProperty::RendererEnabled => on_mesh(MeshProperty::Visible),
        XProperty::BlendShape(name) => {
            let m = mesh.ok_or("no mesh at path")?;
            let shapes = &s.meshes[m as usize].blend_shapes;
            let i = shapes.iter().position(|x| x.name == name).ok_or("no such blendshape")?;
            on_mesh(MeshProperty::Weight { shape: i as u32 })
        }
        XProperty::Material(name) => material::target(&name, mesh.ok_or("no mesh at path")?, s.meshes, s.families),
        XProperty::MaterialSlot(i) => on_mesh(MeshProperty::MaterialSlot { submesh: i }),
        XProperty::Constraint { kind, field } => {
            let i = (s.constraints.iter())
                .position(|c| c.target == node && ConstraintType::of(&c.kind) == Some(kind))
                .ok_or("no such constraint on the node")?;
            Ok(Target::Constraint {
                constraint: i as u32,
                field,
            })
        }
        XProperty::Component { component, property } => {
            // Curves name the object, not the component: the first source on it, as the exporter's actions do.
            let i = (s.audio.iter())
                .position(|a| a.node == node)
                .ok_or("no audio source at path")?;
            Ok(Target::Audio {
                source: i as u32,
                property: audio_property(&component, &property).expect("checked above"),
            })
        }
        XProperty::Parameter(_) | XProperty::Muscle(_) | XProperty::RootMotion(_) => unreachable!("handled above"),
    }
}

fn audio_property(component: &str, property: &str) -> Option<AudioProperty> {
    match (component, property) {
        ("AudioSource", "m_Volume") => Some(AudioProperty::Volume),
        ("AudioSource", "m_Pitch") => Some(AudioProperty::Pitch),
        ("AudioSource", "m_Enabled") => Some(AudioProperty::Enabled),
        _ => None,
    }
}

/// What dialect 1's layers mean in VRChat (ADR 0262). Without a mask on the FX controller or its first layer, FX moves no
/// muscle; the exporter has put such a mask on every layer, so the first one tells. Only layers that would move some get
/// ours: a mask keeps toggles from being collapsed. And a layer without states, which older exports write as a state
/// `(empty)` with Write Defaults off, writes nothing.
pub(super) fn vrchat_layers(a: &mut Animator, clips: &[XClip]) {
    fn human(m: &Motion, clips: &[XClip]) -> bool {
        match m {
            Motion::Clip { clip } => clips.get(*clip as usize).is_some_and(|c| {
                let mut properties = c.curves.iter().map(|x| &x.binding.property);
                properties.any(|p| matches!(p, XProperty::Muscle(_) | XProperty::RootMotion(_)))
            }),
            Motion::BlendTree(t) => t.children.iter().any(|c| human(&c.motion, clips)),
        }
    }
    for l in &mut a.layers {
        if let [s] = l.state_machine.states.as_mut_slice()
            && s.name == "(empty)"
            && s.motion.is_none()
        {
            s.unwritten = Unwritten::Rest;
        }
    }
    let fx = a.groups.iter().position(|g| g.name == "FX");
    let mut layers = (a.layers.iter_mut())
        .filter(|l| Some(l.group as usize) == fx)
        .peekable();
    if layers.peek().is_none_or(|first| first.mask.is_some()) {
        return;
    }
    for l in layers {
        let moves = l.state_machine.states.iter().any(|s| match &s.motion {
            Some(m) => human(m, clips),
            None => s.unwritten == Unwritten::Hold,
        });
        if moves {
            l.mask.get_or_insert_with(Mask::default).body_parts.clear();
        }
    }
}

/// Rewrites dialect 1's avatar mask transform paths (`X_animator.animator.layers[].mask.transforms`) as the nodes
/// with those paths; paths no node has are dropped.
pub(super) fn mask_nodes(animator: &mut Value, nodes: &[Node], string_len: usize) {
    let paths = paths(nodes, string_len);
    let layers = animator.get_mut("layers").and_then(Value::as_array_mut);
    for layer in layers.into_iter().flatten() {
        let Some(t) = layer.pointer_mut("/mask/transforms").filter(|t| t.is_array()) else {
            continue;
        };
        let names: HashSet<&str> = t.as_array().expect("array").iter().filter_map(Value::as_str).collect();
        let nodes: Vec<NodeIndex> = (paths.iter().enumerate())
            .filter(|(_, p)| p.as_deref().is_some_and(|p| names.contains(&p)))
            .map(|(i, _)| i as NodeIndex)
            .collect();
        *t = Value::from(nodes);
    }
}
