//! The source package's `X_*` extensions (ADR 0041): humanoid map, viewpoint and face, animator and clips,
//! constraints, dynamics, contacts, expressions and audio, read as the format model's JSON with glTF node indices, the
//! parameters lowered to the state table by `unity_state`.
//!
//! A malformed extension or a node index outside the scene fails the import; `validate` then checks the rest.

use civbb_anim::muscle::unity_bone;
use civbb_format::animator::{Animator, Clip, LayerBlending, Motion};
use civbb_format::audio::Audio;
use civbb_format::constraint::{Constraint, ConstraintKind, WorldUp};
use civbb_format::dynamics::{Contacts, Dynamics};
use civbb_format::expressions::Expressions;
use civbb_format::face::{EyeDriver, Face, ShapeBind};
use civbb_format::hierarchy::{BoneNode, HumanBone, Humanoid, MuscleFrame, NodeIndex};
use civbb_format::math::{Quat, Vec3};
use civbb_format::state::StateTable;
use civbb_format::world::{Asset, ScriptObject};
use serde::Deserialize;
use serde_json::Value;

use super::Importer;
use super::unity_clip::{self, XClip};
use super::unity_material::Shadow;
use super::unity_shapes;
use super::unity_state::{self, XAnimatorParameters, XExpressions};

/// The avatar parts the `X_*` extensions add to a plain glTF import.
#[derive(Default)]
pub(super) struct Source {
    pub humanoid: Option<Humanoid>,
    pub viewpoint: Vec3,
    pub animator: Option<Animator>,
    pub clips: Vec<Clip>,
    pub constraints: Vec<Constraint>,
    pub dynamics: Dynamics,
    pub contacts: Contacts,
    pub audio: Audio,
    pub expressions: Option<Expressions>,
    pub face: Option<Face>,
    pub state: StateTable,
    pub scripted: Option<(Vec<Asset>, Vec<ScriptObject>)>,
}

/// Dialect 1's muscle frame: the format's `MuscleFrame` of v32, its bone by Unity `HumanBodyBones` name.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct XMuscleFrame {
    bone: String,
    pre: Quat,
    post: Quat,
    sign: Vec3,
    min: Vec3,
    max: Vec3,
    twist: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct XAvatar {
    #[serde(default)]
    humanoid: serde_json::Map<String, Value>,
    #[serde(default)]
    viewpoint: Option<Vec3>,
    /// Muscle frames in glTF space (ADR 0042).
    #[serde(default)]
    muscle_frames: Vec<XMuscleFrame>,
    /// The format `Face` with each bind's `mesh` the glTF node carrying the mesh and eye bones as glTF nodes
    /// (ADR 0042).
    #[serde(default)]
    face: Option<Face>,
    /// Unity's `Animator.humanScale` (ADR 0063).
    #[serde(default)]
    human_scale: f32,
    /// Unity's rest centre of mass (ADR 0063).
    #[serde(default)]
    center_of_mass: Option<[f32; 3]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct XAnimator {
    animator: Animator,
    #[serde(default)]
    clips: Vec<XClip>,
}

/// Newest Unity dialect this module reads (ADRs 0085, 0087). Dialect 1 is the `X_*` shapes of format v25, frozen by
/// `tests/unity_dialect.rs`.
const UNITY_DIALECT: u64 = 1;

/// Extensions this module reads.
const NAMES: [&str; 8] = [
    "X_avatar",
    "X_animator",
    "X_constraints",
    "X_dynamics",
    "X_contacts",
    "X_expressions",
    "X_audio",
    "X_scripts",
];

fn parse<'a, T: Deserialize<'a>>(name: &str, v: &'a Value) -> Result<T, String> {
    T::deserialize(v).map_err(|e| format!("{name}: {e}"))
}

impl Importer<'_> {
    /// Reads the `X_*` extensions if any is present. `clip_base` is the number of clips before the extension's.
    pub(super) fn source(&mut self, clip_base: usize) -> Result<Option<Source>, String> {
        let doc = self.doc;
        if NAMES.iter().all(|n| doc.extension_value(n).is_none()) {
            return Ok(None);
        }
        self.unity_dialect()?;
        let mut s = Source::default();
        if let Some(v) = doc.extension_value("X_avatar") {
            let mut v = v.clone();
            if let Some(f) = v.get_mut("face").filter(|f| f.is_object()) {
                unity_shapes::face(f);
            }
            let mut x: XAvatar = parse("X_avatar", &v)?;
            if let Some(mut face) = x.face.take() {
                self.face_meshes(&mut face)?;
                s.face = Some(face);
            }
            let (h, viewpoint) = self.x_avatar(x)?;
            s.humanoid = Some(h);
            s.viewpoint = viewpoint;
        }
        let mut params = Vec::new();
        let mut clips = Vec::new();
        if let Some(v) = doc.extension_value("X_animator") {
            let mut v = v.clone();
            if let Some(c) = v.get_mut("clips") {
                unity_shapes::clips(c);
            }
            if let Some(a) = v.get_mut("animator") {
                unity_shapes::animator(a);
                unity_clip::mask_nodes(a, &self.nodes, self.caps.string_len);
                unity_state::lower_states(a)?;
            }
            params = parse::<XAnimatorParameters>("X_animator", &v["animator"])?.parameters;
            // Dialect 1's parameters became the state table; the native animator has no such field.
            if let Some(a) = v.get_mut("animator").and_then(Value::as_object_mut) {
                a.remove("parameters");
            }
            let x: XAnimator = parse("X_animator", &v)?;
            let mut animator = x.animator;
            unity_clip::vrchat_layers(&mut animator, &x.clips);
            // VRChat always adds its Additive playable layer; the dialect only names the groups (ADR 0197). Without
            // layers, as in most exports, the group stays as it is, and so does the package.
            for layer in &animator.layers {
                if let Some(g) = (animator.groups.get_mut(layer.group as usize)).filter(|g| g.name == "Additive") {
                    g.blending = LayerBlending::Additive;
                }
            }
            let base = u32::try_from(clip_base).map_err(|_| "X_animator: too many clips")?;
            for layer in &mut animator.layers {
                for state in &mut layer.state_machine.states {
                    if let Some(m) = &mut state.motion {
                        shift(m, base)?;
                    }
                }
            }
            s.animator = Some(animator);
            clips = x.clips;
        }
        if let Some(v) = doc.extension_value("X_constraints") {
            let mut v = v.clone();
            unity_shapes::constraints(&mut v);
            s.constraints = parse("X_constraints", &v)?;
            for c in &mut s.constraints {
                self.constraint_nodes(c)?;
            }
        }
        let expressions: Option<XExpressions> = (doc.extension_value("X_expressions"))
            .map(|v| parse("X_expressions", v))
            .transpose()?;
        s.state = unity_state::lower(params, expressions.as_ref());
        if let Some(a) = &mut s.animator {
            let dropped = unity_state::drop_platform_writes(a, &s.state);
            if dropped > 0 {
                self.warnings.push(format!(
                    "X_animator: {dropped} driver operations write VRChat built-ins; dropped"
                ));
            }
        }
        if let Some(v) = doc.extension_value("X_dynamics") {
            let mut v = v.clone();
            unity_shapes::dynamics(&mut v);
            let chains = v.get_mut("chains").and_then(Value::as_array_mut);
            for c in chains.into_iter().flatten() {
                let c = c.as_object_mut().ok_or("X_dynamics: a chain is not an object")?;
                let prefix = c.remove("parameter").ok_or("X_dynamics: a chain has no parameter")?;
                let outputs = unity_state::chain_outputs(prefix.as_str(), &s.state);
                c.insert(
                    "outputs".into(),
                    serde_json::to_value(outputs).map_err(|e| e.to_string())?,
                );
            }
            s.dynamics = parse("X_dynamics", &v)?;
            for c in &mut s.dynamics.chains {
                c.root = self.x_node("X_dynamics", c.root)?;
                for n in &mut c.ignore {
                    *n = self.x_node("X_dynamics", *n)?;
                }
            }
            for c in s.dynamics.colliders.iter_mut().chain(&mut s.dynamics.global) {
                c.node = self.x_node("X_dynamics", c.node)?;
            }
        }
        if let Some(v) = doc.extension_value("X_contacts") {
            let mut v = v.clone();
            unity_shapes::contacts(&mut v);
            let receivers = v.get_mut("receivers").and_then(Value::as_array_mut);
            for r in receivers.into_iter().flatten() {
                let p = r
                    .get_mut("parameter")
                    .ok_or("X_contacts: a receiver has no parameter")?;
                let name = p.as_str().ok_or("X_contacts: a receiver's parameter is not a string")?;
                *p = Value::from(s.state.find(name));
            }
            s.contacts = parse("X_contacts", &v)?;
            let volumes = s.contacts.senders.iter_mut().map(|c| &mut c.volume);
            for v in volumes.chain(s.contacts.receivers.iter_mut().map(|c| &mut c.volume)) {
                v.node = self.x_node("X_contacts", v.node)?;
                if let Some(c) = &mut v.component {
                    *c = self.x_node("X_contacts", *c)?;
                }
            }
        }
        if let Some(v) = doc.extension_value("X_audio") {
            s.audio = self.audio("X_audio", parse("X_audio", v)?)?;
        }
        if let Some(v) = doc.extension_value("X_scripts") {
            let x = parse("X_scripts", v)?;
            s.scripted = Some(self.scripts(x, s.audio.clips.len())?);
        }
        s.expressions = expressions.map(|x| Expressions {
            menu: unity_state::menu(x.menu, &s.state),
        });
        let mixed: Vec<u32> = (self.shadows.values())
            .filter_map(|s| match s {
                Ok(Shadow::Mixed(texture)) => Some(*texture),
                _ => None,
            })
            .collect();
        let scope = unity_clip::Scope {
            nodes: &self.nodes,
            node_meshes: &self.node_meshes,
            meshes: &self.meshes,
            state: &s.state,
            constraints: &s.constraints,
            audio: &s.audio.sources,
            materials: &self.materials,
            families: &self.families,
            emitted: &self.emitted,
            shaded: &self.shaded,
            mixed: &mixed,
            string_len: self.caps.string_len,
        };
        let (clips, warnings, bakes) = unity_clip::lower(clips, &scope);
        self.keep_dark(&clips);
        self.own_shades(&clips);
        unity_clip::bake(&bakes, &self.bound_hdr, &mut self.meshes, &mut self.materials);
        s.clips = clips;
        self.warnings.extend(warnings);
        Ok(Some(s))
    }

    /// The Unity dialect version in `asset.extras.civbb_unity_dialect` (absent means 1); newer ones are refused.
    fn unity_dialect(&self) -> Result<u64, String> {
        let Some(extras) = &self.doc.as_json().asset.extras else {
            return Ok(1);
        };
        let extras: Value = serde_json::from_str(extras.get()).map_err(|e| format!("asset.extras: {e}"))?;
        match extras.get("civbb_unity_dialect") {
            None => Ok(1),
            Some(v) => match v.as_u64() {
                Some(n @ 1..=UNITY_DIALECT) => Ok(n),
                _ => Err(format!(
                    "asset.extras.civbb_unity_dialect {v}: this importer reads Unity dialect 1 to {UNITY_DIALECT}"
                )),
            },
        }
    }

    /// A glTF node index from an extension as a hierarchy index.
    pub(super) fn x_node(&self, ext: &str, i: NodeIndex) -> Result<NodeIndex, String> {
        self.map
            .get(i as usize)
            .copied()
            .flatten()
            .ok_or_else(|| format!("{ext}: node {i} is not in the scene"))
    }

    /// The humanoid map and the viewpoint.
    fn x_avatar(&mut self, x: XAvatar) -> Result<(Humanoid, Vec3), String> {
        let mut h = Humanoid::default();
        for (name, node) in &x.humanoid {
            let bone = unity_bone(name).ok_or_else(|| format!("X_avatar: unknown bone {name}"))?;
            let i = node
                .as_u64()
                .and_then(|i| u32::try_from(i).ok())
                .ok_or_else(|| format!("X_avatar: bone {name} has no node index"))?;
            if h.node(bone).is_some() {
                return Err(format!("X_avatar: bone {name} mapped twice"));
            }
            h.bones.push(BoneNode {
                bone,
                node: self.x_node("X_avatar", i)?,
            });
        }
        h.bones.sort_unstable_by_key(|b| b.bone);
        for f in x.muscle_frames {
            h.muscle_frames.push(MuscleFrame {
                bone: unity_bone(&f.bone)
                    .ok_or_else(|| format!("X_avatar: muscle frame of unknown bone {}", f.bone))?,
                pre: f.pre,
                post: f.post,
                sign: f.sign,
                min: f.min,
                max: f.max,
                twist: f.twist,
            });
        }
        h.human_scale = x.human_scale;
        h.center_of_mass = x.center_of_mass;
        let viewpoint = match (x.viewpoint, h.node(HumanBone::Head)) {
            (Some(v), _) => v,
            (None, Some(head)) => {
                let t = self.world()[head as usize].0;
                [t[0], t[1] + 0.06, t[2]]
            }
            (None, None) => {
                self.warnings
                    .push("X_avatar has no head bone or viewpoint; viewpoint at origin".into());
                [0.0; 3]
            }
        };
        Ok((h, viewpoint))
    }

    /// Maps a face's glTF node indices: binds' mesh nodes to format meshes, eye bones to hierarchy nodes.
    fn face_meshes(&self, face: &mut Face) -> Result<(), String> {
        let ext = "X_avatar";
        let mesh = |n: u32| -> Result<u32, String> {
            let at = self.x_node(ext, n)?;
            self.node_meshes
                .get(&at)
                .map(|&m| m as u32)
                .ok_or_else(|| format!("{ext}: node {n} has no mesh"))
        };
        let mut eye_binds: Vec<&mut ShapeBind> = Vec::new();
        match face.eyes.as_mut().map(|e| &mut e.driver) {
            Some(EyeDriver::Bones { left, right }) => {
                for n in [left, right].into_iter().flatten() {
                    *n = self.x_node(ext, *n)?;
                }
            }
            Some(EyeDriver::Shapes { up, down, left, right }) => {
                eye_binds.extend([up, down, left, right].into_iter().flatten());
            }
            None => {}
        }
        let binds = face.visemes.iter_mut().flat_map(|v| v.binds.iter_mut());
        for b in binds.chain(face.blink.iter_mut()).chain(eye_binds) {
            b.mesh = mesh(b.mesh)?;
        }
        Ok(())
    }

    fn constraint_nodes(&self, c: &mut Constraint) -> Result<(), String> {
        let ext = "X_constraints";
        c.target = self.x_node(ext, c.target)?;
        for s in &mut c.sources {
            s.node = self.x_node(ext, s.node)?;
        }
        match &mut c.kind {
            ConstraintKind::Aim {
                world_up: WorldUp::ObjectUp { node: n } | WorldUp::ObjectRotationUp { node: n, up: _ },
                ..
            }
            | ConstraintKind::LookAt {
                world_up_node: Some(n), ..
            } => *n = self.x_node(ext, *n)?,
            _ => {}
        }
        Ok(())
    }
}

/// Moves a motion's clip indices past the clips imported before the extension's.
fn shift(m: &mut Motion, base: u32) -> Result<(), String> {
    match m {
        Motion::Clip { clip: i } => *i = i.checked_add(base).ok_or("X_animator: clip index overflows")?,
        Motion::BlendTree(t) => {
            for c in &mut t.children {
                shift(&mut c.motion, base)?;
            }
        }
    }
    Ok(())
}
