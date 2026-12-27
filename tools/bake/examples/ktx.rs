//! Offline A/B only. Both renderers still consume the same linear RGBA8 contract.
use anyhow::{Context, Result, ensure};
use atlas::{Atlas, Manifest, digest};
use image::{ImageFormat, RgbaImage};
use std::{fs, io::Cursor, path::Path, process::Command, time::Instant};

fn main() -> Result<()> {
    let source = Path::new("target/glyphaera");
    let out = Path::new("target/ktx");
    fs::create_dir_all(out)?;
    let json = fs::read(source.join("atlas.json"))?;
    let png = fs::read(source.join("atlas.png"))?;
    let atlas = Atlas::open(&json, &png)?;
    let (w, h) = atlas.pixels.dimensions();
    // Raw input avoids PNG color management and alpha premultiplication.
    fs::write(out.join("source.rgba"), atlas.pixels.as_raw())?;
    let status = Command::new("ktx")
        .current_dir(out)
        .args([
            "create",
            "--raw",
            "--width",
            &w.to_string(),
            "--height",
            &h.to_string(),
            "--format",
            "R8G8B8A8_UNORM",
            "--encode",
            "uastc",
            "--uastc-quality",
            "3",
            "--zstd",
            "18",
            "--threads",
            "1",
            "source.rgba",
            "atlas.ktx2",
        ])
        .status()?;
    ensure!(status.success(), "ktx create failed");
    let mut manifest: Manifest = serde_json::from_slice(&json)?;
    let ktx = fs::read(out.join("atlas.ktx2"))?;
    let page = &mut manifest.pages[0];
    page.file = "atlas.ktx2".into();
    page.format = "KTX2/UASTC+Zstd".into();
    page.digest = digest(&ktx);
    fs::write(out.join("candidate.json"), manifest.seal()?)?;

    let start = Instant::now();
    let decoded = Command::new("ktx")
        .current_dir(out)
        .args([
            "extract",
            "--transcode",
            "rgba8",
            "--raw",
            "atlas.ktx2",
            "decoded.rgba",
        ])
        .status()?;
    ensure!(decoded.success(), "ktx extract failed");
    println!(
        "{} B → {} B, ktx extract including process and I/O {:?}",
        png.len(),
        ktx.len(),
        start.elapsed()
    );
    let pixels = RgbaImage::from_raw(w, h, fs::read(out.join("decoded.rgba"))?)
        .context("wrong RGBA size")?;
    // Rewrap decoded texels losslessly for the unmodified scene and shader.
    let mut preview = Vec::new();
    pixels.write_to(&mut Cursor::new(&mut preview), ImageFormat::Png)?;
    let page = &mut manifest.pages[0];
    page.file = "atlas.png".into();
    page.format = "RGBA8".into();
    page.digest = digest(&preview);
    fs::write(out.join("atlas.png"), preview)?;
    fs::write(out.join("atlas.json"), manifest.seal()?)?;
    Ok(())
}
