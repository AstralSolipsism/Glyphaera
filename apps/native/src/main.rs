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
        if let Some(target) = self.scene.form_target() {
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
                let now = Instant::now();
                self.scene.advance((now - self.last).as_secs_f64());
                self.last = now;
                let size = window.inner_size();
                if size.width > 0 && size.height > 0 {
                    renderer
                        .present(self.scene.pose(), size.into())
                        .expect("present");
                }
                if self.scene.is_animating() {
                    window.request_redraw();
                }
            }
            _ => (),
        }
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(args.next().unwrap_or_else(|| "target/glyphaera".into()));
    match args.next().as_deref().and_then(|arg| arg.to_str()) {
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
            let playback = match args.next().as_deref() {
                None => Playback::Lunar,
                Some(flag) if flag == "--static" => Playback::Static,
                _ => anyhow::bail!("expected --samples FIRST COUNT [--static]"),
            };
            anyhow::ensure!(
                count > 0 && args.next().is_none(),
                "expected --samples FIRST COUNT [--static]"
            );
            let last = first
                .checked_add(count - 1)
                .ok_or_else(|| anyhow::anyhow!("seed overflow"))?;
            pollster::block_on(native::samples_for(&root, first..=last, playback))
        }
        Some("--forms") => {
            let seed = args
                .next()
                .context("expected seed")?
                .to_string_lossy()
                .parse()?;
            let path = args.next().context("expected forms file")?;
            let spin = args.next().map(PathBuf::from);
            let (pack, scene) = native::forms(&root, seed, path.as_ref(), spin.as_deref())?;
            view(pack, scene)
        }
        None => {
            let pack = native::load(&root)?;
            let scene = Scene::from_formation(&pack.formation);
            view(pack, scene)
        }
        Some(_) => anyhow::bail!(
            "native [pack-directory] [--forms SEED FILE [SPIN] | --export | --frames | --replay | --wireframes | --samples FIRST COUNT [--static]]"
        ),
    }
}

fn view(pack: draw::Pack, scene: Scene) -> Result<()> {
    let cursor = scene
        .form_names()
        .position(|name| Some(name) == scene.form_target())
        .unwrap_or_default();
    EventLoop::new()?.run_app(&mut Viewer {
        scene,
        cursor,
        pack: Some(pack),
        screen: None,
        last: Instant::now(),
    })?;
    Ok(())
}
