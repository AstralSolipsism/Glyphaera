use crate::{Bridge, Camera, GAUGE};
use anyhow::{Result, ensure};
use atlas::{Kind, Sprite};
use bevy::math::{Vec2, Vec3, Vec4, Vec4Swizzles};
use rig::{Disc, Link, Pose};
use std::{collections::BTreeMap, f32::consts::TAU};

mod ornaments;

type Sprites = BTreeMap<String, Sprite>;
const LETTERS: [&str; 9] = ["L", "U", "N", "A", "A", "S", "T", "R", "A"];
const RUNES: [&str; 5] = ["quill", "blackletter", "venus", "L", "S"];
const LACE: [&str; 4] = ["arch", "scroll", "rosette", "guard"];
const CROWN: [&str; 4] = ["needle", "spire", "wing", "pendant"];
const VINES: [&str; 3] = ["cloud", "thorn", "wisp"];
const SEALS: [&str; 10] = [
    "latch",
    "iris",
    "chalice",
    "spireSeal",
    "hourglass",
    "oracle",
    "trident",
    "eclipse",
    "lyre",
    "gate",
];
const CRESTS: [&str; 4] = ["hound", "owl", "nest", "sphere"];
const FLARE: f32 = 6.;
const WATCH: f32 = 9.;

fn lace_sectors(span: f32) -> Option<u32> {
    [4, 6]
        .into_iter()
        .find(|&n| (span - TAU / n as f32).abs() <= 1e-6)
}

#[test]
fn lace_tiles_a_full_turn() {
    assert_eq!(lace_sectors(60_f32.to_radians() + f32::EPSILON), Some(6));
    assert_eq!(lace_sectors(90_f32.to_radians()), Some(4));
    assert_eq!(lace_sectors(56_f32.to_radians()), None);
    assert_eq!(lace_sectors(94_f32.to_radians()), None);
}

pub fn validate(sprites: &Sprites) -> Result<()> {
    for key in LETTERS.into_iter().chain(RUNES) {
        ensure!(
            sprites.get(key).is_some_and(
                |s| s.kind == Kind::Msdf && s.glyph.as_ref().is_some_and(|g| g.advance > 0.)
            ),
            "missing letter {key}"
        );
    }
    for key in LACE {
        ensure!(
            sprites
                .get(key)
                .filter(|s| s.kind == Kind::Msdf)
                .and_then(|s| s.slice.as_ref())
                .and_then(|s| lace_sectors(s.span))
                .is_some(),
            "missing or invalid slice {key}"
        );
    }
    for key in ["chart", "hatch"] {
        ensure!(
            sprites
                .get(key)
                .is_some_and(|s| s.kind == Kind::Alpha && s.repeat == Some([true; 2])),
            "missing tile {key}"
        );
    }
    for key in VINES {
        ensure!(
            sprites.get(key).is_some_and(|s| s.kind != Kind::Alpha),
            "missing vine {key}"
        );
    }
    for key in CRESTS
        .into_iter()
        .chain(CROWN)
        .chain(SEALS)
        .chain(["cipher", "cap", "corner", "wheel", "hand", "roman", "braid"])
    {
        ensure!(
            sprites.get(key).is_some_and(|s| s.kind == Kind::Msdf),
            "missing engraving {key}"
        );
    }
    Ok(())
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    clip: [f32; 4],
    uv: [f32; 2],
    ink: [f32; 4],
    params: [f32; 4],
}

pub struct Batch {
    vertices: Vec<Vertex>,
    sprites: Sprites,
}

impl Batch {
    pub fn new(sprites: Sprites) -> Self {
        Self {
            vertices: Vec::new(),
            sprites,
        }
    }

    pub fn build(&mut self, pose: &Pose, size: [u32; 2]) -> &[Vertex] {
        self.vertices.clear();
        let mut pen = Pen {
            camera: Camera::new(pose, size),
            silver: pose.silver,
            accent: pose.accent,
            size: Vec2::new(size[0] as f32, size[1] as f32),
            vertices: &mut self.vertices,
            sprites: &self.sprites,
        };
        pen.vine(pose, 0);
        for (i, d) in pose.rings.iter().copied().enumerate() {
            pen.dial(d, [1., d.spin, pose.arc, i as f32]);
            match i {
                0 => pen.spokes(d),
                1 => pen.inscription(d, LETTERS, 12),
                2 => {
                    for (key, weight) in LACE.into_iter().zip(pose.lace) {
                        if weight > 0. {
                            pen.lace(d, &self.sprites[key], weight);
                        }
                    }
                    pen.vine(pose, 1);
                }
                3 => pen.knot(d),
                4 => pen.star(d, 7),
                _ => pen.bezel(d, pose.arc),
            }
        }
        pen.vine(pose, 2);
        for link in pose.links() {
            pen.bridge(link);
        }
        for (i, &d) in pose.satellites.iter().enumerate() {
            pen.satellite(d, i, pose);
        }
        let core = pose.rings[5];
        pen.dial(
            Disc {
                radius: 0.285,
                ..core
            },
            [3., pose.moon, 0., 0.],
        );
        for (key, weight) in CRESTS.into_iter().zip(pose.crests) {
            if weight > 0. {
                let s = &self.sprites[key];
                let p = unit_square().map(|xy| core.point(xy * 0.246));
                pen.quad(p, s.uv, pose.moon, [4., s.px_range, weight, pose.noise]);
            }
        }
        &self.vertices
    }
}

struct Pen<'a> {
    camera: Camera,
    sprites: &'a Sprites,
    silver: Vec3,
    accent: Vec3,
    size: Vec2,
    vertices: &'a mut Vec<Vertex>,
}

fn unit_square() -> [Vec2; 4] {
    [
        Vec2::new(-1., 1.),
        Vec2::ONE,
        Vec2::new(1., -1.),
        Vec2::NEG_ONE,
    ]
}

fn polar(a: f32, r: f32) -> Vec2 {
    Vec2::from_angle(a) * r
}

#[test]
fn wide_stroke_reaches_zero_coverage_inside_quad() {
    let pose = rig::Rig::new(rig::Phase::Quarter).pose(0.);
    let mut vertices = Vec::new();
    let mut pen = Pen {
        camera: Camera::new(&pose, crate::POSTER_SIZE),
        silver: pose.silver,
        accent: pose.accent,
        size: Vec2::new(crate::POSTER_SIZE[0] as f32, crate::POSTER_SIZE[1] as f32),
        vertices: &mut vertices,
        sprites: &Sprites::new(),
    };
    pen.line(Vec3::ZERO, Vec3::X, 1., 2.4);
    let top = vertices[0];
    let bottom = vertices[5];
    let pixels = (top.clip[1] - bottom.clip[1]) * crate::POSTER_SIZE[1] as f32 * 0.5;
    assert!(top.uv[1] <= -1.7 && bottom.uv[1] >= 1.7);
    assert!((pixels - (bottom.uv[1] - top.uv[1])).abs() < 1e-5);
}

impl Pen<'_> {
    fn emit(&mut self, points: [Vec4; 4], [u, v, s, t]: [f32; 4], alpha: f32, params: [f32; 4]) {
        let uv = [[u, v], [s, v], [s, t], [u, t]];
        let ink = if params[0] == FLARE {
            self.accent
        } else {
            self.silver
        };
        for i in [0, 1, 2, 0, 2, 3] {
            self.vertices.push(Vertex {
                clip: points[i].to_array(),
                uv: uv[i],
                ink: ink.extend(alpha).to_array(),
                params,
            });
        }
    }

    fn quad(&mut self, points: [Vec3; 4], uv: [f32; 4], alpha: f32, params: [f32; 4]) {
        self.emit(points.map(|p| self.camera.clip(p)), uv, alpha, params);
    }

    fn dial(&mut self, d: Disc, params: [f32; 4]) {
        let extent = 1.06
            + if matches!(params[0], 2. | WATCH) {
                params[3]
            } else {
                0.
            };
        self.quad(
            unit_square().map(|xy| d.point(xy * d.radius * extent)),
            [-extent, extent, extent, -extent],
            d.opacity,
            params,
        );
    }

    fn flare(&mut self, p: Vec3, r: f32, alpha: f32) {
        self.quad(
            unit_square().map(|xy| p + xy.extend(0.) * r),
            [-1., 1., 1., -1.],
            alpha,
            [FLARE, 0., 0., 0.],
        );
    }

    fn line(&mut self, a: Vec3, b: Vec3, alpha: f32, width: f32) {
        let (a, b) = (self.camera.clip(a), self.camera.clip(b));
        let delta = (b.xy() / b.w - a.xy() / a.w) * self.size;
        // stroke() fades to zero half a pixel beyond each edge.
        let half = (0.5 * width + 0.5).max(1.5);
        let side = (delta.normalize_or_zero().perp() * (2. * half) / self.size)
            .extend(0.)
            .extend(0.);
        self.emit(
            [
                a + side * a.w,
                b + side * b.w,
                b - side * b.w,
                a - side * a.w,
            ],
            [0., -half, 1., half],
            alpha,
            [0., width, 0., 0.],
        );
    }

    fn bridge(&mut self, link: Link) {
        let weight = link.weight;
        if weight <= 0. {
            return;
        }
        let bridge = Bridge::arc(link.start, link.end, link.bend);
        let width = if link.bend > 0. { 2.4 } else { 1.35 };
        let mut pair = bridge.rails(0.);
        self.cap(link.start, pair, weight);
        for n in 1..=40 {
            let next = bridge.rails(n as f32 / 40.);
            self.line(pair[0], next[0], weight * 0.85, 0.85);
            self.line(pair[1], next[1], weight, width);
            pair = next;
        }
        self.cap(link.end, pair, weight);
    }

    fn spokes(&mut self, d: Disc) {
        for k in 0..24 {
            let a = d.spin + TAU * k as f32 / 24.;
            if k % 3 == 0 {
                let end = d.point(polar(a, 1.17 * d.radius));
                self.line(d.point(polar(a, 0.42 * d.radius)), end, 0.62, 0.6);
                let key = CROWN[(k / 3) % CROWN.len()];
                self.stamp(
                    key,
                    d,
                    polar(a, 1.08 * d.radius),
                    a,
                    Vec2::new(0.18, 0.23) * d.radius,
                    1.,
                );
                self.flare(d.point(polar(a, 1.08 * d.radius)), 0.072, 1.);
            } else {
                self.stamp(
                    "corner",
                    d,
                    polar(a, 1.025 * d.radius),
                    a + TAU / 8.,
                    Vec2::splat(0.075 * d.radius),
                    0.9,
                );
            }
        }
    }

    fn star(&mut self, d: Disc, n: usize) {
        for k in 0..n {
            let at = |i| d.point(polar(d.spin + TAU * i as f32 / n as f32, d.radius * 0.91));
            self.line(at(k), at(k + (n - 1) / 2), d.opacity * 0.82, 1.);
            self.flare(at(k), d.radius * 0.069, d.opacity);
        }
    }

    fn lace(&mut self, d: Disc, s: &Sprite, weight: f32) {
        let slice = s.slice.as_ref().unwrap();
        let [u, v, x, y] = s.uv;
        let sectors = lace_sectors(slice.span).unwrap();
        let span = TAU / sectors as f32;
        for k in 0..sectors {
            for j in 0..32 {
                let unit = |n| n as f32 / 32.;
                let a = |n| d.spin + span * (k as f32 + unit(n) - slice.axis);
                let tex = |n| u + (x - u) * if k % 2 == 0 { unit(n) } else { 1. - unit(n) };
                let at = |n, r| d.point(polar(a(n), d.radius * r));
                self.quad(
                    [at(j, 0.98), at(j + 1, 0.98), at(j + 1, 0.83), at(j, 0.83)],
                    [tex(j), v, tex(j + 1), y],
                    0.8 * weight,
                    [5., s.px_range, 0., 0.],
                );
            }
        }
    }
}
