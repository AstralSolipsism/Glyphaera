use anyhow::{Result, bail, ensure};
use atlas::{Atlas, Glyph, Kind, Manifest, Page, Slice, Sprite, digest};
use image::{ImageFormat, Rgba, RgbaImage};
use msdfgen::{Bitmap, Contour, EdgeHolder, FillRule, Framing, Gray, Point2, Rgb, Shape};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Cursor, path::Path};
use usvg::tiny_skia_path::{PathSegment, Point};

#[derive(Deserialize, Serialize)]
pub struct Recipe {
    seed: u64,
    side: u32,
    padding: u32,
    range: f32,
    pub masters: Vec<Master>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Master {
    id: String,
    family: String,
    size: u32,
    #[serde(default)]
    kind: Kind,
    repeat: Option<[bool; 2]>,
    advance: Option<f32>,
    slice: Option<Slice>,
}

fn outlines(group: &usvg::Group, shape: &mut Shape) -> Result<()> {
    for node in group.children() {
        match node {
            usvg::Node::Group(child) => outlines(child, shape)?,
            usvg::Node::Path(path) => {
                ensure!(
                    path.stroke().is_none() && path.fill().is_some(),
                    "outline strokes before baking"
                );
                let map = |mut p: Point| {
                    path.abs_transform().map_point(&mut p);
                    Point2::new(p.x as f64, p.y as f64)
                };
                let mut contour = Contour::default();
                let mut start = Point2::default();
                let mut from = start;
                for segment in path.data().segments() {
                    let color = msdfgen::EdgeColor::default();
                    let (edge, to) = match segment {
                        PathSegment::MoveTo(p) => {
                            start = map(p);
                            from = start;
                            continue;
                        }
                        PathSegment::LineTo(p) => {
                            (EdgeHolder::new_linear(from, map(p), color), map(p))
                        }
                        PathSegment::QuadTo(c, p) => (
                            EdgeHolder::new_quadratic(from, map(c), map(p), color),
                            map(p),
                        ),
                        PathSegment::CubicTo(c, d, p) => (
                            EdgeHolder::new_cubic(from, map(c), map(d), map(p), color),
                            map(p),
                        ),
                        PathSegment::Close => {
                            if from != start {
                                contour.add_edge(&EdgeHolder::new_linear(from, start, color));
                            }
                            shape.add_contour(&contour);
                            contour = Contour::default();
                            continue;
                        }
                    };
                    contour.add_edge(&edge);
                    from = to;
                }
            }
            _ => bail!("only filled paths are supported"),
        }
    }
    Ok(())
}

fn field(svg: &[u8], master: &Master, recipe: &Recipe) -> Result<(RgbaImage, [f32; 4])> {
    let size = master.size;
    let tree = usvg::Tree::from_data(svg, &Default::default())?;
    let mut shape = Shape::default();
    outlines(tree.root(), &mut shape)?;
    let b = shape.get_bound();
    ensure!(
        shape.validate() && b.right > b.left && b.top > b.bottom,
        "invalid outline"
    );
    shape.normalize();
    let scale = size as f64 / 100.;
    // A one-texel transition gives a coverage ramp for the engraving tiles.
    let range = if master.kind == Kind::Alpha {
        1.
    } else {
        recipe.range
    };
    let framing = Framing::new(range as f64 / scale, scale, 0.);
    let distance = |shape: &Shape| -> Bitmap<Gray<u8>> {
        let mut pixels = Bitmap::<Gray<f32>>::new(size, size);
        shape.generate_sdf(&mut pixels, framing, msdfgen::GeneratorConfig::default());
        shape.correct_sign(&mut pixels, framing, FillRule::Odd);
        pixels.convert()
    };
    let mut image = if master.kind == Kind::Msdf {
        shape.edge_coloring_simple(3.0, recipe.seed);
        let mut pixels = Bitmap::<Rgb<f32>>::new(size, size);
        let config = msdfgen::MsdfGeneratorConfig::default();
        shape.generate_msdf(&mut pixels, framing, config);
        shape.correct_sign(&mut pixels, framing, FillRule::Odd);
        shape.correct_msdf_error(&mut pixels, framing, config);
        let bytes: Bitmap<Rgb<u8>> = pixels.convert();
        RgbaImage::from_fn(size, size, |x, y| {
            let p = bytes.pixel(x, y);
            Rgba([p.r, p.g, p.b, 255])
        })
    } else {
        let bytes = distance(&shape);
        RgbaImage::from_fn(size, size, |x, y| {
            let v = bytes.pixel(x, y).v;
            if master.kind == Kind::Alpha {
                Rgba([0, 0, 0, v])
            } else {
                Rgba([v, 0, 0, 255])
            }
        })
    };
    // F6 keeps its entire engraving in RGB. Alpha selects only the authored
    // luminous paths, in exactly the same coordinates as the original ink.
    if master.family == "F6" {
        let Some(usvg::Node::Group(group)) = tree.node_by_id("luminous") else {
            bail!("missing luminous group in {}", master.id);
        };
        let mut mask = Shape::default();
        outlines(group, &mut mask)?;
        mask.normalize();
        let bytes = distance(&mask);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            pixel[3] = bytes.pixel(x, y).v;
        }
    }
    Ok((
        image,
        [b.left, b.bottom, b.right, b.top].map(|x| x as f32 / 100.),
    ))
}

pub fn bake(root: &Path, mut recipe: Recipe) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut ids = BTreeSet::new();
    ensure!(
        recipe.masters.iter().all(|m| ids.insert(&m.id)),
        "duplicate master"
    );
    recipe
        .masters
        .sort_by(|a, b| b.size.cmp(&a.size).then(a.id.cmp(&b.id)));
    let side = recipe.side;
    let mut pixels = RgbaImage::new(side, side);
    let mut page = Page {
        page_id: "silver".into(),
        file: "atlas.png".into(),
        width: side,
        height: side,
        format: "RGBA8".into(),
        sampling: "linear".into(),
        mip: "none".into(),
        digest: String::new(),
    };
    let mut sprites = Vec::new();
    let mut inputs = String::new();
    let (mut x, mut y, mut row) = (0, 0, 0);
    for m in &recipe.masters {
        let pad = recipe.padding;
        let n = m.size;
        let width = n + 2 * pad;
        if x + width > side {
            y += row;
            row = 0;
            x = 0;
        }
        ensure!(width <= side && y + width <= side, "page full at {}", m.id);
        let svg = std::fs::read(root.join(format!("{}.svg", m.id)))?;
        inputs.push_str(&digest(&svg));
        let (bitmap, bounds) = field(&svg, m, &recipe)?;
        let rect_px = [x + pad, y + pad, n, n];
        // Linear sampling at a repeating edge needs texels from the opposite edge.
        let [rx, ry] = m.repeat.unwrap_or_default();
        let region = |repeat| if repeat { 0..width } else { pad..pad + n };
        let sample = |v: u32| (i64::from(v) - i64::from(pad)).rem_euclid(i64::from(n)) as u32;
        for j in region(ry) {
            for i in region(rx) {
                pixels.put_pixel(x + i, y + j, *bitmap.get_pixel(sample(i), sample(j)));
            }
        }
        sprites.push(Sprite {
            id: m.id.clone(),
            family: m.family.clone(),
            page_id: page.page_id.clone(),
            kind: m.kind,
            channels: m.kind.channels().into(),
            rect_px,
            padding_px: pad,
            uv: page.uv(rect_px),
            pivot: [0.5, 0.5],
            px_range: if m.kind == Kind::Alpha {
                0.
            } else {
                recipe.range
            },
            plane: [0., 0., 1., 1.],
            glyph: m.advance.map(|advance| Glyph {
                advance,
                baseline: 0.82,
                bounds,
            }),
            slice: m.slice.clone(),
            repeat: m.repeat,
        });
        row = row.max(width);
        x += width;
    }
    let mut png = Vec::new();
    pixels.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
    page.digest = digest(&png);
    let json = Manifest {
        version: 1,
        atlas_id: String::new(),
        input_digest: digest(inputs.as_bytes()),
        recipe_digest: digest(&serde_json::to_vec(&recipe)?),
        tool: concat!("bake/", env!("CARGO_PKG_VERSION")).into(),
        seed: recipe.seed,
        pages: vec![page],
        sprites,
    }
    .seal()?;
    Atlas::open(&json, &png)?;
    Ok((json, png))
}
