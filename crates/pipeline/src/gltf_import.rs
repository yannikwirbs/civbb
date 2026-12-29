//! glTF 2.0 importer: nodes, meshes, skins, morph targets, materials, textures and animations to a format [`Document`],
//! plus VRM 0.x and 1.0 extensions or the source package's `X_*` extensions (ADR 0041) when present.
//!
//! Input is untrusted. Every count is checked against [`Caps`] before allocating, the total input against
//! [`Limits::bytes`], and the result passes [`civbb_format::validate`]. Coordinates and UVs keep glTF conventions.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use base64::Engine;
use civbb_core::math::qnormalize;
use civbb_format::hierarchy::{Hierarchy, Node, NodeIndex};
use civbb_format::material::{Material, MaterialField, Texture};
use civbb_format::math::{Quat, Transform, Vec3, is_unit};
use civbb_format::mesh::Mesh;
use civbb_format::world::{Asset, MaterialName, ScriptObject};
use civbb_format::{Avatar, BlobId, Caps, Document, Role};
use gltf::Document as Gltf;
use gltf::json::validation::Checked;

mod animation;
mod audio;
mod material;
mod mesh;
mod native;
pub use native::schemas;
mod scale;
mod scripts;
mod source;
mod tangents;
mod unity_clip;
mod unity_material;
mod unity_shapes;
mod unity_state;
mod vrm;

/// Limits for one import.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Total bytes read: the file, external buffers and images, and decoded data URIs.
    pub bytes: usize,
    /// Count caps, the same ones validation applies.
    pub caps: Caps,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            bytes: 512 << 20,
            caps: Caps::default(),
        }
    }
}

/// An imported avatar and the blobs its textures and audio clips reference.
#[derive(Debug)]
pub struct Imported {
    /// The avatar. Humanoid, face, dynamics, animator and expressions come only from VRM or `X_*` extensions.
    pub avatar: Document,
    /// Encoded images and audio files by id.
    pub blobs: BTreeMap<BlobId, Vec<u8>>,
    /// Things skipped or approximated.
    pub warnings: Vec<String>,
    /// What became of the file's node numbers and names.
    pub numbering: Numbering,
    /// What `X_scripts` says scripts may name (ADR 0294), for a world.
    pub scripted: Option<Scripted>,
}

/// What a world's scripts may name, as [`civbb_format::world::Scripts`] lists it: assets, objects, material names.
pub type Scripted = (Vec<Asset>, Vec<ScriptObject>, Vec<MaterialName>);

/// What a world's settings and module name nodes by (ADR 0284), against what the file has.
#[derive(Clone, Debug, Default)]
pub struct Numbering {
    /// Some node's number is no longer its number in the file.
    pub changed: bool,
    /// Names that siblings have in common in the file, and that the import told apart.
    pub shared: BTreeSet<String>,
}

/// Why an import failed.
#[derive(Debug, thiserror::Error)]
#[error("gltf import: {0}")]
pub struct ImportError(pub String);

impl From<String> for ImportError {
    fn from(s: String) -> Self {
        Self(s)
    }
}

/// Imports a `.gltf` or `.glb`. `resolve` loads a relative URI, or returns `None` to refuse it.
pub fn import(
    bytes: &[u8],
    limits: &Limits,
    resolve: impl Fn(&str) -> Option<Vec<u8>>,
) -> Result<Imported, ImportError> {
    if bytes.len() > limits.bytes {
        return Err(ImportError(format!(
            "{} bytes exceeds limit {}",
            bytes.len(),
            limits.bytes
        )));
    }
    // gltf subtracts the 12-byte header from the declared GLB length unchecked (fuzz crash d184ff83).
    let glb_length = bytes
        .get(8..12)
        .map(|l| u32::from_le_bytes(l.try_into().expect("4 bytes")));
    if bytes.starts_with(b"glTF") && glb_length.is_some_and(|l| l < 12) {
        return Err(ImportError("GLB length shorter than its header".into()));
    }
    let gltf = parse(bytes).map_err(ImportError)?;
    let mut im = Importer {
        doc: &gltf.document,
        resolve: &resolve,
        caps: limits.caps,
        budget: limits.bytes - bytes.len(),
        buffers: Vec::new(),
        map: Vec::new(),
        nodes: Vec::new(),
        node_meshes: HashMap::new(),
        meshes: Vec::new(),
        materials: Vec::new(),
        families: Vec::new(),
        bound_hdr: Vec::new(),
        emitted: Vec::new(),
        emits: None,
        switches: false,
        shaded: Vec::new(),
        shades: None,
        names: Vec::new(),
        default_material: None,
        textures: Vec::new(),
        texture_map: HashMap::new(),
        red_widths: HashMap::new(),
        masked: HashMap::new(),
        shadows: HashMap::new(),
        blobs: BTreeMap::new(),
        warnings: Vec::new(),
        numbering: Numbering::default(),
        vertices_left: limits.caps.vertices,
        indices_left: limits.caps.indices,
        deltas_left: limits.caps.shape_deltas,
        shapes_left: limits.caps.blend_shapes,
    };
    im.dropped();
    im.buffers(gltf.blob.as_deref())?;
    let name = im.hierarchy()?;
    for m in im.doc.materials() {
        let material = im.material(&m);
        im.materials.push(material);
    }
    im.unity_materials()?;
    im.meshes()?;
    let mut clips = im.animations()?;
    let vrm = im.vrm(&mut clips)?;
    let source = im.source(clips.len())?;
    let native = im.native(clips.len())?;
    if [vrm.is_some(), source.is_some(), native.is_some()]
        .iter()
        .filter(|&&x| x)
        .count()
        > 1
    {
        return Err(ImportError(
            "more than one of VRM, X_* and CIVBB_* extensions present".into(),
        ));
    }
    im.native_nodes_and_materials()?;
    im.own_shades(native.as_ref().map_or(&[], |n| &n.clips));
    let others = [source.as_ref().map(|s| &s.clips), native.as_ref().map(|n| &n.clips)];
    let scripted = source.as_ref().and_then(|s| s.scripted.as_ref());
    im.tangents(others.into_iter().flatten().chain([&clips]).flatten(), scripted)?;
    im.node_scales();
    let mut avatar = Document {
        name: vrm.as_ref().and_then(|v| v.name.clone()).unwrap_or(name),
        hierarchy: Hierarchy {
            nodes: std::mem::take(&mut im.nodes),
        },
        meshes: std::mem::take(&mut im.meshes),
        materials: std::mem::take(&mut im.materials),
        textures: std::mem::take(&mut im.textures),
        clips,
        ..match vrm {
            Some(v) => Document {
                dynamics: v.dynamics,
                animator: v.animator,
                state: v.state,
                constraints: v.constraints,
                role: Role::Avatar(Avatar {
                    humanoid: Some(v.humanoid),
                    viewpoint: v.viewpoint,
                    face: v.face,
                    expressions: v.expressions,
                    meta: v.meta,
                }),
                ..Document::default()
            },
            None => Document::default(),
        }
    };
    let mut scripted = None;
    if let Some(s) = source {
        scripted = s.scripted;
        avatar.role = Role::Avatar(Avatar {
            humanoid: s.humanoid,
            viewpoint: s.viewpoint,
            face: s.face,
            expressions: s.expressions,
            meta: None,
        });
        avatar.animator = s.animator;
        avatar.clips.extend(s.clips);
        avatar.constraints = s.constraints;
        avatar.dynamics = s.dynamics;
        avatar.contacts = s.contacts;
        avatar.audio = s.audio;
        avatar.state = s.state;
    }
    if let Some(n) = native {
        avatar.role = n.role;
        avatar.animator = n.animator;
        avatar.clips.extend(n.clips);
        avatar.constraints = n.constraints;
        avatar.dynamics = n.dynamics;
        avatar.contacts = n.contacts;
        avatar.audio = n.audio;
        avatar.state = n.state;
    }
    unit_rotations(&mut avatar);
    let validate = |avatar: &Document| {
        civbb_format::validate(avatar, &limits.caps, |id| im.blobs.contains_key(&id)).map_err(|errors| {
            let list: Vec<String> = errors.iter().map(ToString::to_string).collect();
            ImportError(format!("invalid result: {}", list.join("; ")))
        })
    };
    validate(&avatar)?;
    // Humanoids without Unity's muscle frames (glTF, VRM) get them derived from the rest pose (#53, ADR 0064).
    let humanoid = avatar.avatar().and_then(|r| r.humanoid.as_ref());
    if let Some(h) = humanoid.filter(|h| h.muscle_frames.is_empty()) {
        let frames = civbb_anim::frames::derive(&avatar.hierarchy, h);
        if !frames.is_empty() {
            let r = avatar.avatar_mut().expect("checked");
            r.humanoid.as_mut().expect("checked").muscle_frames = frames;
            validate(&avatar)?;
        }
    }
    let mut seen = HashSet::new();
    im.warnings.retain(|w| seen.insert(w.clone()));
    Ok(Imported {
        avatar,
        blobs: im.blobs,
        warnings: im.warnings,
        numbering: im.numbering,
        scripted,
    })
}

/// The flag `name` of a node's `extras`: the Unity exporter's `active` (ADR 0041) and `hidden` (ADR 0198).
fn extra(node: &gltf::Node, name: &str) -> Option<bool> {
    let raw = node.extras().as_ref()?;
    serde_json::from_str::<serde_json::Value>(raw.get())
        .ok()?
        .get(name)?
        .as_bool()
}

/// Normalises the rotations beside the nodes', as Unity does when it uses them; the format takes unit ones only.
fn unit_rotations(a: &mut Document) {
    let contacts = &mut a.contacts;
    let volumes = (contacts.senders.iter_mut().map(|s| &mut s.volume))
        .chain(contacts.receivers.iter_mut().map(|r| &mut r.volume))
        .map(|v| &mut v.rotation);
    let colliders = a.dynamics.colliders.iter_mut().chain(&mut a.dynamics.global);
    let colliders = colliders.map(|c| &mut c.rotation);
    let constraints = (a.constraints.iter_mut())
        .flat_map(|c| std::iter::once(&mut c.rest).chain(c.sources.iter_mut().map(|s| &mut s.offset)))
        .map(|t| &mut t.rotation);
    for q in volumes.chain(colliders).chain(constraints) {
        *q = unit_rotation(*q);
    }
}

/// `q` as it is if [`is_unit`] accepts it, so that files with good rotations keep their bits.
fn unit_rotation(q: Quat) -> Quat {
    if is_unit(&q) { q } else { qnormalize(q) }
}

impl Importer<'_> {
    /// Warns about what the exporter says it left out (`asset.extras.civbb_dropped`: counts by component type).
    fn dropped(&mut self) {
        const MOST: usize = 64;
        #[derive(serde::Deserialize)]
        struct Extras {
            civbb_dropped: BTreeMap<String, u32>,
        }
        let extras = self.doc.as_json().asset.extras.as_ref();
        let Some(e) = extras.and_then(|raw| serde_json::from_str::<Extras>(raw.get()).ok()) else {
            return;
        };
        for (what, n) in e.civbb_dropped.iter().take(MOST) {
            let what: String = what.chars().filter(|c| !c.is_control()).take(MOST).collect();
            self.warnings.push(format!("not exported: {what} ({n})"));
        }
    }
}

/// Parses and validates the document. gltf-json's validation indexes each primitive's POSITION accessor before
/// checking that index (fuzz crash 703dba39), so that check runs first.
///
/// `KHR_mesh_quantization` is accepted (gltf-json refuses it as required): the accessor reader already converts
/// every component type. Required Draco or meshopt compression is refused (ADR 0076); when only used, both carry
/// uncompressed fallback data, which is read.
fn parse(bytes: &[u8]) -> Result<gltf::Gltf, String> {
    let unchecked = gltf::Gltf::from_slice_without_validation(bytes).map_err(|e| e.to_string())?;
    let mut json = unchecked.document.into_json();
    let compressed = ["KHR_draco_mesh_compression", "EXT_meshopt_compression"];
    if let Some(ext) = json
        .extensions_required
        .iter()
        .find(|e| compressed.contains(&e.as_str()))
    {
        return Err(format!(
            "{ext} is not supported: export the file without mesh compression"
        ));
    }
    json.extensions_required.retain(|e| e != "KHR_mesh_quantization");
    let positions = Checked::Valid(gltf::json::mesh::Semantic::Positions);
    let bad = json
        .meshes
        .iter()
        .flat_map(|m| &m.primitives)
        .filter_map(|p| p.attributes.get(&positions))
        .any(|i| i.value() >= json.accessors.len());
    if bad {
        let error = gltf::json::validation::Error::IndexOutOfBounds;
        return Err(
            gltf::Error::Validation(vec![(gltf::json::Path::new().field("POSITION accessor"), error)]).to_string(),
        );
    }
    Ok(gltf::Gltf {
        document: Gltf::from_json(json).map_err(|e| e.to_string())?,
        blob: unchecked.blob,
    })
}

/// A resolver reading relative URIs from `dir`. Absolute paths, schemes and `..` are refused, as are files
/// larger than `max_bytes`.
pub fn dir_resolver(dir: &Path, max_bytes: usize) -> impl Fn(&str) -> Option<Vec<u8>> {
    let dir = dir.to_path_buf();
    move |uri| {
        let path = percent_decode(uri)?;
        let unsafe_path =
            path.contains(':') || path.starts_with(['/', '\\']) || path.split(['/', '\\']).any(|c| c == "..");
        if unsafe_path {
            return None;
        }
        let file: PathBuf = dir.join(path);
        if std::fs::metadata(&file).ok()?.len() > max_bytes as u64 {
            return None;
        }
        std::fs::read(file).ok()
    }
}

fn percent_decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok().filter(|s| !s.contains('\0'))
}

/// The texture the importer made, `None` where it needed none.
type Made = Result<Option<u32>, String>;

/// lilToon's `_ShadowColorTex` and `_MainTex` as glTF textures, and the bits of `_Color`.
type ShadowKey = (u32, Option<u32>, [u32; 3]);

pub(crate) struct Importer<'a> {
    pub(crate) doc: &'a Gltf,
    resolve: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    caps: Caps,
    /// Bytes still allowed from external files and data URIs.
    budget: usize,
    /// Those without a URI borrow the GLB's binary chunk, however many they are.
    buffers: Vec<Cow<'a, [u8]>>,
    /// glTF node index to format node index; `None` for nodes outside the scene.
    map: Vec<Option<NodeIndex>>,
    nodes: Vec<Node>,
    /// Format node index to the format mesh hanging from it.
    node_meshes: HashMap<NodeIndex, usize>,
    meshes: Vec<Mesh>,
    materials: Vec<Material>,
    /// Each material's Unity shader family (`X_toon_material`); missing or `None` for the others.
    families: Vec<Option<unity_material::Family>>,
    /// Each material's `[HDR]` colours as they are once a curve binds them (ADR 0173); missing or empty for the others.
    bound_hdr: Vec<Vec<(MaterialField, Vec3)>>,
    /// Each material's emission colour and the factors on it (ADR 0203); missing or `None` where there are none.
    emitted: Vec<Option<unity_clip::Emitted>>,
    /// That of the material being imported.
    emits: Option<unity_clip::Emitted>,
    /// Whether a clip switches the emission of the material being imported.
    switches: bool,
    /// Each material's shade, times its lit colour, linear (ADR 0241); missing or `None` where it has nothing of
    /// `_Color`, or has it in a texture.
    shaded: Vec<Option<Vec3>>,
    /// That of the material being imported.
    shades: Option<Vec3>,
    /// Each material's Unity property names that scripts may set it by (ADR 0311); missing or empty for the others.
    names: Vec<Vec<unity_material::Named>>,
    default_material: Option<u32>,
    textures: Vec<Texture>,
    texture_map: HashMap<(usize, bool), Option<u32>>,
    /// By image: the texture whose G channel is that image's R channel (`width_from_red`).
    red_widths: HashMap<BlobId, u32>,
    /// By glTF textures: lilToon's emission map times its mask, either if any (`masked`).
    masked: HashMap<(Option<u32>, Option<u32>), Made>,
    /// lilToon's `_ShadowColorTex` over the main texture (`liltoon_shadow_tex`).
    shadows: HashMap<ShadowKey, Result<unity_material::Shadow, String>>,
    blobs: BTreeMap<BlobId, Vec<u8>>,
    warnings: Vec<String>,
    numbering: Numbering,
    vertices_left: usize,
    indices_left: usize,
    deltas_left: usize,
    shapes_left: usize,
}

impl<'a> Importer<'a> {
    fn take_budget(&mut self, n: usize, what: &str) -> Result<(), String> {
        self.budget = self
            .budget
            .checked_sub(n)
            .ok_or_else(|| format!("{what}: input byte limit exceeded"))?;
        Ok(())
    }

    /// Loads a URI: base64 data URIs inline, anything else through `resolve`.
    fn load_uri(&mut self, uri: &str) -> Result<Vec<u8>, String> {
        let bytes = if let Some(rest) = uri.strip_prefix("data:") {
            let (_, data) = rest
                .split_once(";base64,")
                .ok_or_else(|| "only base64 data URIs are supported".to_owned())?;
            self.take_budget(data.len(), "data URI")?;
            base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|e| format!("data URI: {e}"))?
        } else {
            let bytes = (self.resolve)(uri).ok_or_else(|| format!("cannot load `{uri}`"))?;
            self.take_budget(bytes.len(), uri)?;
            bytes
        };
        Ok(bytes)
    }

    fn buffers(&mut self, blob: Option<&'a [u8]>) -> Result<(), String> {
        for b in self.doc.buffers() {
            let data = match b.source() {
                gltf::buffer::Source::Bin => Cow::Borrowed(blob.ok_or("GLB binary chunk missing")?),
                gltf::buffer::Source::Uri(uri) => Cow::Owned(self.load_uri(uri)?),
            };
            if data.len() < b.length() {
                return Err(format!("buffer {}: shorter than byteLength", b.index()));
            }
            self.buffers.push(data);
        }
        Ok(())
    }

    /// Orders the scene's nodes parents first, keeping source order where it already is. Returns the root's name.
    fn hierarchy(&mut self) -> Result<String, String> {
        let doc = self.doc;
        let scene = doc.default_scene().or_else(|| doc.scenes().next()).ok_or("no scene")?;
        let all: Vec<gltf::Node> = doc.nodes().collect();
        let n = all.len();
        if n > self.caps.nodes {
            return Err(format!("{n} nodes exceeds cap {}", self.caps.nodes));
        }
        let mut parent = vec![None; n];
        for node in &all {
            for c in node.children() {
                if parent[c.index()].replace(node.index()).is_some() {
                    return Err(format!("node {} has two parents", c.index()));
                }
            }
        }
        // With unique parents and roots that have none, everything reachable from the roots is a forest.
        let roots: Vec<usize> = scene.nodes().map(|r| r.index()).collect();
        if let Some(r) = roots.iter().find(|&&r| parent[r].is_some()) {
            return Err(format!("scene root {r} has a parent"));
        }
        let mut reachable = vec![false; n];
        let mut stack = roots.clone();
        while let Some(i) = stack.pop() {
            if std::mem::replace(&mut reachable[i], true) {
                return Err(format!("node {i} listed twice in the scene"));
            }
            stack.extend(all[i].children().map(|c| c.index()));
        }

        let synthetic_root = roots.len() != 1;
        if synthetic_root {
            self.nodes.push(Node {
                name: scene.name().unwrap_or("Root").into(),
                parent: None,
                rest: Transform::IDENTITY,
                active: true,
            });
        }
        self.map = vec![None; n];
        // The names siblings have in the file, by their glTF parent: a made-up name is none of them.
        let own: HashSet<(Option<usize>, &str)> = (0..n)
            .filter(|&i| reachable[i])
            .filter_map(|i| Some((parent[i], all[i].name()?)))
            .collect();
        let mut taken: HashSet<(Option<NodeIndex>, String)> = HashSet::new();
        for i in (0..n).filter(|&i| reachable[i]) {
            let mut chain = Vec::new();
            let mut cur = Some(i);
            while let Some(c) = cur.filter(|&c| self.map[c].is_none()) {
                chain.push(c);
                cur = parent[c];
            }
            for c in chain.into_iter().rev() {
                let node = &all[c];
                let source = parent[c];
                let parent = match parent[c] {
                    Some(p) => self.map[p],
                    None => synthetic_root.then_some(0),
                };
                let base = node.name().map_or_else(|| format!("node{c}"), str::to_owned);
                let mut name = base.clone();
                let mut k = 0;
                while (k > 0 || node.name().is_none()) && own.contains(&(source, name.as_str()))
                    || !taken.insert((parent, name.clone()))
                {
                    k += 1;
                    if node.name().is_some() {
                        self.numbering.shared.insert(base.clone());
                    }
                    name = format!("{base} ({k})");
                }
                let (translation, rotation, scale) = node.transform().decomposed();
                // `extras.active: false` marks an inactive node (ADR 0041).
                let active = extra(node, "active") != Some(false);
                self.map[c] = Some(self.nodes.len() as NodeIndex);
                self.nodes.push(Node {
                    name,
                    parent,
                    rest: Transform {
                        translation,
                        rotation: unit_rotation(rotation),
                        scale,
                    },
                    active,
                });
            }
        }
        self.numbering.changed = (self.map.iter().enumerate()).any(|(i, &m)| m.is_some_and(|m| m as usize != i));
        Ok(self.nodes[0].name.clone())
    }
}
