//! Render a six-second replay of the native C/R inputs at 24 fps.
use anyhow::{Context, Result};
use draw::{POSTER_SIZE, Renderer, Show};
use std::{
    io::{self, Write},
    path::Path,
    time::Duration,
};

fn main() -> Result<()> {
    let examples = Path::new("apps/native/examples");
    let mut args = std::env::args().skip(1);
    let seed = args.next().context("expected seed")?.parse()?;
    let file = args.next().context("expected show file")?;
    let mut show: Show = serde_json::from_slice(&std::fs::read(file)?)?;
    let (pack, mut scene) = native::forms(
        Path::new("target/glyphaera"),
        seed,
        &examples.join("five.json"),
        Some(&examples.join("spin.json")),
    )?;
    let mut renderer = pollster::block_on(Renderer::new(pack, None, POSTER_SIZE))?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut last = Duration::ZERO;
    for frame in 0..144 {
        let now = Duration::from_secs_f64(frame as f64 / 24.);
        let event = match frame {
            6 | 30 => Some("release"),
            12 => Some("charge"),
            _ => None,
        };
        show.tick(&mut scene, now - last, event)?;
        last = now;
        out.write_all(&native::capture(&mut renderer, scene.pose(), POSTER_SIZE)?)?;
    }
    Ok(out.flush()?)
}
