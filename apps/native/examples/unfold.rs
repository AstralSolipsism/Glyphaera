//! Rehearse two saved assets, writing per-frame poses to stderr and RGBA to stdout.
use anyhow::{Context, Result, ensure};
use draw::{Camera, POSTER_SIZE, Planar, Renderer, Show, Unfold};
use serde_json::json;
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    time::{Duration, Instant},
};

fn prepare(print: &str, dir: &Path, order: Option<&str>) -> Result<(Renderer, Unfold)> {
    let print = Planar::parse(&fs::read(print)?)?;
    let view = serde_json::from_slice(&fs::read(dir.join("spatial.json"))?)?;
    let pack = native::configured_pack(
        Path::new("target/glyphaera"),
        &fs::read(dir.join("formation.json"))?,
    )?;
    let order: Option<Vec<String>> = order
        .map(|f| -> Result<_> { Ok(serde_json::from_slice(&fs::read(f)?)?) })
        .transpose()?;
    let space = pack.formation.clone();
    let mut renderer = pollster::block_on(Renderer::new(pack, None, POSTER_SIZE))?;
    let study = renderer.unfold(print, &space, view, order.as_deref())?;
    Ok((renderer, study))
}

fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    ensure!(
        matches!(args.len(), 5 | 6),
        "unfold PRINT SPACE_DIR SHOW SECONDS trace|frames|live [ORDER]"
    );
    let mut show: Show = serde_json::from_slice(&fs::read(&args[2])?)?;
    let duration = Duration::from_secs(args[3].parse()?);
    ensure!(!duration.is_zero(), "expected a positive duration");
    let mode = args[4].as_str();
    ensure!(
        matches!(mode, "trace" | "frames" | "live"),
        "expected trace, frames or live"
    );
    let (mut renderer, mut study) = prepare(
        &args[0],
        Path::new(&args[1]),
        args.get(5).map(String::as_str),
    )?;
    replay(&mut renderer, &mut study, &mut show, duration, mode)
}

fn replay(
    renderer: &mut Renderer,
    study: &mut Unfold,
    show: &mut Show,
    duration: Duration,
    mode: &str,
) -> Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut last = Duration::ZERO;
    let start = Instant::now();
    for i in 0_u64.. {
        let time = if mode == "live" {
            start.elapsed()
        } else {
            Duration::from_secs_f64(i as f64 / 24.)
        };
        if time >= duration {
            break;
        }
        show.tick(study, time - last, None)
            .with_context(|| format!("frame {i}"))?;
        last = time;
        let pose = study.pose();
        let camera = Camera::new(&pose, POSTER_SIZE);
        let seats = study
            .mapping()
            .map(|(layer, j)| {
                let d = pose.satellites[j];
                let p = camera.clip(d.center);
                json!({
                    "layer": layer, "seat": pose.formation.children()[j].id,
                    "center": d.center.to_array(), "radius": d.radius,
                    "rotation": d.rotation.to_array(), "spin": d.spin,
                    "screen": [(1. + p.x/p.w)*0.5, (1. - p.y/p.w)*0.5]
                })
            })
            .collect::<Vec<_>>();
        eprintln!(
            "{}",
            json!({
                "frame": i, "t": time.as_secs_f64(), "u": study.progress(),
                "yaw": pose.yaw.to_degrees(), "seats": seats
            })
        );
        if mode != "trace" {
            let pixels =
                native::capture_with(renderer, POSTER_SIZE, |r, v| r.paint_unfold(study, v))?;
            out.write_all(&pixels)?;
        }
    }
    Ok(out.flush()?)
}
