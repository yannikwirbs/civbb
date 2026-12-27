//! Writes the example items' models and settings files into the folder given, for `civbb build --item`.

use std::path::PathBuf;

use civbb_corpus::{gltf, items};

fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(std::env::args_os().nth(1).expect("usage: items <folder>"));
    std::fs::create_dir_all(&dir)?;
    for item in items::items() {
        std::fs::write(dir.join(item.file).with_extension("glb"), gltf::to_glb(&item.model))?;
        std::fs::write(dir.join(item.file).with_extension("toml"), item.settings)?;
        if let Some((name, bytes)) = &item.image {
            std::fs::write(dir.join(name), bytes)?;
        }
    }
    Ok(())
}
