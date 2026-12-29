//! Validation of the world role: its stations, spawn, rules and scripts (ADRs 0271, 0281, 0289).

use crate::Document;
use crate::blob::BlobId;
use crate::material::MaterialField;
use crate::world::{Asset, Meaning, Scripts, StartValue, World};

use super::V;

/// UTF-16 units of a script object's text.
const TEXT: usize = 16_384;
/// Bytes of a material's property name.
const NAME: usize = 128;

impl V {
    pub(super) fn world(&mut self, world: &World, document: &Document, has_blob: &impl Fn(BlobId) -> bool) {
        let nodes = document.hierarchy.nodes.len();
        self.cap(world.stations.len(), self.caps.stations, "world.stations");
        for (i, s) in world.stations.iter().enumerate() {
            let p = |node| move || format!("world.stations[{i}].{node}");
            self.index(s.seat as usize, nodes, p("seat"), "node");
            self.index(s.exit as usize, nodes, p("exit"), "node");
        }
        if let Some(spawn) = world.spawn {
            self.index(spawn as usize, nodes, || "world.spawn".into(), "node");
        }
        if let Some(h) = world.rules.eye_height {
            let p = || "world.rules.eye_height".to_owned();
            let ok = [h.min, h.max].iter().all(|v| v.is_finite() && *v > 0.0) && h.min <= h.max;
            self.ensure(ok, p, "not 0 < min <= max");
        }
        if let Some(s) = &world.scripts {
            let problem = format!("blob {} missing", s.module);
            self.ensure(has_blob(s.module), || "world.scripts.module".into(), problem);
            self.named(s, document);
        }
    }

    /// What the scripts may name. Unknown kinds, properties and value types are the host's to ignore (ADR 0294).
    fn named(&mut self, s: &Scripts, document: &Document) {
        let nodes = document.hierarchy.nodes.len();
        let assets = s.assets.len();
        self.cap(assets, self.caps.script_assets, "world.scripts.assets");
        for (i, a) in s.assets.iter().enumerate() {
            let (index, len, what) = match *a {
                Asset::Material(i) => (i, document.materials.len(), "material"),
                Asset::Mesh(i) => (i, document.meshes.len(), "mesh"),
                Asset::Texture(i) => (i, document.textures.len(), "texture"),
                Asset::Clip(i) => (i, document.audio.clips.len(), "audio clip"),
            };
            self.index(index as usize, len, || format!("world.scripts.assets[{i}]"), what);
        }
        // Ascending nodes that exist are at most as many as the nodes.
        self.cap(s.objects.len(), nodes, "world.scripts.objects");
        let mut last = None;
        for (i, o) in s.objects.iter().enumerate().take(nodes) {
            let p = || format!("world.scripts.objects[{i}]");
            self.index(o.node as usize, nodes, p, "node");
            self.ensure(last < Some(o.node), p, "nodes not ascending");
            last = Some(o.node);
            self.cap(o.values.len(), self.caps.script_values, &format!("{}.values", p()));
            for (j, (_, value)) in o.values.iter().enumerate().take(self.caps.script_values) {
                let p = || format!("world.scripts.objects[{i}].values[{j}]");
                match value {
                    StartValue::Asset(a) => self.index(*a as usize, assets, p, "asset"),
                    _ => self.start_value(value, p),
                }
            }
        }
        self.material_names(s);
    }

    /// Whether a start value that names no asset is one.
    fn start_value(&mut self, value: &StartValue, p: impl Fn() -> String) {
        let finite = |v: &[f32]| v.iter().all(|x| x.is_finite());
        match value {
            StartValue::Number(n) => self.ensure(n.is_finite(), p, "not finite"),
            StartValue::Vector(v) => self.ensure(finite(v), p, "not finite"),
            StartValue::Color(c) => self.ensure(finite(c), p, "not finite"),
            StartValue::Text(t) => self.ensure(t.encode_utf16().count() <= TEXT, p, "text too long"),
            StartValue::Asset(_) => {}
        }
    }

    fn material_names(&mut self, s: &Scripts) {
        self.cap(s.names.len(), self.caps.script_names, "world.scripts.names");
        let mut last = None;
        for (i, n) in s.names.iter().enumerate().take(self.caps.script_names) {
            let p = || format!("world.scripts.names[{i}]");
            let material = s.assets.get(n.material as usize);
            self.ensure(matches!(material, Some(Asset::Material(_))), p, "not a material asset");
            self.ensure(!n.name.is_empty() && n.name.len() <= NAME, p, "name empty or too long");
            let key = Some((n.material, n.name.as_str()));
            self.ensure(last < key, p, "names not ascending");
            last = key;
            // The field says where a value goes, and what is stored there is bounded by it.
            let fits = match n.means {
                Meaning::Color { field, shade, .. } => {
                    field.is_color() && (shade.is_none() || field == MaterialField::BaseColor)
                }
                Meaning::Number(field) => field.components() == 1,
                Meaning::BaseTexture { .. } | Meaning::EmissionTexture => true,
            };
            self.ensure(fits, p, "field does not fit");
            if let Meaning::Color { tint, shade, .. } = n.means {
                let finite = tint.iter().chain(shade.iter().flatten()).all(|x| x.is_finite());
                self.ensure(finite, p, "not finite");
            }
            let typed = matches!(
                (n.means, &n.start),
                (Meaning::Color { .. }, Some(StartValue::Color(_)))
                    | (Meaning::Number(_), Some(StartValue::Number(_)))
                    | (
                        Meaning::BaseTexture { .. } | Meaning::EmissionTexture,
                        Some(StartValue::Asset(_)) | None
                    )
            );
            self.ensure(typed, p, "start does not fit");
            match &n.start {
                Some(StartValue::Asset(a)) => {
                    let texture = s.assets.get(*a as usize);
                    self.ensure(
                        matches!(texture, Some(Asset::Texture(_))),
                        p,
                        "start is not a texture asset",
                    );
                }
                Some(value) => self.start_value(value, p),
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::hierarchy::NodeIndex;
    use crate::package::ContentKind;
    use crate::testutil::sample_avatar;
    use crate::world::{Asset, EyeHeights, MaterialName, Meaning, ScriptObject, Scripts, StartValue, Station};
    use crate::{Caps, Document, Role, validate};

    use super::*;

    fn sample(stations: Vec<Station>, eye_height: Option<[f32; 2]>) -> Document {
        let mut document = sample_avatar();
        let mut world = World {
            stations,
            ..World::default()
        };
        world.rules.eye_height = eye_height.map(|[min, max]| EyeHeights { min, max });
        document.role = Role::World(world);
        document
    }

    fn station(seat: NodeIndex, exit: NodeIndex) -> Station {
        Station {
            seat,
            exit,
            seated: true,
        }
    }

    fn errors(world: &Document) -> String {
        match validate(world, &Caps::of(ContentKind::World), |_| true) {
            Ok(()) => String::new(),
            Err(errors) => errors.iter().map(|e| format!("{e}\n")).collect(),
        }
    }

    #[test]
    fn a_module_that_is_not_in_the_package_is_refused() {
        let mut document = sample(Vec::new(), None);
        let Role::World(world) = &mut document.role else {
            panic!("a world");
        };
        let module = BlobId::of(b"module");
        world.scripts = Some(Scripts::new(module));
        assert_eq!(errors(&document), "");
        let Err(found) = validate(&document, &Caps::of(ContentKind::World), |id| id != module) else {
            panic!("a missing module");
        };
        assert!(found[0].to_string().starts_with("world.scripts.module"), "{found:?}");
    }

    #[test]
    fn an_asset_or_object_that_is_not_there_is_refused() {
        let base = sample_avatar();
        let nodes = base.hierarchy.nodes.len() as NodeIndex;
        let with = |assets: Vec<Asset>, objects: Vec<ScriptObject>| {
            let mut document = sample(Vec::new(), None);
            let Role::World(world) = &mut document.role else {
                panic!("a world");
            };
            world.scripts = Some(Scripts {
                assets,
                objects,
                ..Scripts::new(BlobId::of(b"module"))
            });
            errors(&document)
        };
        let object = |node, values| ScriptObject {
            node,
            kinds: u32::MAX,
            values,
        };
        let value = |v| vec![object(0, vec![(u32::MAX, v)])];

        let caps = Caps::of(ContentKind::World);
        let every = (0..nodes).map(|n| object(n, Vec::new())).collect();
        assert_eq!(with(vec![Asset::Material(0); caps.script_assets], every), "");
        let full = vec![(0, StartValue::Text("a".repeat(TEXT))); caps.script_values];
        assert_eq!(with(Vec::new(), vec![object(0, full)]), "");

        let past = [
            Asset::Material(base.materials.len() as u32),
            Asset::Mesh(base.meshes.len() as u32),
            Asset::Texture(base.textures.len() as u32),
            Asset::Clip(base.audio.clips.len() as u32),
        ];
        for asset in past {
            let found = with(vec![asset], Vec::new());
            assert!(found.starts_with("world.scripts.assets[0]"), "{asset:?}: {found:?}");
        }
        let cases = [
            (
                "world.scripts.assets: ",
                vec![Asset::Material(0); caps.script_assets + 1],
                Vec::new(),
            ),
            (
                "world.scripts.objects[0]: ",
                Vec::new(),
                vec![object(nodes, Vec::new())],
            ),
            (
                "world.scripts.objects[1]: nodes not ascending",
                Vec::new(),
                vec![object(1, Vec::new()), object(0, Vec::new())],
            ),
            (
                "world.scripts.objects[1]: nodes not ascending",
                Vec::new(),
                vec![object(0, Vec::new()), object(0, Vec::new())],
            ),
            (
                "world.scripts.objects: ",
                Vec::new(),
                vec![object(0, Vec::new()); nodes as usize + 1],
            ),
            (
                "world.scripts.objects[0].values[0]",
                Vec::new(),
                value(StartValue::Asset(0)),
            ),
            (
                "world.scripts.objects[0].values[0]",
                Vec::new(),
                value(StartValue::Number(f32::NAN)),
            ),
            (
                "world.scripts.objects[0].values[0]",
                Vec::new(),
                value(StartValue::Vector([0.0, f32::INFINITY, 0.0])),
            ),
            (
                "world.scripts.objects[0].values[0]",
                Vec::new(),
                value(StartValue::Text("a".repeat(TEXT + 1))),
            ),
            (
                "world.scripts.objects[0].values: ",
                Vec::new(),
                vec![object(0, vec![(0, StartValue::Number(0.0)); caps.script_values + 1])],
            ),
        ];
        for (path, assets, objects) in cases {
            let found = with(assets, objects);
            assert!(found.starts_with(path), "{path}: {found:?}");
        }
    }

    #[test]
    fn a_spawn_that_is_not_there_is_refused() {
        let nodes = sample_avatar().hierarchy.nodes.len() as NodeIndex;
        let mut document = sample(Vec::new(), None);
        for (spawn, path) in [(nodes - 1, ""), (nodes, "world.spawn")] {
            let Role::World(world) = &mut document.role else {
                panic!("a world");
            };
            world.spawn = Some(spawn);
            let found = errors(&document);
            assert!(
                found.starts_with(path) && found.is_empty() == path.is_empty(),
                "{found:?}"
            );
        }
    }

    #[test]
    fn a_hostile_world_is_refused() {
        let nodes = sample_avatar().hierarchy.nodes.len() as NodeIndex;
        assert_eq!(errors(&sample(vec![station(0, nodes - 1)], Some([1.0, 1.0]))), "");
        let cap = Caps::of(ContentKind::World).stations;
        assert_eq!(errors(&sample(vec![station(0, 0); cap], None)), "");
        let cases = [
            ("world.stations[1].seat", vec![station(0, 0), station(nodes, 0)], None),
            ("world.stations[0].exit", vec![station(0, u32::MAX)], None),
            ("world.stations: ", vec![station(0, 0); cap + 1], None),
            ("world.rules.eye_height", Vec::new(), Some([f32::NAN, 1.0])),
            ("world.rules.eye_height", Vec::new(), Some([1.0, f32::INFINITY])),
            ("world.rules.eye_height", Vec::new(), Some([0.0, 1.0])),
            ("world.rules.eye_height", Vec::new(), Some([-1.0, 1.0])),
            ("world.rules.eye_height", Vec::new(), Some([2.0, 1.0])),
        ];
        for (path, stations, heights) in cases {
            let found = errors(&sample(stations, heights));
            assert!(found.starts_with(path), "{path}: {found:?}");
        }
    }

    #[test]
    fn material_names_are_checked() {
        let color = Meaning::Color {
            field: MaterialField::BaseColor,
            srgb: true,
            tint: [1.0; 3],
            by_alpha: false,
            shade: None,
        };
        let name = |material, name: &str, means, start| MaterialName {
            material,
            name: name.into(),
            means,
            start,
        };
        let good = || name(0, "_Color", color, Some(StartValue::Color([1.0; 4])));
        let check = |assets: Vec<Asset>, names: Vec<MaterialName>| {
            let mut document = sample(Vec::new(), None);
            let Role::World(world) = &mut document.role else {
                panic!("a world");
            };
            let module = BlobId::of(b"module");
            world.scripts = Some(Scripts {
                assets,
                names,
                ..Scripts::new(module)
            });
            errors(&document)
        };
        let assets = || vec![Asset::Material(0), Asset::Mesh(0)];
        let texture = Meaning::BaseTexture { shade: false };
        assert_eq!(check(assets(), vec![good(), name(0, "_MainTex", texture, None)]), "");
        let refused = |names: Vec<MaterialName>, what: &str| {
            let found = check(assets(), names);
            let at = format!("world.scripts.names[{}]: {what}", 0);
            assert!(found.contains(&at), "{what}: {found}");
        };
        refused(vec![name(2, "_Color", color, None)], "not a material asset");
        refused(vec![name(1, "_Color", color, None)], "not a material asset");
        refused(vec![name(0, "", color, None)], "name empty or too long");
        refused(
            vec![name(0, &"a".repeat(NAME + 1), color, None)],
            "name empty or too long",
        );
        let nan = Some(StartValue::Color([0.0, f32::NAN, 0.0, 1.0]));
        refused(vec![name(0, "_Color", color, nan)], "not finite");
        let tinted = Meaning::Color {
            field: MaterialField::BaseColor,
            srgb: true,
            tint: [f32::INFINITY; 3],
            by_alpha: false,
            shade: None,
        };
        refused(vec![name(0, "_Color", tinted, None)], "not finite");
        let colored = |field, shade| Meaning::Color {
            field,
            srgb: true,
            tint: [1.0; 3],
            by_alpha: false,
            shade,
        };
        let white = || Some(StartValue::Color([1.0; 4]));
        let metal = colored(MaterialField::Metallic, None);
        refused(vec![name(0, "_Color", metal, white())], "field does not fit");
        let shaded = colored(MaterialField::Emission, Some([1.0; 3]));
        refused(vec![name(0, "_Color", shaded, white())], "field does not fit");
        let tiling = Meaning::Number(MaterialField::BaseColorTransform);
        let one = Some(StartValue::Number(1.0));
        refused(vec![name(0, "_Cutoff", tiling, one)], "field does not fit");
        let text = Some(StartValue::Text("a".into()));
        refused(vec![name(0, "_Color", color, text)], "start does not fit");
        let cutoff = Meaning::Number(MaterialField::Cutoff);
        refused(vec![name(0, "_Cutoff", cutoff, white())], "start does not fit");
        let number = Some(StartValue::Number(1.0));
        refused(vec![name(0, "_MainTex", texture, number)], "start does not fit");
        let start = Some(StartValue::Asset(0));
        refused(
            vec![name(0, "_MainTex", texture, start)],
            "start is not a texture asset",
        );
        let found = check(assets(), vec![good(), good()]);
        assert!(found.contains("world.scripts.names[1]: names not ascending"), "{found}");
        let cap = Caps::of(ContentKind::World).script_names;
        let many = (0..=cap).map(|i| name(0, &format!("_{i:06}"), texture, None)).collect();
        let found = check(assets(), many);
        assert!(found.contains("world.scripts.names: "), "{found}");
    }
}
