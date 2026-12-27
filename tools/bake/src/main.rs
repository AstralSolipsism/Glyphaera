use anyhow::Result;
use std::{fs, path::Path};

fn main() -> Result<()> {
    let root = Path::new("art");
    let recipe = serde_json::from_slice(&fs::read(root.join("recipe.json"))?)?;
    let (json, png) = bake::bake(root, recipe)?;
    let out = Path::new("target/glyphaera");
    fs::create_dir_all(out)?;
    fs::write(out.join("atlas.png"), png)?;
    fs::write(out.join("atlas.json"), json)?;
    Ok(())
}
