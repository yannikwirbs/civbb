//! `X_scripts` (ADR 0294): the assets a world's scripts may name and the components its objects start with, from the
//! file's numbers into the document's. Whether what they then say holds together, the validation of a world checks.

use civbb_format::material::ColorSpace;
use civbb_format::world::{Asset, ScriptObject, StartValue};
use image::ExtendedColorType;
use serde::Deserialize;

use super::{Importer, Scripted, material};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct XScripts {
    #[serde(default)]
    assets: Vec<XAsset>,
    #[serde(default)]
    objects: Vec<XObject>,
}

/// One of `material`, `mesh` (the node that carries it), `texture` with `srgb`, or `clip` (of `X_audio`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct XAsset {
    material: Option<u32>,
    mesh: Option<u32>,
    texture: Option<u32>,
    srgb: Option<bool>,
    clip: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct XObject {
    node: u32,
    kinds: u32,
    #[serde(default)]
    values: Vec<(u32, StartValue)>,
}

impl Importer<'_> {
    /// `clips` is the number of `X_audio`'s clips.
    pub(super) fn scripts(&mut self, x: XScripts, clips: usize) -> Result<Scripted, String> {
        // Before any asset makes a texture of its own.
        let cap = self.caps.script_assets;
        if x.assets.len() > cap {
            return Err(format!("X_scripts: {} assets exceeds cap {cap}", x.assets.len()));
        }
        let mut assets = Vec::with_capacity(x.assets.len());
        for (i, a) in x.assets.iter().enumerate() {
            let asset = self.script_asset(a, clips);
            assets.push(asset.map_err(|e| format!("X_scripts: asset {i}: {e}"))?);
        }
        let objects = (x.objects.into_iter())
            .map(|o| {
                Ok(ScriptObject {
                    node: self.x_node("X_scripts", o.node)?,
                    kinds: o.kinds,
                    values: o.values,
                })
            })
            .collect::<Result<_, String>>()?;
        let names = self.material_names(&mut assets);
        Ok((assets, objects, names))
    }

    fn script_asset(&mut self, a: &XAsset, clips: usize) -> Result<Asset, String> {
        let doc = self.doc;
        match (a.material, a.mesh, a.texture, a.clip, a.srgb) {
            (Some(i), None, None, None, None) => {
                if i as usize >= doc.materials().len() {
                    return Err(format!("material {i} does not exist"));
                }
                Ok(Asset::Material(i))
            }
            (None, Some(node), None, None, None) => {
                let at = self.x_node("mesh", node)?;
                let mesh = self.node_meshes.get(&at);
                let mesh = mesh.ok_or_else(|| format!("node {node} has no mesh"))?;
                Ok(Asset::Mesh(*mesh as u32))
            }
            (None, None, Some(i), None, Some(srgb)) => {
                let texture = doc.textures().nth(i as usize);
                let texture = texture.ok_or_else(|| format!("texture {i} does not exist"))?;
                let space = if srgb { ColorSpace::Srgb } else { ColorSpace::Linear };
                if let Some(slot) = self.slot(&texture, 0, None, space) {
                    return Ok(Asset::Texture(slot.texture));
                }
                // White in its place, so that the numbers after it stay.
                self.warnings
                    .push(format!("X_scripts: texture {i} cannot be read; white in its place"));
                let white = material::png(&[u8::MAX; 4], 1, 1, ExtendedColorType::Rgba8)?;
                let name = texture.name().unwrap_or("texture").into();
                Ok(Asset::Texture(self.add_png(name, space, white)))
            }
            (None, None, None, Some(i), None) => {
                if i as usize >= clips {
                    return Err(format!("clip {i} does not exist"));
                }
                Ok(Asset::Clip(i))
            }
            _ => Err("not one of `material`, `mesh`, `texture` with `srgb`, or `clip`".into()),
        }
    }
}
