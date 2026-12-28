use anyhow::{Context, Result};
use draw::{Formation, POSTER_SIZE, Phase, Renderer, Style};
use std::{env, fs, path::PathBuf};

fn main() -> Result<()> {
    let root = PathBuf::from(env::args().nth(1).context("expected atlas directory")?);
    let mut renderer = pollster::block_on(Renderer::new(native::load(&root)?, None, POSTER_SIZE))?;
    let out = root.join("styles");
    fs::create_dir(&out)?;
    for (name, score) in draw::studies()? {
        for style in [Style::Frost, Style::Amber] {
            let mut config = score.clone();
            draw::dress(&mut config, style)?;
            let dir = out.join(format!("{name}-{style:?}"));
            fs::create_dir_all(&dir)?;
            let bytes = serde_json::to_vec_pretty(&config)?;
            fs::write(dir.join("formation.json"), &bytes)?;
            let scene = native::still_with(Phase::New, &Formation::parse(&bytes)?);
            native::capture(&mut renderer, scene.pose(), POSTER_SIZE)?.save(dir.join("new.png"))?;
        }
    }
    Ok(())
}
