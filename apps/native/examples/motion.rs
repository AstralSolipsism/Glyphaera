//! Export matching camera pairs, or record the loaded formation at 24 fps.
use anyhow::{Context, Result};
use draw::{Composition, Emphasis, Formation, POSTER_SIZE, Phase, Renderer, Scene};
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
};

fn views(renderer: &mut Renderer, scene: &Scene) -> Result<[image::RgbaImage; 2]> {
    let mut pose = scene.pose().clone();
    pose.yaw = 0.;
    let front = native::capture(renderer, &pose, POSTER_SIZE)?;
    pose.yaw = 38_f32.to_radians();
    Ok([front, native::capture(renderer, &pose, POSTER_SIZE)?])
}

fn dress(
    renderer: &mut Renderer,
    dir: PathBuf,
    mut args: impl Iterator<Item = String>,
) -> Result<()> {
    let seed = args.next().context("expected seed")?.parse()?;
    let index = args.next().context("expected variant")?.parse()?;
    let plan: Composition = serde_json::from_slice(&fs::read(
        args.next().context("expected composition file")?,
    )?)?;
    anyhow::ensure!(args.next().is_none(), "expected --dress SEED VARIANT FILE");
    let build = |mode| {
        plan.select_with(seed, Some(index), Some(mode))
            .map(|s| s.winner)
    };
    let trace = build(Emphasis::Trace)?;
    let echo = build(Emphasis::Echo)?;
    fs::create_dir(&dir)?;
    let save = |renderer: &mut Renderer, name: &str, scene: &Scene| -> Result<()> {
        let [front, side] = views(renderer, scene)?;
        front.save(dir.join(format!("{name}.png")))?;
        side.save(dir.join(format!("{name}-side.png")))?;
        Ok(())
    };
    let trace_scene = Scene::from_formation(&Formation::parse(&trace.config)?);
    let echo_scene = Scene::from_formation(&Formation::parse(&echo.config)?);
    fs::write(dir.join("trace.json"), trace.config)?;
    fs::write(dir.join("echo.json"), echo.config)?;
    save(renderer, "trace", &trace_scene)?;
    save(renderer, "echo", &echo_scene)?;
    renderer.ink_only();
    save(renderer, "wire", &Scene::from_formation(&trace.wire))?;
    save(renderer, "trace-ink", &trace_scene)?;
    save(renderer, "echo-ink", &echo_scene)?;
    Ok(())
}

fn comparison(renderer: &mut Renderer, scene: &Scene) -> Result<[image::RgbaImage; 2]> {
    let first = native::capture(renderer, scene.pose(), POSTER_SIZE)?;
    renderer.toggle_assembly();
    let second = native::capture(renderer, scene.pose(), POSTER_SIZE)?;
    renderer.toggle_assembly();
    Ok(if scene.pose().formation.assembled() {
        [second, first]
    } else {
        [first, second]
    })
}

fn record(renderer: &mut Renderer, formation: &Formation, compare: bool) -> Result<()> {
    let mut scene = Scene::with_formation(Phase::New, 0., formation);
    let mut stream = io::BufWriter::new(io::stdout().lock());
    let pitch = POSTER_SIZE[0] as usize * 4;
    let end = if compare { 342 } else { 312 };
    for frame in 0..end {
        // Settle, reverse during close, redirect during open, then repeat.
        match frame {
            12 | 119 => scene.select(Phase::Gibbous),
            108 => scene.select(Phase::Quarter),
            222 | 234 if !compare => scene.select(Phase::Quarter),
            246 if compare => scene.select(Phase::Quarter),
            150 => scene.select(Phase::Full),
            _ => {}
        }
        let [front, side] = if compare {
            comparison(renderer, &scene)?
        } else {
            views(renderer, &scene)?
        };
        for (left, right) in front.chunks_exact(pitch).zip(side.chunks_exact(pitch)) {
            stream.write_all(left)?;
            stream.write_all(right)?;
        }
        scene.advance(1. / 24.);
    }
    stream.flush()?;
    Ok(())
}

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let root = PathBuf::from(args.next().context("expected atlas directory")?);
    let pack = native::load(&root)?;
    let formation = pack.formation.clone();
    let mut renderer = pollster::block_on(Renderer::new(pack, None, POSTER_SIZE))?;
    match args.next().as_deref() {
        Some("--record") => return record(&mut renderer, &formation, false),
        Some("--compare") => return record(&mut renderer, &formation, true),
        Some("--dress") => return dress(&mut renderer, root.join("dress"), args),
        Some("--ink") => {
            renderer.ink_only();
            let scene = native::still_with(Phase::New, &formation);
            let [original, dressed] = comparison(&mut renderer, &scene)?;
            original.save(root.join("original.png"))?;
            dressed.save(root.join("assembled.png"))?;
            return Ok(());
        }
        None => (),
        _ => anyhow::bail!(
            "motion <pack-directory> [--record | --compare | --ink | --dress SEED VARIANT FILE]"
        ),
    }
    let out = root.join("motions");
    fs::create_dir(&out)?;
    for (name, score) in draw::motions()? {
        let dir = out.join(name);
        fs::create_dir(&dir)?;
        let config = serde_json::to_vec_pretty(&score)?;
        fs::write(dir.join("formation.json"), &config)?;
        let scene = Scene::with_formation(Phase::Gibbous, 0., &Formation::parse(&config)?);
        let [front, side] = views(&mut renderer, &scene)?;
        front.save(dir.join("front.png"))?;
        side.save(dir.join("side.png"))?;
    }
    Ok(())
}
