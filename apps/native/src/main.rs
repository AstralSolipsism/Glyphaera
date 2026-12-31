use anyhow::{Context, Result};
use draw::{Phase, Playback, Renderer, Scene};
use std::{path::PathBuf, sync::Arc, time::Instant};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

struct Viewer {
    pack: Option<draw::Pack>,
    scene: Scene,
    screen: Option<(Arc<Window>, Renderer)>,
    last: Instant,
    cursor: usize,
    show: Option<draw::Show>,
    edit: Option<PathBuf>,
}

fn show_title(window: &Window, scene: &Scene, show: &draw::Show) {
    let current = scene.form_target().unwrap();
    let next = show.pending().unwrap_or("end");
    window.set_title(&format!(
        "Glyphaera · {current} → {next} · C charge / R release"
    ));
}

fn drive(
    show: &mut draw::Show,
    scene: &mut Scene,
    last: &mut Instant,
    window: &Window,
    event: Option<&str>,
) {
    let now = Instant::now();
    let delta = now - *last;
    *last = now;
    match show.tick(scene, delta, event) {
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
        let attrs = match self.scene.pose().formation.playback() {
            Playback::Static => attrs
                .with_title("Glyphaera")
                .with_inner_size(winit::dpi::PhysicalSize::<u32>::from(draw::POSTER_SIZE)),
            Playback::Lunar => attrs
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
        let pack = self.pack.take().expect("first resume");
        let renderer = pollster::block_on(Renderer::new(
            pack,
            Some(window.clone().into()),
            window.inner_size().into(),
        ))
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
                    && event.physical_key == PhysicalKey::Code(KeyCode::KeyE)
                    && !event.repeat
                {
                    let result = read_plan(path).and_then(|plan| self.scene.edit(&plan));
                    let title = match result {
                        Ok(()) => format!(
                            "Rebuilt {} · E reload",
                            self.scene.editor().unwrap().visits().join(", ")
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
                    let n = self.scene.form_names().count();
                    let step = match key {
                        KeyCode::ArrowRight => 1,
                        KeyCode::ArrowLeft => n - 1,
                        _ => 0,
                    };
                    self.cursor = (self.cursor + step) % n;
                    let name = self.scene.form_names().nth(self.cursor).unwrap().to_owned();
                    let title = if key == KeyCode::Enter {
                        let idle = !self.scene.is_animating();
                        match self.scene.select_form(&name) {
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
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Digit1) => self.scene.select(Phase::New),
                    PhysicalKey::Code(KeyCode::Digit2) => self.scene.select(Phase::Quarter),
                    PhysicalKey::Code(KeyCode::Digit3) => self.scene.select(Phase::Gibbous),
                    PhysicalKey::Code(KeyCode::Digit4) => self.scene.select(Phase::Full),
                    PhysicalKey::Code(key @ (KeyCode::ArrowLeft | KeyCode::ArrowRight))
                        if !event.repeat =>
                    {
                        let n = Phase::ALL.len();
                        let step = if key == KeyCode::ArrowRight { 1 } else { n - 1 };
                        let current = self.scene.pose().target as usize;
                        self.scene.select(Phase::ALL[(current + step) % n]);
                    }
                    PhysicalKey::Code(KeyCode::KeyD) if !event.repeat => {
                        renderer.toggle_assembly();
                        window.request_redraw();
                    }
                    PhysicalKey::Code(KeyCode::Escape) => event_loop.exit(),
                    _ => (),
                }
            }
            WindowEvent::Resized(_) => window.request_redraw(),
            WindowEvent::RedrawRequested => {
                if let Some(show) = &mut self.show {
                    drive(show, &mut self.scene, &mut self.last, window, None);
                } else {
                    let now = Instant::now();
                    self.scene.advance((now - self.last).as_secs_f64());
                    self.last = now;
                }
                let size = window.inner_size();
                if size.width > 0 && size.height > 0 {
                    renderer
                        .present(self.scene.pose(), size.into())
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

const SAMPLES: &str = "--samples FIRST COUNT [--planar WIDTH HEIGHT [--composition FILE] [--variant INDEX] | [--static] [--cast | --composition FILE | --intent FILE | --direct-v1 FILE | --explore COUNT] [--variant INDEX] [--diagnostics]]";

fn read_plan(path: &std::path::Path) -> Result<draw::Composition> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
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
        Some("--samples") => {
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
            let playback = if args.next_if(|arg| arg == "--static").is_some() {
                Playback::Static
            } else {
                Playback::Lunar
            };
            let composition;
            let mode = if args.next_if(|arg| arg == "--cast").is_some() {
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
            view(native::load(&root)?, scene, show, Some(path))
        }
        Some(mode @ ("--forms" | "--show")) => {
            let source = args.next().context("expected seed or formation file")?;
            let path = args.next().context("expected forms file or --auto")?;
            let show = if mode == "--show" {
                let file = args.next().context("expected show file")?;
                Some(serde_json::from_slice(&std::fs::read(file)?)?)
            } else {
                None
            };
            let spin = args.next_if(|arg| arg != "--variant").map(PathBuf::from);
            let variant = variant(&mut args)?;
            anyhow::ensure!(args.next().is_none(), "expected [SPIN] [--variant INDEX]");
            let (pack, scene) = native::forms_with_variant(
                &root,
                source.to_string_lossy(),
                path.as_ref(),
                spin.as_deref(),
                variant,
            )?;
            view(pack, scene, show, None)
        }
        None => {
            let pack = native::load(&root)?;
            let scene = Scene::from_formation(&pack.formation);
            view(pack, scene, None, None)
        }
        Some(_) => anyhow::bail!(
            "native [pack-directory] [--edit SEED PLAN [--auto SHOW] SPIN --variant INDEX | --show SEED|JSON FORMS|--auto SHOW [SPIN] [--variant INDEX] | --forms SEED|JSON FORMS|--auto [SPIN] [--variant INDEX] | --export | --export-planar FILE | --frames | --replay | --wireframes | {SAMPLES}]"
        ),
    }
}

fn view(
    pack: draw::Pack,
    scene: Scene,
    show: Option<draw::Show>,
    edit: Option<PathBuf>,
) -> Result<()> {
    let cursor = scene
        .form_names()
        .position(|name| Some(name) == scene.form_target())
        .unwrap_or_default();
    EventLoop::new()?.run_app(&mut Viewer {
        scene,
        cursor,
        show,
        edit,
        pack: Some(pack),
        screen: None,
        last: Instant::now(),
    })?;
    Ok(())
}
