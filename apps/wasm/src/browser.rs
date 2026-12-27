use crate::Bridge;
use draw::{Pack, Poster, Renderer};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[wasm_bindgen]
pub struct Engine {
    bridge: Option<Bridge>,
    renderer: Renderer,
    release: String,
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
) -> Result<Engine, JsValue> {
    let pack = Pack::open(&json, &png).map_err(error)?;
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
        size,
    })
}

#[wasm_bindgen]
impl Engine {
    // Capture the actual view after asynchronous device creation. Rendering
    // and the JS display swap then share one animation frame.
    pub fn prepare(&mut self, message: &str, poster: &str) -> Result<String, JsValue> {
        let frame: Poster = serde_json::from_str(poster).map_err(error)?;
        let mut bridge = Bridge::prepare(message, &frame, &self.release).map_err(error)?;
        if let Err(reason) = self.renderer.present(bridge.scene.pose(), self.size) {
            return Ok(bridge.failed(&reason.to_string()));
        }
        let reply = bridge.first_frame();
        self.bridge = Some(bridge);
        Ok(reply)
    }

    pub fn receive(&mut self, message: &str) -> bool {
        self.bridge.as_mut().is_some_and(|b| b.receive(message))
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
