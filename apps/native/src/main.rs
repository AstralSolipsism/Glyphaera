use anyhow::Result;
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
                if self.scene.pose().formation.playback() == Playback::Lunar {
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
        Some(_) => anyhow::bail!(
            "native [pack-directory] [--export | --frames | --replay | --wireframes | --samples FIRST COUNT [--static]]"
        ),
        None => {
            let pack = native::load(&root)?;
            EventLoop::new()?.run_app(&mut Viewer {
                scene: Scene::from_formation(&pack.formation),
                pack: Some(pack),
                screen: None,
                last: Instant::now(),
            })?;
            Ok(())
        }
    }
}
