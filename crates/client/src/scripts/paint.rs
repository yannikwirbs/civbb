//! The materials of a world as its scripts leave them: what a value set under a name of Unity's does to one (ADR 0311).

use std::collections::{BTreeMap, BTreeSet};

use civbb_anim::material::{Given, give};
use civbb_format::Document;
use civbb_format::material::Material;
use civbb_format::world::{Asset, MaterialName};
use civbb_script_host::Value;

/// Names that nothing shows which are printed.
const SAID: usize = 32;
/// Characters printed of a name from the world.
const NAME: usize = 64;

/// The part of the list's materials the client keeps.
#[derive(Default)]
pub(super) struct Paint {
    /// Strictly ascending by (asset, name).
    names: Vec<MaterialName>,
    /// Per material of the document that the list names, as it is now.
    materials: BTreeMap<u32, Material>,
    /// Those that have changed since [`Paint::hand`].
    marked: BTreeSet<u32>,
    /// What has been said not to be shown: asset and name.
    said: Vec<(u32, String)>,
}

impl Paint {
    pub(super) fn of(world: &Document, assets: &[Asset], names: &[MaterialName]) -> Self {
        let materials = assets.iter().filter_map(|a| match *a {
            Asset::Material(m) => Some((m, world.materials.get(m as usize)?.clone())),
            _ => None,
        });
        Self {
            names: names.to_vec(),
            materials: materials.collect(),
            ..Self::default()
        }
    }

    /// Takes what a script has set under `name` on the material that is asset `asset`; false where that is not shown.
    pub(super) fn set(&mut self, assets: &[Asset], asset: u32, name: &str, value: &Value) -> bool {
        let shown = self.give(assets, asset, name, value).is_some();
        if !shown {
            self.say(assets, asset, name);
        }
        shown
    }

    fn give(&mut self, assets: &[Asset], asset: u32, name: &str, value: &Value) -> Option<()> {
        let at = (self.names)
            .binary_search_by(|n| (n.material, n.name.as_str()).cmp(&(asset, name)))
            .ok()?;
        let given = match *value {
            Value::Color(c) => Given::Color(c),
            Value::Number(n) => Given::Number(n),
            Value::Asset(None) => Given::Texture(None),
            Value::Asset(Some(a)) => match assets.get(a as usize)? {
                &Asset::Texture(t) => Given::Texture(Some(t)),
                _ => return None,
            },
            _ => return None,
        };
        let &Asset::Material(material) = assets.get(asset as usize)? else {
            return None;
        };
        let held = self.materials.get_mut(&material)?;
        let mut new = held.clone();
        if !give(&mut new, &self.names[at].means, given) {
            return None;
        }
        // Scripts write the same value every frame.
        if new != *held {
            *held = new;
            self.marked.insert(material);
        }
        Some(())
    }

    fn say(&mut self, assets: &[Asset], asset: u32, name: &str) {
        let cut = |text: &str| super::printable(&text.chars().take(NAME).collect::<String>());
        let what = (asset, cut(name));
        if self.said.len() >= SAID || self.said.contains(&what) {
            return;
        }
        let material = match assets.get(asset as usize) {
            Some(Asset::Material(m)) => self.materials.get(m).map_or("", |m| m.name.as_str()),
            _ => "",
        };
        eprintln!(
            "civbb-client: the world's scripts set `{}` of material `{}`, which is not shown",
            what.1,
            cut(material)
        );
        self.said.push(what);
    }

    /// Gives `take` each material of the document that has changed since the last call.
    pub(super) fn hand(&mut self, mut take: impl FnMut(u32, &Material)) {
        for index in std::mem::take(&mut self.marked) {
            if let Some(material) = self.materials.get(&index) {
                take(index, material);
            }
        }
    }
}
