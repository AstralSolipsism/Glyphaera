use crate::Bridge;
use draw::{Formation, Pack, Poster, Renderer};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[cfg(all(feature = "webgpu", feature = "webgl2"))]
compile_error!("Build webgpu and webgl2 separately");

#[wasm_bindgen]
pub struct Engine {
    bridge: Option<Bridge>,
    renderer: Renderer,
    release: String,
    formation: Formation,
    size: [u32; 2],
}

fn error(e: impl ToString) -> JsValue {
    JsValue::from_str(&e.to_string())
}

#[wasm_bindgen]
pub async fn load(
    canvas: HtmlCanvasElement,
    json: Vec<u8>,
    png: Vec<u8>,
    config: Option<Vec<u8>>,
) -> Result<Engine, JsValue> {
    let pack = match config {
        Some(bytes) => Pack::with_formation(&json, &png, &bytes),
        None => Pack::open(&json, &png),
    }
    .map_err(error)?;
    let formation = pack.formation.clone();
    let release = pack.release_id.clone();
    let size = [canvas.width(), canvas.height()];
    let target = wgpu::SurfaceTarget::Canvas(canvas);
    let renderer = Renderer::new(pack, Some(target), size)
        .await
        .map_err(error)?;
    Ok(Engine {
        bridge: None,
        renderer,
        release,
        formation,
        size,
    })
}

#[wasm_bindgen]
impl Engine {
    // Observe loss and completion on the device that actually draws the frame.
    #[cfg(feature = "webgpu")]
    #[wasm_bindgen(getter)]
    pub fn device(&self) -> JsValue {
        self.renderer.device.as_webgpu().unwrap().clone().into()
    }

    pub fn prepare(&mut self, message: &str, poster: &str) -> Result<Option<String>, JsValue> {
        let frame: Poster = serde_json::from_str(poster).map_err(error)?;
        let bridge =
            Bridge::prepare_with(message, &frame, &self.release, &self.formation).map_err(error)?;
        if let Err(reason) = self.renderer.present(bridge.scene.pose(), self.size) {
            return Ok(Some(bridge.failed(&reason.to_string())));
        }
        self.bridge = Some(bridge);
        Ok(None)
    }

    // JS waits for the GPU queue or gl.finish() without borrowing Engine
    // across the wait, so a timeout can still dispose of it.
    #[wasm_bindgen(js_name = firstFrame)]
    pub fn first_frame(&mut self) -> Result<String, JsValue> {
        self.bridge
            .as_mut()
            .map(Bridge::first_frame)
            .ok_or_else(|| error("expected Prepare"))
    }

    pub fn receive(&mut self, message: &str) -> bool {
        self.bridge.as_mut().is_some_and(|b| b.receive(message))
    }

    // Attribute measured frame intervals to the actual score, including redirects.
    pub fn beat(&self) -> Option<String> {
        Some(format!("{:?}", self.bridge.as_ref()?.scene.pose().beat))
    }

    pub fn tick(&mut self, delta: f64) -> Option<String> {
        let bridge = self.bridge.as_mut()?;
        bridge.advance(delta);
        self.renderer
            .present(bridge.scene.pose(), self.size)
            .err()
            .map(|e| bridge.failed(&e.to_string()))
    }
}
