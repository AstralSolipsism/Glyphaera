use anyhow::{Context, Result};
use draw::{Formation, POSTER_SIZE, Pack, Phase, Playback, Pose, Poster, Renderer, Scene};
use image::RgbaImage;
use serde_json::{Value, json};
use std::{fs, path::Path, sync::mpsc};

pub fn load(root: &Path) -> Result<Pack> {
    let json = fs::read(root.join("atlas.json"))?;
    let png = fs::read(root.join("atlas.png"))?;
    match fs::read(root.join("formation.json")) {
        Ok(config) => Pack::with_formation(&json, &png, &config),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Pack::open(&json, &png),
        Err(e) => Err(e.into()),
    }
}

pub fn still(id: Phase) -> Scene {
    still_with(id, &Formation::default())
}

pub fn still_with(id: Phase, formation: &Formation) -> Scene {
    Scene::with_formation(id, draw::still_time(id), formation)
}

pub fn replay(index: &[u8], release: &str) -> Result<Vec<Scene>> {
    replay_with(index, release, &Formation::default())
}

fn replay_with(index: &[u8], release: &str, formation: &Formation) -> Result<Vec<Scene>> {
    let posters: Vec<Poster> = serde_json::from_slice(index)?;
    anyhow::ensure!(
        posters.len() == Phase::ALL.len()
            && Phase::ALL
                .iter()
                .all(|id| posters.iter().any(|p| p.id == *id)),
        "incomplete poster set"
    );
    posters
        .iter()
        .map(|p| p.restore_with(release, formation))
        .collect()
}

pub fn capture(renderer: &mut Renderer, pose: &Pose, size: [u32; 2]) -> Result<RgbaImage> {
    capture_with(renderer, size, |r, view| r.paint(pose, size, view))
}

pub fn capture_with(
    renderer: &mut Renderer,
    [width, height]: [u32; 2],
    paint: impl FnOnce(&mut Renderer, &wgpu::TextureView),
) -> Result<RgbaImage> {
    let pitch = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let bytes = u64::from(pitch) * u64::from(height);
    anyhow::ensure!(
        bytes <= renderer.device.limits().max_buffer_size,
        "target exceeds readback limit"
    );
    let extent = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    paint(renderer, &texture.create_view(&Default::default()));
    let buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = renderer.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: None,
            },
        },
        extent,
    );
    renderer.queue.submit([encoder.finish()]);
    let (tx, rx) = mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |status| {
        tx.send(status).unwrap()
    });
    renderer.device.poll(wgpu::PollType::wait_indefinitely())?;
    rx.recv()??;
    let data = buffer.slice(..).get_mapped_range()?;
    let mut pixels = RgbaImage::new(width, height);
    for (src, dst) in data
        .chunks_exact(pitch as usize)
        .zip(pixels.chunks_exact_mut((width * 4) as usize))
    {
        dst.copy_from_slice(&src[..dst.len()]);
    }
    Ok(pixels)
}

/// Reuse the atlas and renderer for every seed. Never overwrite edited samples.
pub async fn samples(root: &Path, seeds: std::ops::RangeInclusive<u64>) -> Result<()> {
    samples_for(root, seeds, Playback::Lunar).await
}

pub async fn samples_for(
    root: &Path,
    seeds: std::ops::RangeInclusive<u64>,
    playback: Playback,
) -> Result<()> {
    sample_batch(root, seeds, playback, None, false).await
}

pub async fn sample_batch(
    root: &Path,
    seeds: std::ops::RangeInclusive<u64>,
    playback: Playback,
    variant: Option<usize>,
    diagnostics: bool,
) -> Result<()> {
    sample_batch_with(root, seeds, playback, variant, diagnostics, None).await
}

pub async fn sample_batch_with(
    root: &Path,
    seeds: std::ops::RangeInclusive<u64>,
    playback: Playback,
    variant: Option<usize>,
    diagnostics: bool,
    composition: Option<&draw::Composition>,
) -> Result<()> {
    let mode = composition.map_or(Sampling::Free, Sampling::Composition);
    export_samples(root, seeds, playback, variant, diagnostics, mode).await
}

pub enum Sampling<'a> {
    Free,
    Spatial(draw::Spatial),
    Cast,
    Composition(&'a draw::Composition),
    Intent(draw::Intent),
    DirectV1(draw::Intent),
    Explore(usize),
}

pub async fn export_samples(
    root: &Path,
    seeds: std::ops::RangeInclusive<u64>,
    playback: Playback,
    variant: Option<usize>,
    diagnostics: bool,
    mode: Sampling<'_>,
) -> Result<()> {
    anyhow::ensure!(
        matches!(mode, Sampling::Free) || playback == Playback::Static,
        "--cast, --composition, --intent, --direct-v1 and --explore require --static"
    );
    anyhow::ensure!(
        !matches!(mode, Sampling::Explore(_)) || variant.is_none(),
        "use --variant without --explore to retrieve one explored sample"
    );
    let mut renderer = Renderer::new(load(root)?, None, POSTER_SIZE).await?;
    let mut out = root.join("samples");
    match mode {
        Sampling::Spatial(_) => out.push("spatial"),
        Sampling::Cast => out.push("cast"),
        Sampling::Intent(_) => out.push("intent"),
        Sampling::DirectV1(_) => out.push("direct_v1"),
        Sampling::Explore(_) => out.push("explore"),
        _ => {}
    }
    fs::create_dir_all(&out)?;
    let mut selected = Vec::new();
    let mut failed = 0;
    for seed in seeds {
        let dir = sample_dir(&out, seed, variant)?;
        let mut log = diagnostics.then(draw::DecisionLog::default);
        let write_log = |log: Option<draw::DecisionLog>| -> Result<()> {
            if let Some(log) = log {
                fs::write(dir.join("decisions.json"), serde_json::to_vec_pretty(&log)?)?;
            }
            Ok(())
        };
        let result = match mode {
            Sampling::Free => draw::Source::Free(playback).select(seed, variant, log.as_mut()),
            Sampling::Spatial(request) => {
                fs::write(
                    dir.join("spatial.json"),
                    serde_json::to_vec_pretty(&request)?,
                )?;
                draw::Source::Spatial(request).select(seed, variant, log.as_mut())
            }
            Sampling::Cast => draw::Source::Free(playback)
                .select_cast(seed, variant, log.as_mut())
                .and_then(|selection| {
                    let score = Formation::parse(&selection.winner.config)?;
                    let graph = draw::Forms::cast(&score)?;
                    let bytes = serde_json::to_vec_pretty(&graph)?;
                    Scene::from_formation(&score).set_forms(graph)?;
                    fs::write(dir.join("forms.json"), bytes)?;
                    Ok(selection)
                }),
            Sampling::Composition(plan) => {
                draw::Source::Plan(plan, None).select(seed, variant, log.as_mut())
            }
            Sampling::Intent(intent) => {
                fs::write(dir.join("intent.json"), serde_json::to_vec_pretty(&intent)?)?;
                draw::Source::Intent(intent).select(seed, variant, log.as_mut())
            }
            Sampling::DirectV1(intent) => {
                fs::write(
                    dir.join("direct_v1.json"),
                    serde_json::to_vec_pretty(&intent)?,
                )?;
                draw::Source::DirectV1(intent).select(seed, variant, log.as_mut())
            }
            Sampling::Explore(additional) => {
                match draw::explore_with_log(seed, additional, log.as_mut()) {
                    Ok(page) => {
                        write_log(log)?;
                        write_exploration(
                            &mut renderer,
                            &dir,
                            seed,
                            additional,
                            page,
                            diagnostics,
                        )?;
                        continue;
                    }
                    Err(error) => Err(error),
                }
            }
        };
        write_log(log)?;
        let selection = match result {
            Ok(sample) => sample,
            Err(error) => {
                fs::write(dir.join("failure.txt"), format!("{error:#}"))?;
                failed += 1;
                continue;
            }
        };
        let sample = selection.winner;
        let mut report = json!({
            "seed":seed, "variant":variant, "attempts":selection.trials.len(), "trials":selection.trials
        });
        if let Sampling::DirectV1(intent) = mode {
            report["direct_v1"] = json!(intent);
        }
        if diagnostics {
            let near: Vec<_> = selected
                .iter()
                .filter_map(|(id, prior)| sample.skeleton.near(prior).then_some(*id))
                .collect();
            report["nearEarlier"] = near.into();
        }
        write_sample(&mut renderer, &dir, &sample, report, diagnostics)?;
        if diagnostics {
            selected.push((seed, sample.skeleton));
        }
    }
    check_batch(failed)
}

fn check_batch(failed: usize) -> Result<()> {
    anyhow::ensure!(
        failed == 0,
        "{failed} seeds failed, see failure.txt in their directories"
    );
    Ok(())
}

fn sample_dir(out: &Path, seed: u64, variant: Option<usize>) -> Result<std::path::PathBuf> {
    let dir = out.join(match variant {
        Some(index) => format!("{seed}-{index}"),
        None => seed.to_string(),
    });
    fs::create_dir(&dir).with_context(|| format!("creating sample {}", dir.display()))?;
    Ok(dir)
}

pub async fn print_renderer(
    root: &Path,
    target: Option<wgpu::SurfaceTarget<'static>>,
    size: [u32; 2],
) -> Result<Renderer> {
    Renderer::planar_target(
        &fs::read(root.join("atlas.json"))?,
        &fs::read(root.join("atlas.png"))?,
        target,
        size,
    )
    .await
}

pub fn capture_planar(
    renderer: &mut Renderer,
    print: &draw::Planar,
    wire: bool,
) -> Result<RgbaImage> {
    capture_with(renderer, print.size(), |r, view| {
        r.paint_planar(print, wire, view)
    })
}

fn print_pair(file: &Path, renderer: &mut Renderer, print: &draw::Planar) -> Result<()> {
    for (name, wire) in [("planar.png", false), ("wire.png", true)] {
        capture_planar(renderer, print, wire)?.save(file.with_file_name(name))?;
    }
    Ok(())
}

pub async fn export_planar(root: &Path, file: &Path) -> Result<()> {
    let print = draw::Planar::parse(&fs::read(file)?)?;
    let mut renderer = print_renderer(root, None, print.size()).await?;
    print_pair(file, &mut renderer, &print)
}

pub async fn planar_samples(
    root: &Path,
    seeds: std::ops::RangeInclusive<u64>,
    size: [u32; 2],
    variant: Option<usize>,
    plan: Option<&draw::PlanarPlan>,
) -> Result<()> {
    let mut renderer = print_renderer(root, None, size).await?;
    let out = root.join("samples/planar");
    fs::create_dir_all(&out)?;
    let mut failed = 0;
    for seed in seeds {
        let dir = sample_dir(&out, seed, variant)?;
        if let Some(plan) = plan {
            fs::write(
                dir.join("composition.json"),
                serde_json::to_vec_pretty(plan)?,
            )?;
        }
        let pick = match draw::Planar::select(seed, size, variant, plan) {
            Ok(pick) => pick,
            Err(error) => {
                fs::write(dir.join("failure.txt"), format!("{error:#}"))?;
                failed += 1;
                continue;
            }
        };
        let report = json!({"seed":seed,"size":size,"variant":variant,"candidate":pick.winner.index(),
            "attempts":pick.trials.len(),"trials":pick.trials});
        fs::write(
            dir.join("quality.json"),
            serde_json::to_vec_pretty(&report)?,
        )?;
        let file = dir.join("planar.json");
        fs::write(&file, serde_json::to_vec_pretty(&pick.winner)?)?;
        print_pair(&file, &mut renderer, &pick.winner)?;
    }
    check_batch(failed)
}

fn write_exploration(
    renderer: &mut Renderer,
    dir: &Path,
    seed: u64,
    additional: usize,
    page: draw::Exploration,
    diagnostics: bool,
) -> Result<()> {
    let log = json!({
        "seed":seed, "playback":Playback::Static, "additional":additional,
        "initial":page.initial, "discoveries":page.discoveries, "trials":page.trials
    });
    fs::write(
        dir.join("exploration.json"),
        serde_json::to_vec_pretty(&log)?,
    )?;
    for (i, sample) in page.samples.iter().enumerate() {
        let path = dir.join(sample.index.to_string());
        fs::create_dir(&path)?;
        let near: Vec<_> = page.samples[..i]
            .iter()
            .filter(|s| sample.skeleton.near(&s.skeleton))
            .map(|s| s.index)
            .collect();
        let report = json!({"seed":seed,"variant":sample.index,"nearEarlier":near});
        write_sample(renderer, &path, sample, report, diagnostics)?;
    }
    Ok(())
}

fn write_sample(
    renderer: &mut Renderer,
    dir: &Path,
    sample: &draw::Sample,
    mut report: Value,
    diagnostics: bool,
) -> Result<()> {
    let formation = Formation::parse(&sample.config)?;
    let playback = formation.playback();
    report["playback"] = json!(playback);
    report["candidate"] = sample.index.into();
    report["distribution"] = sample.distribution.into();
    report["rejected"] = json!(sample.rejected);
    if playback == Playback::Static {
        report["structure"] = json!(sample.structure());
    }
    if !sample.regions.is_empty() {
        report["regions"] = serde_json::to_value(&sample.regions)?;
    }
    if !sample.adjustments.is_empty() {
        report["adjustments"] = json!(sample.adjustments);
    }
    if let Some(plan) = &sample.composition {
        fs::write(
            dir.join("composition.json"),
            serde_json::to_vec_pretty(plan)?,
        )?;
    }
    if diagnostics {
        report["rating"] = serde_json::to_value(draw::Rating::of(&formation))?;
    }
    fs::write(
        dir.join("quality.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    let scene = Scene::from_formation(&formation);
    fs::write(dir.join("formation.json"), &sample.config)?;
    capture(renderer, scene.pose(), POSTER_SIZE)?.save(dir.join(match playback {
        Playback::Static => "static.png",
        Playback::Lunar => "new.png",
    }))?;
    let mut wire = |score: &Formation, name: &str| -> Result<()> {
        let scene = Scene::from_formation(score);
        let frame = capture(renderer, scene.pose(), POSTER_SIZE)?;
        image::imageops::grayscale(&frame).save(dir.join(name))?;
        Ok(())
    };
    wire(&sample.wire, "wire.png")?;
    if let Some(first) = &sample.first_rejected {
        wire(first, "rejected.png")?;
    }
    Ok(())
}

/// Sample every study with the same camera and time. The third pose
/// exposes the authored axes of the spherical rings.
pub async fn wireframes(root: &Path) -> Result<()> {
    let mut renderer = Renderer::new(load(root)?, None, POSTER_SIZE).await?;
    let out = root.join("wireframes");
    fs::create_dir(&out).with_context(|| format!("creating {}", out.display()))?;
    for (name, score) in draw::wireframes()? {
        let config = serde_json::to_vec_pretty(&score)?;
        let scene = Scene::with_formation(Phase::Gibbous, 0., &Formation::parse(&config)?);
        let dir = out.join(name);
        fs::create_dir(&dir)?;
        fs::write(dir.join("formation.json"), config)?;
        let frame = capture(&mut renderer, scene.pose(), POSTER_SIZE)?;
        image::imageops::grayscale(&frame).save(dir.join("wire.png"))?;
    }
    Ok(())
}

pub async fn export(root: &Path, frames: bool) -> Result<()> {
    let pack = load(root)?;
    let release = pack.release_id.clone();
    let formation = pack.formation.clone();
    let mut renderer = Renderer::new(pack, None, POSTER_SIZE).await?;
    if formation.playback() == Playback::Static {
        let scene = Scene::from_formation(&formation);
        capture(&mut renderer, scene.pose(), POSTER_SIZE)?.save(root.join("static.png"))?;
        return Ok(());
    }
    let mut posters = Vec::new();
    let dir = root.join("frames");
    if frames {
        fs::create_dir_all(&dir)?;
    }
    for id in Phase::ALL {
        let scene = still_with(id, &formation);
        let poster = scene.poster(&release);
        let pixels = capture(&mut renderer, scene.pose(), poster.size)?;
        if frames {
            // Hold time, spin and light fixed while inspecting the oblique projection.
            pixels.save(dir.join(format!("{}-front.png", poster.frame_key)))?;
            let mut side = scene.pose().clone();
            side.yaw = 38_f32.to_radians();
            capture(&mut renderer, &side, poster.size)?
                .save(dir.join(format!("{}-side.png", poster.frame_key)))?;
        }
        // Measured qualities within the 150 kB landing budget per pose.
        let quality = match id {
            Phase::New => 54.,
            Phase::Quarter => 54.,
            Phase::Gibbous => 52.,
            Phase::Full => 41.,
        };
        let encoded =
            webp::Encoder::from_rgba(&pixels, pixels.width(), pixels.height()).encode(quality);
        fs::write(root.join(format!("{}.webp", poster.frame_key)), &*encoded)?;
        posters.push(poster);
    }
    let index = serde_json::to_vec_pretty(&posters)?;
    let scenes = replay_with(&index, &release, &formation)?;
    fs::write(root.join("posters.json"), index)?;
    if frames {
        tour(&mut renderer, &dir, scenes)?;
    }
    Ok(())
}

/// Use an existing release without regenerating any of its inputs.
pub async fn replay_pack(root: &Path) -> Result<()> {
    let pack = load(root)?;
    let scenes = replay_with(
        &fs::read(root.join("posters.json"))?,
        &pack.release_id,
        &pack.formation,
    )?;
    let mut renderer = Renderer::new(pack, None, POSTER_SIZE).await?;
    let dir = root.join("frames");
    fs::create_dir_all(&dir)?;
    tour(&mut renderer, &dir, scenes)
}

fn tour(renderer: &mut Renderer, dir: &Path, scenes: Vec<Scene>) -> Result<()> {
    let mut scene = scenes
        .into_iter()
        .find(|s| s.pose().target == Phase::New)
        .unwrap();
    let mut n = 0;
    // Traverse every directed edge once in the same world. Then
    // redirect twice during opening and repeat the last selection.
    let tour = [
        Phase::Quarter,
        Phase::New,
        Phase::Gibbous,
        Phase::New,
        Phase::Full,
        Phase::Quarter,
        Phase::Gibbous,
        Phase::Quarter,
        Phase::Full,
        Phase::Gibbous,
        Phase::Full,
        Phase::New,
    ];
    let shots = tour.into_iter().map(|id| (id, 38)).chain([
        (Phase::Gibbous, 28),
        (Phase::Full, 28),
        (Phase::New, 8),
        (Phase::New, 30),
    ]);
    for (id, count) in shots {
        scene.select(id);
        for _ in 0..count {
            capture(renderer, scene.pose(), [896, 640])?.save(dir.join(format!("{n:03}.png")))?;
            scene.advance(0.1);
            n += 1;
        }
    }
    Ok(())
}

pub fn static_pack(root: &Path, seed: u64) -> Result<Pack> {
    let config = draw::sample_for(seed, Playback::Static)?.config;
    configured_pack(root, &config)
}

pub fn configured_pack(root: &Path, config: &[u8]) -> Result<Pack> {
    Pack::with_formation(
        &fs::read(root.join("atlas.json"))?,
        &fs::read(root.join("atlas.png"))?,
        config,
    )
}

/// Mount an editable graph on a seed or a saved composition, optionally with spin.
pub fn forms(
    root: &Path,
    source: impl ToString,
    path: &Path,
    spin: Option<&Path>,
) -> Result<(Pack, Scene)> {
    forms_with_variant(root, source, path, spin, None)
}

pub fn forms_with_variant(
    root: &Path,
    source: impl ToString,
    path: &Path,
    spin: Option<&Path>,
    variant: Option<usize>,
) -> Result<(Pack, Scene)> {
    let source = source.to_string();
    let auto = path == Path::new("--auto");
    let forms: Option<draw::Forms> = if auto || path == Path::new("--none") {
        None
    } else {
        Some(serde_json::from_slice(&fs::read(path)?)?)
    };
    let spin = spin
        .map(fs::read)
        .transpose()?
        .as_deref()
        .map(serde_json::from_slice)
        .transpose()?;
    let pack = match source.parse() {
        Ok(seed) => {
            let sample = match &forms {
                Some(graph) => graph.select(seed, spin, variant)?.winner,
                None if auto => draw::Source::Free(Playback::Static).cast(seed, variant, None)?,
                None => draw::select(seed, Playback::Static, variant)?.winner,
            };
            configured_pack(root, &sample.config)?
        }
        Err(_) => {
            anyhow::ensure!(variant.is_none(), "--variant requires a numeric seed");
            configured_pack(root, &fs::read(source)?)?
        }
    };
    let mut scene = Scene::from_formation(&pack.formation);
    if let Some(graph) = forms {
        scene.set_forms(graph)?;
    } else if auto {
        scene.set_forms(draw::Forms::cast(&pack.formation)?)?;
    } else {
        anyhow::ensure!(
            pack.formation.playback() == Playback::Static,
            "expected static formation"
        );
    }
    if spin.is_some() {
        scene.set_rotation(spin)?;
    }
    Ok((pack, scene))
}
