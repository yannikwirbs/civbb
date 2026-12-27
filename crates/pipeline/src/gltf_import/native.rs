//! The native `CIVBB_*` extensions (ADRs 0086, 0101): document parts at the root, node flags on nodes, toon
//! materials on materials, each the format model's JSON with glTF indices and a `version`.
//!
//! A malformed extension, an unknown version or an index outside the glTF document fails the import; `validate`
//! then checks the rest.

use civbb_format::animator::{Animator, Clip, Motion, Target};
use civbb_format::constraint::{Constraint, ConstraintKind, WorldUp};
use civbb_format::dynamics::{Contacts, Dynamics};
use civbb_format::face::EyeDriver;
use civbb_format::hierarchy::NodeIndex;
use civbb_format::material::{ColorSpace, MaterialModel, TextureSlot, Toon};
use civbb_format::mesh::FirstPerson;
use civbb_format::state::StateTable;
use civbb_format::{Avatar, Document, Role};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::Importer;
use super::audio::AudioExtension;

/// Root-level extensions.
pub(super) const NAMES: [&str; 7] = [
    "CIVBB_avatar",
    "CIVBB_state",
    "CIVBB_behaviour",
    "CIVBB_constraints",
    "CIVBB_dynamics",
    "CIVBB_contacts",
    "CIVBB_audio",
];

/// `CIVBB_behaviour`: the layered state machine and the clips it plays.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Behaviour {
    /// The state machine; absent when nothing plays.
    #[serde(default)]
    animator: Option<Animator>,
    /// Clips, indexed after the glTF animations.
    #[serde(default)]
    clips: Vec<Clip>,
}

/// `CIVBB_constraints`: transform constraints.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Constraints {
    /// In the order curves index them.
    constraints: Vec<Constraint>,
}

/// `CIVBB_node`: what a glTF node lacks.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NodeFlags {
    /// Whether the node starts active.
    #[serde(default = "yes")]
    active: bool,
    /// First-person visibility of the node's mesh; only on a node carrying a mesh.
    #[serde(default)]
    first_person: FirstPerson,
    /// Whether the node's mesh starts not drawn, until a clip makes it visible; only on a node carrying a mesh.
    #[serde(default)]
    hidden: bool,
}

fn yes() -> bool {
    true
}

/// `CIVBB_materials_toon`: the toon model; name, alpha and double-sidedness stay core glTF. Only its schema is
/// derived: serde's `flatten` would accept unknown fields, so the importer takes `order` out and parses [`Toon`].
#[allow(dead_code)]
#[derive(JsonSchema)]
struct ToonMaterial {
    /// Draw order among materials, lowest first.
    #[serde(default)]
    order: i32,
    #[serde(flatten)]
    toon: Toon,
}

/// The JSON Schema (2020-12) of every `CIVBB_*` extension object, by extension name (ADR 0086 point 2).
pub fn schemas() -> Vec<(&'static str, Value)> {
    fn with_version<T: JsonSchema>(name: &'static str) -> (&'static str, Value) {
        let mut s = schemars::schema_for!(T).to_value();
        s["title"] = name.into();
        // Unknown fields fail the import (ADR 0086 point 5); a flattened struct's schema does not say so itself.
        s["additionalProperties"] = false.into();
        let newest = civbb_format::migrate::newest(name);
        s["properties"]["version"] = serde_json::json!({"description": "Extension version (ADR 0087).", "type": "integer", "minimum": 1, "maximum": newest});
        if let Some(r) = s["required"].as_array_mut() {
            r.insert(0, "version".into());
        } else {
            s["required"] = serde_json::json!(["version"]);
        }
        (name, s)
    }
    vec![
        with_version::<Avatar>("CIVBB_avatar"),
        with_version::<StateTable>("CIVBB_state"),
        with_version::<Behaviour>("CIVBB_behaviour"),
        with_version::<Constraints>("CIVBB_constraints"),
        with_version::<Dynamics>("CIVBB_dynamics"),
        with_version::<Contacts>("CIVBB_contacts"),
        with_version::<AudioExtension>("CIVBB_audio"),
        with_version::<NodeFlags>("CIVBB_node"),
        with_version::<ToonMaterial>("CIVBB_materials_toon"),
    ]
}

/// Parses one extension object after migrating it to the newest version (ADR 0087).
fn parse<T: DeserializeOwned>(name: &str, v: &Value) -> Result<T, String> {
    let o = civbb_format::migrate::migrate(name, v).map_err(|e| e.to_string())?;
    T::deserialize(Value::Object(o)).map_err(|e| format!("{name}: {e}"))
}

impl Importer<'_> {
    /// Reads the root-level `CIVBB_*` extensions into a document's parts (role, state, behaviour, constraints,
    /// dynamics, contacts, audio) if any is present. `clip_base` is the number of clips imported from glTF animations.
    pub(super) fn native(&mut self, clip_base: usize) -> Result<Option<Document>, String> {
        let doc = self.doc;
        let ext = |name| doc.extension_value(name);
        if NAMES.iter().all(|n| ext(n).is_none()) {
            return Ok(None);
        }
        let mut d = Document::default();
        if let Some(v) = ext("CIVBB_avatar") {
            d.role = Role::Avatar(parse::<Avatar>("CIVBB_avatar", v)?);
        }
        if let Some(v) = ext("CIVBB_state") {
            d.state = parse::<StateTable>("CIVBB_state", v)?;
        }
        if let Some(v) = ext("CIVBB_behaviour") {
            let b: Behaviour = parse("CIVBB_behaviour", v)?;
            d.animator = b.animator;
            d.clips = b.clips;
        }
        if let Some(v) = ext("CIVBB_constraints") {
            d.constraints = parse::<Constraints>("CIVBB_constraints", v)?.constraints;
        }
        if let Some(v) = ext("CIVBB_dynamics") {
            d.dynamics = parse::<Dynamics>("CIVBB_dynamics", v)?;
        }
        if let Some(v) = ext("CIVBB_contacts") {
            d.contacts = parse::<Contacts>("CIVBB_contacts", v)?;
        }
        if let Some(v) = ext("CIVBB_audio") {
            d.audio = self.audio("CIVBB_audio", parse("CIVBB_audio", v)?)?;
        }
        self.native_indices(&mut d, clip_base)?;
        Ok(Some(d))
    }

    /// Applies `CIVBB_node` (activity, visibility) and `CIVBB_materials_toon` to the imported nodes,
    /// meshes and materials.
    pub(super) fn native_nodes_and_materials(&mut self) -> Result<(), String> {
        let doc = self.doc;
        for node in doc.nodes() {
            let Some(v) = node.extension_value("CIVBB_node") else {
                continue;
            };
            let flags: NodeFlags = parse("CIVBB_node", v)?;
            let Some(at) = self.map[node.index()] else {
                continue;
            };
            self.nodes[at as usize].active = flags.active;
            if let Some(&m) = self.node_meshes.get(&at) {
                self.meshes[m].first_person = flags.first_person;
                self.meshes[m].hidden = flags.hidden;
            } else if flags.first_person != FirstPerson::default() || flags.hidden {
                return Err(format!("CIVBB_node: node {} has no mesh", node.index()));
            }
        }
        for (i, m) in doc.materials().enumerate() {
            let Some(v) = m.extension_value("CIVBB_materials_toon") else {
                continue;
            };
            let name = "CIVBB_materials_toon";
            let mut o = civbb_format::migrate::migrate(name, v).map_err(|e| e.to_string())?;
            let order = o.remove("order").map_or(Ok(0), i32::deserialize);
            let order = order.map_err(|e| format!("{name}: {e}"))?;
            let mut toon = Toon::deserialize(Value::Object(o)).map_err(|e| format!("{name}: {e}"))?;
            for (slot, space) in toon_slots(&mut toon) {
                let n = slot.texture;
                let scroll = slot.scroll;
                let texture = (doc.textures().nth(n as usize))
                    .ok_or_else(|| format!("CIVBB_materials_toon: texture {n} does not exist"))?;
                *slot = self
                    .slot(&texture, slot.uv_set.into(), Some(slot.scale_offset), space)
                    .ok_or_else(|| format!("CIVBB_materials_toon: texture {n} unreadable"))?;
                slot.scroll = scroll;
            }
            self.materials[i].model = MaterialModel::Toon(toon);
            self.materials[i].order = order;
        }
        Ok(())
    }

    /// Maps the parts' glTF indices: nodes to hierarchy nodes, mesh references (the node carrying the mesh) to
    /// format meshes, clip indices past the glTF animations', menu icons to format textures.
    fn native_indices(&mut self, d: &mut Document, clip_base: usize) -> Result<(), String> {
        let Document {
            role,
            animator,
            clips,
            constraints,
            dynamics,
            contacts,
            ..
        } = d;
        let Role::Avatar(avatar) = role else {
            return Err("only avatars have CIVBB_* extensions".into());
        };
        let mut nodes: Vec<(&str, &mut NodeIndex)> = Vec::new();
        let mut meshes: Vec<(&str, &mut u32)> = Vec::new();
        let a = "CIVBB_avatar";
        if let Some(h) = &mut avatar.humanoid {
            nodes.extend(h.bones.iter_mut().map(|b| (a, &mut b.node)));
        }
        if let Some(f) = &mut avatar.face {
            match f.eyes.as_mut().map(|e| &mut e.driver) {
                Some(EyeDriver::Bones { left, right }) => nodes.extend(left.iter_mut().chain(right).map(|n| (a, n))),
                Some(EyeDriver::Shapes { up, down, left, right }) => {
                    meshes.extend([up, down, left, right].into_iter().flatten().map(|b| (a, &mut b.mesh)));
                }
                None => {}
            }
            let binds = f.visemes.iter_mut().flat_map(|v| &mut v.binds).chain(&mut f.blink);
            meshes.extend(binds.map(|b| (a, &mut b.mesh)));
        }
        let b = "CIVBB_behaviour";
        let masks = animator.iter_mut().flat_map(|an| &mut an.layers);
        for m in masks.filter_map(|l| l.mask.as_mut()?.transforms.as_mut()) {
            nodes.extend(m.iter_mut().map(|n| (b, n)));
        }
        for c in clips.iter_mut().flat_map(|c| &mut c.curves) {
            match &mut c.target {
                Target::Node { node, .. } => nodes.push((b, node)),
                Target::Mesh { mesh, .. } => meshes.push((b, mesh)),
                _ => {}
            }
        }
        let c = "CIVBB_constraints";
        for k in constraints.iter_mut() {
            nodes.push((c, &mut k.target));
            nodes.extend(k.sources.iter_mut().map(|s| (c, &mut s.node)));
            match &mut k.kind {
                ConstraintKind::Aim {
                    world_up: WorldUp::ObjectUp { node: n } | WorldUp::ObjectRotationUp { node: n, up: _ },
                    ..
                }
                | ConstraintKind::LookAt {
                    world_up_node: Some(n), ..
                } => nodes.push((c, n)),
                _ => {}
            }
        }
        let y = "CIVBB_dynamics";
        for ch in &mut dynamics.chains {
            nodes.push((y, &mut ch.root));
            nodes.extend(ch.ignore.iter_mut().map(|n| (y, n)));
        }
        let colliders = dynamics.colliders.iter_mut().chain(&mut dynamics.global);
        nodes.extend(colliders.map(|c| (y, &mut c.node)));
        let volumes = contacts.senders.iter_mut().map(|s| &mut s.volume);
        for v in volumes.chain(contacts.receivers.iter_mut().map(|r| &mut r.volume)) {
            nodes.push(("CIVBB_contacts", &mut v.node));
            nodes.extend(v.component.as_mut().map(|n| ("CIVBB_contacts", n)));
        }
        for (ext, m) in meshes {
            let at = self.x_node(ext, *m)?;
            *m = self
                .node_meshes
                .get(&at)
                .map(|&i| i as u32)
                .ok_or_else(|| format!("{ext}: node {m} has no mesh"))?;
        }
        for (ext, n) in nodes {
            *n = self.x_node(ext, *n)?;
        }
        let base = u32::try_from(clip_base).map_err(|_| "CIVBB_behaviour: too many clips")?;
        let states = animator
            .iter_mut()
            .flat_map(|an| &mut an.layers)
            .flat_map(|l| &mut l.state_machine.states);
        for m in states.filter_map(|s| s.motion.as_mut()) {
            shift(m, base)?;
        }
        let icons = avatar.expressions.iter_mut().flat_map(|e| icons(&mut e.menu));
        for icon in icons {
            let texture = self.doc.textures().nth(*icon as usize);
            let texture = texture.ok_or_else(|| format!("CIVBB_avatar: icon texture {icon} does not exist"))?;
            *icon = (self.slot(&texture, 0, None, ColorSpace::Srgb))
                .ok_or_else(|| format!("CIVBB_avatar: icon texture {icon} unreadable"))?
                .texture;
        }
        Ok(())
    }
}

/// Every menu icon, submenus included.
fn icons(menu: &mut civbb_format::expressions::Menu) -> Vec<&mut u32> {
    let mut out = Vec::new();
    for c in &mut menu.controls {
        if let civbb_format::expressions::ControlKind::SubMenu(m) = &mut c.kind {
            out.extend(icons(m));
        }
        out.extend(c.icon.as_mut());
    }
    out
}

/// Moves a motion's clip indices past the clips imported from glTF animations.
fn shift(m: &mut Motion, base: u32) -> Result<(), String> {
    match m {
        Motion::Clip { clip: i } => *i = i.checked_add(base).ok_or("CIVBB_behaviour: clip index overflows")?,
        Motion::BlendTree(t) => {
            for c in &mut t.children {
                shift(&mut c.motion, base)?;
            }
        }
    }
    Ok(())
}

/// A toon material's texture slots and the colour space each samples.
fn toon_slots(t: &mut Toon) -> Vec<(&mut TextureSlot, ColorSpace)> {
    let (s, l) = (ColorSpace::Srgb, ColorSpace::Linear);
    let mut out: Vec<(&mut TextureSlot, ColorSpace)> = Vec::new();
    out.extend(t.base_color_tex.as_mut().map(|x| (x, s)));
    out.extend(t.shade_tex.as_mut().map(|x| (x, s)));
    out.extend(t.normal.as_mut().map(|n| (&mut n.tex, l)));
    if let Some(e) = &mut t.emission {
        out.extend(e.tex.as_mut().map(|x| (x, s)));
        out.extend(e.gradient.as_mut().map(|x| (x, s)));
    }
    for m in &mut t.matcaps {
        out.extend(m.tex.as_mut().map(|x| (x, s)));
        out.extend(m.mask_tex.as_mut().map(|x| (x, l)));
    }
    if let Some(o) = &mut t.outline {
        out.extend(o.width_tex.as_mut().map(|x| (x, l)));
        out.extend(o.tex.as_mut().map(|x| (x, s)));
    }
    out
}
