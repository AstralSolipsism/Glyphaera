//! Stream a static reference and two editable rotations at 24 fps.
use anyhow::{Context, Result};
use draw::{POSTER_SIZE, Playback, Renderer, Rotation, Scene};
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
};

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let root = PathBuf::from(args.next().context("expected atlas directory")?);
    let seed = args.next().context("expected static seed")?.parse()?;
    let rotations: [Rotation; 2] =
        serde_json::from_slice(&fs::read(args.next().context("expected rotation pair")?)?)?;
    let config = draw::sample_for(seed, Playback::Static)?.config;
    let pack = draw::Pack::with_formation(
        &fs::read(root.join("atlas.json"))?,
        &fs::read(root.join("atlas.png"))?,
        &config,
    )?;
    let mut a = Scene::from_formation(&pack.formation);
    let mut b = Scene::from_formation(&pack.formation);
    let mut renderer = pollster::block_on(Renderer::new(pack, None, POSTER_SIZE))?;
    let still = native::capture(&mut renderer, a.pose(), POSTER_SIZE)?;
    a.set_rotation(Some(rotations[0]))?;
    b.set_rotation(Some(rotations[1]))?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    let pitch = POSTER_SIZE[0] as usize * 4;
    for _ in 0..144 {
        let left = native::capture(&mut renderer, a.pose(), POSTER_SIZE)?;
        let right = native::capture(&mut renderer, b.pose(), POSTER_SIZE)?;
        for ((x, y), z) in still
            .chunks_exact(pitch)
            .zip(left.chunks_exact(pitch))
            .zip(right.chunks_exact(pitch))
        {
            out.write_all(x)?;
            out.write_all(y)?;
            out.write_all(z)?;
        }
        a.advance(1. / 24.);
        b.advance(1. / 24.);
    }
    out.flush()?;
    Ok(())
}
