use anyhow::{Result, ensure};
use image::{ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub version: u32,
    pub atlas_id: String,
    pub input_digest: String,
    pub recipe_digest: String,
    pub tool: String,
    pub seed: u64,
    pub pages: Vec<Page>,
    pub sprites: Vec<Sprite>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub page_id: String,
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub sampling: String,
    pub mip: String,
    pub digest: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    #[serde(rename = "MSDF")]
    Msdf,
    #[serde(rename = "SDF")]
    Sdf,
    Alpha,
}

impl Kind {
    pub fn channels(self) -> &'static str {
        match self {
            Self::Msdf => "RGB",
            Self::Sdf => "R",
            Self::Alpha => "A",
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sprite {
    pub id: String,
    pub family: String,
    pub page_id: String,
    pub kind: Kind,
    pub channels: String,
    pub rect_px: [u32; 4],
    pub padding_px: u32,
    pub uv: [f32; 4],
    pub pivot: [f32; 2],
    pub px_range: f32,
    pub plane: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glyph: Option<Glyph>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slice: Option<Slice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat: Option<[bool; 2]>,
}

#[derive(Serialize, Deserialize)]
pub struct Glyph {
    pub advance: f32,
    pub baseline: f32,
    pub bounds: [f32; 4],
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Slice {
    pub span: f32,
    pub axis: f32,
}

impl Manifest {
    pub fn seal(&mut self) -> Result<Vec<u8>> {
        self.atlas_id.clear();
        self.atlas_id = digest(&serde_json::to_vec(self)?);
        Ok(serde_json::to_vec_pretty(self)?)
    }
}

impl Page {
    pub fn uv(&self, [x, y, w, h]: [u32; 4]) -> [f32; 4] {
        let (width, height) = (self.width as f32, self.height as f32);
        [
            x as f32 / width,
            y as f32 / height,
            (x + w) as f32 / width,
            (y + h) as f32 / height,
        ]
    }
}

/// Publish only after the entire linear page and its sampling metadata validate.
pub struct Atlas {
    pub id: String,
    pub sprites: BTreeMap<String, Sprite>,
    pub pixels: RgbaImage,
}

impl Atlas {
    pub fn open(json: &[u8], png: &[u8]) -> Result<Self> {
        let mut m: Manifest = serde_json::from_slice(json)?;
        ensure!(m.version == 1 && m.pages.len() == 1, "unsupported atlas");
        let id = std::mem::take(&mut m.atlas_id);
        ensure!(
            id == digest(&serde_json::to_vec(&m)?),
            "atlas identity mismatch"
        );
        let page = &m.pages[0];
        ensure!(
            page.file == "atlas.png" && page.digest == digest(png),
            "mixed atlas page"
        );
        ensure!(
            page.format == "RGBA8" && page.sampling == "linear" && page.mip == "none",
            "unsupported page encoding"
        );
        let mut sprites = BTreeMap::new();
        for s in m.sprites {
            let [x, y, w, h] = s.rect_px;
            let pad = s.padding_px;
            let fits = |p: u32, size: u32, limit: u32| {
                p >= pad
                    && size > 0
                    && u64::from(p) + u64::from(size) + u64::from(pad) <= u64::from(limit)
            };
            ensure!(
                s.page_id == page.page_id
                    && fits(x, w, page.width)
                    && fits(y, h, page.height)
                    && s.uv == page.uv(s.rect_px),
                "invalid region for {}",
                s.id
            );
            ensure!(
                s.channels == s.kind.channels() && (s.kind == Kind::Alpha || s.px_range > 0.),
                "invalid sampling for {}",
                s.id
            );
            ensure!(
                !s.id.is_empty() && sprites.insert(s.id.clone(), s).is_none(),
                "invalid or duplicate sprite"
            );
        }
        let image::DynamicImage::ImageRgba8(pixels) =
            image::load_from_memory_with_format(png, ImageFormat::Png)?
        else {
            anyhow::bail!("page is not RGBA8");
        };
        ensure!(
            pixels.dimensions() == (page.width, page.height),
            "wrong page dimensions"
        );
        Ok(Self {
            id,
            sprites,
            pixels,
        })
    }
}
