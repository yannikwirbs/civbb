//! Worlds from plain models (ADR 0284): a creator's settings file beside the model says the world's name, rules, spawn,
//! stations and scripts.

use civbb_format::hierarchy::NodeIndex;
use civbb_format::package::ContentKind;
use civbb_format::world::{EyeHeights, Rules, Scripts, Station, World};
use civbb_format::{BlobId, Caps, Role, validate};
use serde::Deserialize;

use crate::{Imported, item};

/// What a world that names nodes by their number cannot be built from.
const ORDER: &str = "nodes have to come after their parents, under one root";

/// A world's settings file.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// What players read.
    name: String,
    /// The compiled scripts' Wasm module, a file beside the settings.
    scripts: Option<String>,
    /// Where players start (ADR 0289).
    spawn: Option<Named>,
    /// What visitors may do.
    #[serde(default)]
    rules: Allowed,
    /// The seats.
    #[serde(default)]
    stations: Vec<Seat>,
}

/// [`Rules`] as a settings file says them.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Allowed {
    flight: bool,
    /// Lowest and highest, in metres.
    eye_height: Option<[f32; 2]>,
}

/// A [`Station`] as a settings file says it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Seat {
    seat: Named,
    exit: Named,
    #[serde(default = "seated")]
    seated: bool,
}

fn seated() -> bool {
    true
}

/// A node, by its name or by its number in the file.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
enum Named {
    Number(NodeIndex),
    Name(String),
}

impl Named {
    /// The node's index in the imported model; `setting` is what an error names.
    fn node(&self, setting: &str, imported: &Imported) -> Result<NodeIndex, String> {
        let nodes = &imported.avatar.hierarchy.nodes;
        match self {
            Self::Number(_) if imported.numbering.changed => Err(format!("{setting}: {ORDER}")),
            Self::Number(n) if (*n as usize) < nodes.len() => Ok(*n),
            Self::Number(n) => Err(format!("{setting}: the model has no node {n}")),
            Self::Name(name) => {
                let mut found = (nodes.iter().enumerate()).filter(|(_, n)| n.name == *name);
                match (found.next(), found.next()) {
                    _ if imported.numbering.shared.contains(name) => {
                        Err(format!("{setting}: two nodes are called {name:?}"))
                    }
                    (Some(_), Some(_)) => Err(format!("{setting}: two nodes are called {name:?}")),
                    (Some((i, _)), None) => Ok(i as NodeIndex),
                    (None, _) => Err(format!("{setting}: the model has no node called {name:?}")),
                }
            }
        }
    }
}

impl Settings {
    /// Reads and checks a settings file.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > item::MAX_SETTINGS {
            return Err(format!("more than {} bytes", item::MAX_SETTINGS));
        }
        let settings: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        item::check_name(&settings.name)?;
        if let Some([min, max]) = settings.rules.eye_height
            && !(min > 0.0 && min <= max && max.is_finite())
        {
            return Err("rules.eye_height: not 0 < min <= max".into());
        }
        Ok(settings)
    }
}

/// Makes a world of the import of a plain model. `resolve` reads the files that the settings name.
pub fn world(
    imported: &mut Imported,
    settings: &Settings,
    resolve: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<(), String> {
    if imported.avatar.avatar().is_none_or(|a| a.humanoid.is_some()) {
        return Err("the model is an avatar, with a humanoid skeleton: build it without --world".into());
    }
    let stations = (settings.stations.iter().enumerate())
        .map(|(i, s)| {
            Ok(Station {
                seat: s.seat.node(&format!("stations[{i}].seat"), imported)?,
                exit: s.exit.node(&format!("stations[{i}].exit"), imported)?,
                seated: s.seated,
            })
        })
        .collect::<Result<_, String>>()?;
    let spawn = settings.spawn.as_ref().map(|s| s.node("spawn", imported)).transpose()?;
    let scripts = match &settings.scripts {
        None => None,
        // A module names every node by its number.
        Some(_) if imported.numbering.changed => return Err(format!("scripts: {ORDER}")),
        Some(file) => {
            let failed = |e: &str| format!("scripts {file:?}: {e}");
            let bytes = resolve(file).ok_or_else(|| failed("no file of that name in the settings' folder"))?;
            // Whether it loads, the client says.
            if !bytes.starts_with(b"\0asm") {
                return Err(failed("not a Wasm module"));
            }
            let module = BlobId::of(&bytes);
            imported.blobs.insert(module, bytes);
            let (assets, objects, names) = imported.scripted.take().unwrap_or_default();
            Some(Scripts {
                module,
                assets,
                objects,
                names,
            })
        }
    };
    if imported.scripted.take().is_some() {
        imported
            .warnings
            .push("X_scripts without scripts in the settings: left out".into());
    }
    let model = &mut imported.avatar;
    model.name = settings.name.trim().into();
    model.role = Role::World(World {
        rules: Rules {
            flight: settings.rules.flight,
            eye_height: settings.rules.eye_height.map(|[min, max]| EyeHeights { min, max }),
        },
        stations,
        spawn,
        scripts,
    });
    let blobs = &imported.blobs;
    validate(model, &Caps::of(ContentKind::World), |id| blobs.contains_key(&id)).map_err(|errors| {
        let list: Vec<String> = errors.iter().map(ToString::to_string).collect();
        format!("invalid world: {}", list.join("; "))
    })
}
