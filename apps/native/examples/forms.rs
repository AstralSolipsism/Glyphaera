//! Fixed-clock capture of five.json, including an interrupted rise.
use anyhow::Result;
use draw::{POSTER_SIZE, Renderer};
use std::{
    io::{self, Write},
    path::Path,
};

fn main() -> Result<()> {
    let examples = Path::new("apps/native/examples");
    let (pack, mut scene) = native::forms(
        Path::new("target/glyphaera"),
        30,
        &examples.join("five.json"),
        Some(&examples.join("spin.json")),
    )?;
    let mut renderer = pollster::block_on(Renderer::new(pack, None, POSTER_SIZE))?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    for frame in 0..144 {
        match frame {
            12 => scene.select_form("rise")?,
            30 => scene.select_form("fan")?,
            78 => scene.select_form("lean")?,
            _ => (),
        }
        out.write_all(&native::capture(&mut renderer, scene.pose(), POSTER_SIZE)?)?;
        scene.advance(1. / 24.);
    }
    Ok(out.flush()?)
}
