use anyhow::{Context, Result};
use draw::{Phase, Planar, Playback, Renderer, Scene, Stage};
use std::{path::PathBuf, sync::Arc, time::Instant};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

enum Subject {
    Print(Planar, PathBuf),
    Space(Box<Scene>, Option<draw::Pack>),
}

impl Subject {
    fn mount(&mut self, path: &std::ffi::OsStr, spin: Option<PathBuf>) -> Result<()> {
        // A hand-authored initial form can make rotation possible. An automatic
        // cast starts at rest and must fit its travel to the selected rotation.
        let auto = path == "--auto";
        if !auto && path != "--none" {
            let graph = serde_json::from_slice(&std::fs::read(path)?)?;
            match self {
                Self::Print(p, _) => p.set_forms(graph)?,
                Self::Space(s, _) => s.set_forms(graph)?,
            }
        }
        if let Some(file) = spin {
            let rotation = Some(serde_json::from_slice(&std::fs::read(file)?)?);
            match self {
                Self::Print(p, _) => p.set_rotation(rotation)?,
                Self::Space(s, _) => s.set_rotation(rotation)?,
            }
        }
        if auto {
            match self {
                Self::Print(p, _) => p.set_cast()?,
                Self::Space(s, _) => s.set_cast()?,
            };
        }
        Ok(())
    }

    fn stage(&mut self) -> &mut dyn Stage {
        match self {
            Self::Print(p, _) => p,
            Self::Space(s, _) => s.as_mut(),
        }
    }

    fn form_target(&self) -> Option<&str> {
        match self {
            Self::Print(p, _) => p.form_target(),
            Self::Space(s, _) => s.form_target(),
        }
    }

    fn form_names(&self) -> Vec<&str> {
        match self {
            Self::Print(p, _) => p.form_names().collect(),
            Self::Space(s, _) => s.form_names().collect(),
        }
    }

    fn is_animating(&self) -> bool {
        match self {
            Self::Print(p, _) => p.is_animating(),
            Self::Space(s, _) => s.is_animating(),
        }
    }
}

struct Viewer {
    scene: Subject,
    screen: Option<(Arc<Window>, Renderer)>,
    last: Instant,
    cursor: usize,
    show: Option<draw::Show>,
    edit: Option<PathBuf>,
}

fn show_title(window: &Window, scene: &Subject, show: &draw::Show) {
    let current = scene.form_target().unwrap();
    let next = show.pending().unwrap_or("end");
    window.set_title(&format!(
        "Glyphaera · {current} → {next} · C charge / R release"
    ));
}

fn drive(
    show: &mut draw::Show,
    scene: &mut Subject,
    last: &mut Instant,
    window: &Window,
    event: Option<&str>,
) {
    let now = Instant::now();
    let delta = now - *last;
    *last = now;
    match show.tick(scene.stage(), delta, event) {
        Ok(true) => show_title(window, scene, show),
        Ok(false) => (),
        Err(error) => {
            eprintln!("{error:#}");
            window.set_title(&format!("Glyphaera · {error:#}"));
        }
    }
}

impl ApplicationHandler for Viewer {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        let attrs = Window::default_attributes();
        let attrs = match &self.scene {
            Subject::Print(print, _) => attrs
                .with_title("Glyphaera")
                .with_resizable(false)
                .with_inner_size(winit::dpi::PhysicalSize::<u32>::from(print.size())),
            Subject::Space(scene, _) if scene.pose().formation.playback() == Playback::Static => {
                attrs
                    .with_title("Glyphaera")
                    .with_inner_size(winit::dpi::PhysicalSize::<u32>::from(draw::POSTER_SIZE))
            }
            Subject::Space(..) => attrs
                .with_title("Glyphaera   ·   1 / 2 / 3 / 4")
                .with_inner_size(winit::dpi::LogicalSize::new(1120, 800)),
        };
        let window = Arc::new(event_loop.create_window(attrs).expect("window"));
        if self.edit.is_some() {
            window.set_title(if self.show.is_some() {
                "Glyphaera · E reload composition · C charge / R release"
            } else {
                "Glyphaera · E reload composition"
            });
        } else if let Some(show) = &self.show {
            show_title(&window, &self.scene, show);
        } else if let Some(target) = self.scene.form_target() {
            window.set_title(&format!("Glyphaera · {target} · ← → choose · Enter"));
        }
        let target = Some(window.clone().into());
        let renderer = match &mut self.scene {
            Subject::Space(_, pack) => pollster::block_on(Renderer::new(
                pack.take().unwrap(),
                target,
                window.inner_size().into(),
            )),
            Subject::Print(print, root) => {
                pollster::block_on(native::print_renderer(root, target, print.size()))
            }
        }
        .expect("GPU");
        self.last = Instant::now();
        self.screen = Some((window, renderer));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some((window, renderer)) = &mut self.screen else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let Some(path) = &self.edit
                    && let Subject::Space(scene, _) = &mut self.scene
                    && event.physical_key == PhysicalKey::Code(KeyCode::KeyE)
                    && !event.repeat
                {
                    let result = read_plan(path).and_then(|plan| scene.edit(&plan));
                    let title = match result {
                        Ok(()) => format!(
                            "Rebuilt {} · E reload",
                            scene.editor().unwrap().visits().join(", ")
                        ),
                        Err(error) => format!("Kept previous · {error:#}"),
                    };
                    eprintln!("{title}");
                    window.set_title(&title);
                    window.request_redraw();
                    return;
                }
                if let Some(show) = &mut self.show {
                    let input = match event.physical_key {
                        PhysicalKey::Code(KeyCode::KeyC) if !event.repeat => "charge",
                        PhysicalKey::Code(KeyCode::KeyR) if !event.repeat => "release",
                        PhysicalKey::Code(KeyCode::Escape) => return event_loop.exit(),
                        _ => return,
                    };
                    drive(show, &mut self.scene, &mut self.last, window, Some(input));
                    window.request_redraw();
                    return;
                }
                if let PhysicalKey::Code(
                    key @ (KeyCode::ArrowLeft | KeyCode::ArrowRight | KeyCode::Enter),
                ) = event.physical_key
                    && let Some(target) = self.scene.form_target()
                {
                    let names = self.scene.form_names();
                    let n = names.len();
                    let step = match key {
                        KeyCode::ArrowRight => 1,
                        KeyCode::ArrowLeft => n - 1,
                        _ => 0,
                    };
                    self.cursor = (self.cursor + step) % n;
                    let name = names[self.cursor].to_owned();
                    let title = if key == KeyCode::Enter {
                        let idle = !self.scene.is_animating();
                        match self.scene.stage().select_form(&name) {
                            Ok(()) => {
                                if idle {
                                    self.last = Instant::now();
                                }
                                window.request_redraw();
                                name
                            }
                            Err(error) => format!("{error:#}"),
                        }
                    } else {
                        format!("{target} · [{name}] · Enter")
                    };
                    window.set_title(&format!("Glyphaera · {title}"));
                    return;
                }
                if event.physical_key == PhysicalKey::Code(KeyCode::Escape) {
                    return event_loop.exit();
                }
                let Subject::Space(scene, _) = &mut self.scene else {
                    return;
                };
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Digit1) => scene.select(Phase::New),
                    PhysicalKey::Code(KeyCode::Digit2) => scene.select(Phase::Quarter),
                    PhysicalKey::Code(KeyCode::Digit3) => scene.select(Phase::Gibbous),
                    PhysicalKey::Code(KeyCode::Digit4) => scene.select(Phase::Full),
                    PhysicalKey::Code(key @ (KeyCode::ArrowLeft | KeyCode::ArrowRight))
                        if !event.repeat =>
                    {
                        let n = Phase::ALL.len();
                        let step = if key == KeyCode::ArrowRight { 1 } else { n - 1 };
                        let current = scene.pose().target as usize;
                        scene.select(Phase::ALL[(current + step) % n]);
                    }
                    PhysicalKey::Code(KeyCode::KeyD) if !event.repeat => {
                        renderer.toggle_assembly();
                        window.request_redraw();
                    }
                    _ => (),
                }
            }
            WindowEvent::Resized(_) => window.request_redraw(),
            WindowEvent::RedrawRequested => {
                if let Some(show) = &mut self.show {
                    drive(show, &mut self.scene, &mut self.last, window, None);
                } else {
                    let now = Instant::now();
                    self.scene.stage().advance((now - self.last).as_secs_f64());
                    self.last = now;
                }
                let size = window.inner_size();
                if size.width > 0 && size.height > 0 {
                    match &self.scene {
                        Subject::Space(scene, _) => renderer.present(scene.pose(), size.into()),
                        Subject::Print(print, _) => renderer.present_planar(print),
                    }
                    .expect("present");
                }
                if self.scene.is_animating() || self.show.as_ref().is_some_and(draw::Show::timed) {
                    window.request_redraw();
                }
            }
            _ => (),
        }
    }
}

fn variant(
    args: &mut std::iter::Peekable<impl Iterator<Item = std::ffi::OsString>>,
) -> Result<Option<usize>> {
    if args.next_if(|flag| flag == "--variant").is_some() {
        let value = args.next().context("expected --variant INDEX")?;
        return Ok(Some(value.to_string_lossy().parse()?));
    }
    Ok(None)
}

const SAMPLES: &str = "--samples FIRST COUNT [--spatial FILE [--variant INDEX] [--diagnostics] | --planar WIDTH HEIGHT [--composition FILE] [--variant INDEX] | [--static] [--cast | --composition FILE | --intent FILE | --direct-v1 FILE | --explore COUNT] [--variant INDEX] [--diagnostics]]";

fn read_plan(path: &std::path::Path) -> Result<draw::Composition> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

fn sample_args(
    root: PathBuf,
    mut args: std::iter::Peekable<impl Iterator<Item = std::ffi::OsString>>,
) -> Result<()> {
    let mut number = || -> Result<u64> {
        let value = args
            .next()
            .ok_or_else(|| anyhow::anyhow!("expected --samples FIRST COUNT"))?;
        Ok(value.to_string_lossy().parse()?)
    };
    let first = number()?;
    let count = number()?;
    anyhow::ensure!(count > 0, "expected {SAMPLES}");
    let last = first.checked_add(count - 1).context("seed overflow")?;
    if args.next_if(|arg| arg == "--planar").is_some() {
        let mut dimension = || -> Result<u32> {
            Ok(args
                .next()
                .context("expected --planar WIDTH HEIGHT")?
                .to_string_lossy()
                .parse()?)
        };
        let size = [dimension()?, dimension()?];
        let plan = if args.next_if(|arg| arg == "--composition").is_some() {
            let path = args.next().context("expected --composition FILE")?;
            Some(serde_json::from_slice(&std::fs::read(path)?)?)
        } else {
            None
        };
        let variant = variant(&mut args)?;
        anyhow::ensure!(args.next().is_none(), "expected {SAMPLES}");
        return pollster::block_on(native::planar_samples(
            &root,
            first..=last,
            size,
            variant,
            plan.as_ref(),
        ));
    }
    let spatial = args.next_if(|arg| arg == "--spatial").is_some();
    let playback = if spatial || args.next_if(|arg| arg == "--static").is_some() {
        Playback::Static
    } else {
        Playback::Lunar
    };
    let composition;
    let mode = if spatial {
        let path = args.next().context("expected --spatial FILE")?;
        native::Sampling::Spatial(serde_json::from_slice(&std::fs::read(path)?)?)
    } else if args.next_if(|arg| arg == "--cast").is_some() {
        native::Sampling::Cast
    } else if args.next_if(|arg| arg == "--composition").is_some() {
        let path = args.next().context("expected --composition FILE")?;
        composition = read_plan(path.as_ref())?;
        native::Sampling::Composition(&composition)
    } else if args.next_if(|arg| arg == "--intent").is_some() {
        let path = args.next().context("expected --intent FILE")?;
        native::Sampling::Intent(serde_json::from_slice(&std::fs::read(path)?)?)
    } else if args.next_if(|arg| arg == "--direct-v1").is_some() {
        let path = args.next().context("expected --direct-v1 FILE")?;
        native::Sampling::DirectV1(serde_json::from_slice(&std::fs::read(path)?)?)
    } else if args.next_if(|arg| arg == "--explore").is_some() {
        let count = args.next().context("expected --explore COUNT")?;
        native::Sampling::Explore(count.to_string_lossy().parse()?)
    } else {
        native::Sampling::Free
    };
    let variant = variant(&mut args)?;
    let diagnostics = args.next_if(|arg| arg == "--diagnostics").is_some();
    anyhow::ensure!(args.next().is_none(), "expected {SAMPLES}");
    pollster::block_on(native::export_samples(
        &root,
        first..=last,
        playback,
        variant,
        diagnostics,
        mode,
    ))
}

fn play(
    root: PathBuf,
    events: bool,
    mut args: std::iter::Peekable<impl Iterator<Item = std::ffi::OsString>>,
) -> Result<()> {
    let planar = args.next_if(|arg| arg == "--planar").is_some();
    let spatial = if !planar && args.next_if(|arg| arg == "--spatial").is_some() {
        let path = args.next().context("expected --spatial VIEW")?;
        Some(serde_json::from_slice::<draw::Spatial>(&std::fs::read(
            path,
        )?)?)
    } else {
        None
    };
    let source = args.next().context("expected seed or asset file")?;
    let path = args
        .next()
        .context("expected forms file, --auto or --none")?;
    anyhow::ensure!(!events || path != "--none", "show requires forms");
    let show = if events {
        let file = args.next().context("expected show file")?;
        Some(serde_json::from_slice(&std::fs::read(file)?)?)
    } else {
        None
    };
    let spin = args.next_if(|arg| arg != "--variant").map(PathBuf::from);
    let variant = variant(&mut args)?;
    anyhow::ensure!(args.next().is_none(), "expected [SPIN] [--variant INDEX]");
    if !planar && spatial.is_none() {
        let (pack, scene) = native::forms_with_variant(
            &root,
            source.to_string_lossy(),
            path.as_ref(),
            spin.as_deref(),
            variant,
        )?;
        return view(Subject::Space(Box::new(scene), Some(pack)), show, None);
    }
    anyhow::ensure!(
        variant.is_none(),
        "specify --variant when generating the asset"
    );
    let bytes = std::fs::read(source)?;
    let mut scene = if let Some(view) = spatial {
        let pack = native::configured_pack(&root, &bytes)?;
        let scene = view.scene(&pack.formation)?;
        Subject::Space(Box::new(scene), Some(pack))
    } else {
        Subject::Print(Planar::parse(&bytes)?, root)
    };
    scene.mount(&path, spin)?;
    view(scene, show, None)
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).peekable();
    let root = PathBuf::from(args.next().unwrap_or_else(|| "target/glyphaera".into()));
    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("--export-planar") => {
            let path = args.next().context("expected --export-planar FILE")?;
            anyhow::ensure!(args.next().is_none(), "expected --export-planar FILE");
            pollster::block_on(native::export_planar(&root, path.as_ref()))
        }
        Some("--export") => pollster::block_on(native::export(&root, false)),
        Some("--frames") => pollster::block_on(native::export(&root, true)),
        Some("--replay") => pollster::block_on(native::replay_pack(&root)),
        Some("--wireframes") => pollster::block_on(native::wireframes(&root)),
        Some("--samples") => sample_args(root, args),
        Some("--edit") => {
            let seed = args
                .next()
                .context("expected seed")?
                .to_string_lossy()
                .parse()?;
            let path = PathBuf::from(args.next().context("expected composition file")?);
            let show = if args.next_if(|arg| arg == "--auto").is_some() {
                let file = args.next().context("expected show file")?;
                Some(serde_json::from_slice(&std::fs::read(file)?)?)
            } else {
                None
            };
            let rotation = args.next().context("expected rotation file")?;
            let index = variant(&mut args)?.context("expected --variant INDEX")?;
            anyhow::ensure!(
                args.next().is_none(),
                "expected --edit SEED PLAN [--auto SHOW] SPIN --variant INDEX"
            );
            let mut scene = Scene::editable(seed, index, &read_plan(&path)?)?;
            if show.is_some() {
                scene.set_forms(draw::Forms::cast(&scene.pose().formation)?)?;
            }
            scene.set_rotation(Some(serde_json::from_slice(&std::fs::read(rotation)?)?))?;
            view(
                Subject::Space(Box::new(scene), Some(native::load(&root)?)),
                show,
                Some(path),
            )
        }
        Some(mode @ ("--forms" | "--show")) => play(root, mode == "--show", args),
        None => {
            let pack = native::load(&root)?;
            let scene = Scene::from_formation(&pack.formation);
            view(Subject::Space(Box::new(scene), Some(pack)), None, None)
        }
        Some(_) => anyhow::bail!(
            "native [pack-directory] [--edit SEED PLAN [--auto SHOW] SPIN --variant INDEX | --show SOURCE FORMS|--auto SHOW [SPIN] [--variant INDEX] | --forms SOURCE FORMS|--auto|--none [SPIN] [--variant INDEX] | --export | --export-planar FILE | --frames | --replay | --wireframes | {SAMPLES}]\nSOURCE = SEED|JSON | --planar PRINT | --spatial VIEW FORMATION"
        ),
    }
}

fn view(scene: Subject, show: Option<draw::Show>, edit: Option<PathBuf>) -> Result<()> {
    let cursor = scene
        .form_names()
        .into_iter()
        .position(|name| Some(name) == scene.form_target())
        .unwrap_or_default();
    EventLoop::new()?.run_app(&mut Viewer {
        scene,
        cursor,
        show,
        edit,
        screen: None,
        last: Instant::now(),
    })?;
    Ok(())
}
