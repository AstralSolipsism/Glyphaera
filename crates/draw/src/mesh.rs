use crate::{Bridge, Camera, GAUGE};
use anyhow::{Result, ensure};
use atlas::Sprite;
use bevy::math::{Vec2, Vec3, Vec4, Vec4Swizzles};
use rig::{Disc, Pose};
use std::{collections::BTreeMap, f32::consts::TAU};

type Sprites = BTreeMap<String, Sprite>;
const LETTERS: [&str; 9] = ["L", "U", "N", "A", "A", "S", "T", "R", "A"];
const CRESTS: [&str; 4] = ["hound", "owl", "nest", "sphere"];
const FLARE: f32 = 6.;

pub fn validate(sprites: &Sprites) -> Result<()> {
    for key in LETTERS {
        ensure!(
            sprites
                .get(key)
                .and_then(|s| s.glyph.as_ref())
                .is_some_and(|g| g.advance > 0.),
            "missing letter {key}"
        );
    }
    ensure!(
        sprites
            .get("arch")
            .and_then(|s| s.slice.as_ref())
            .is_some_and(|s| s.span > 0.),
        "missing arch"
    );
    for key in CRESTS {
        ensure!(sprites.contains_key(key), "missing crest {key}");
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
        };
        for (i, d) in pose.rings.iter().copied().enumerate() {
            pen.dial(d, [1., d.spin, pose.arc, i as f32]);
            match i {
                0 => pen.spokes(d),
                1 => pen.ribbon(d, &self.sprites),
                2 => pen.lace(d, &self.sprites["arch"]),
                3 | 4 => pen.star(d, if i == 3 { 8 } else { 7 }),
                _ => (),
            }
        }

        for (a, b, weight) in pose.connections() {
            pen.bridge(a, b, weight);
        }
        for (i, &d) in pose.satellites.iter().enumerate() {
            if d.opacity > 0. {
                pen.dial(d, [2., d.spin, pose.mask, GAUGE * 0.5 / d.radius]);
                pen.star(d, 5 + i);
                pen.flare(d.center, d.radius * 0.32, d.opacity);
            }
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
        let extent = 1.06 + if params[0] == 2. { params[3] } else { 0. };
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
        let side = (delta.normalize_or_zero().perp() * 3. / self.size)
            .extend(0.)
            .extend(0.);
        self.emit(
            [
                a + side * a.w,
                b + side * b.w,
                b - side * b.w,
                a - side * a.w,
            ],
            [0., -1.5, 1., 1.5],
            alpha,
            [0., width, 0., 0.],
        );
    }

    fn bridge(&mut self, a: Disc, b: Disc, weight: f32) {
        if weight <= 0. {
            return;
        }
        let bridge = Bridge::new(a, b);
        let mut pair = bridge.rails(0.);
        self.line(pair[0], pair[1], weight * 0.65, 0.65);
        for n in 1..=40 {
            let next = bridge.rails(n as f32 / 40.);
            for j in 0..2 {
                self.line(pair[j], next[j], weight, 1.25);
            }
            if n % 2 == 0 {
                self.line(next[0], next[1], weight * 0.65, 0.65);
            }
            pair = next;
        }
    }

    fn spokes(&mut self, d: Disc) {
        for k in 0..24 {
            let a = d.spin + TAU * k as f32 / 24.;
            let tip = if k % 6 == 0 {
                1.21
            } else if k % 3 == 0 {
                1.16
            } else {
                1.05
            };
            let end = d.point(polar(a, tip * d.radius));
            for sign in [-1., 1.] {
                self.line(
                    d.point(polar(a + sign * 0.018, 0.97 * d.radius)),
                    end,
                    0.84,
                    1.,
                );
            }
            if k % 3 == 0 {
                self.line(d.point(polar(a, 0.42 * d.radius)), end, 0.6, 0.8);
                self.flare(d.point(polar(a, 1.08 * d.radius)), 0.058, 1.);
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

    fn ribbon(&mut self, d: Disc, sprites: &Sprites) {
        let glyphs = LETTERS.map(|id| &sprites[id]);
        let advance = |i: usize| {
            glyphs[i].glyph.as_ref().unwrap().advance + if i == 3 || i == 8 { 0.95 } else { 0.18 }
        };
        let repeat = 12;
        let arc = TAU / repeat as f32;
        let em = arc
            / glyphs
                .iter()
                .enumerate()
                .map(|(i, _)| advance(i))
                .sum::<f32>();
        let r = d.radius * 0.922;
        for k in 0..repeat {
            let mut angle = d.spin + arc * k as f32;
            for (i, s) in glyphs.iter().enumerate() {
                let g = s.glyph.as_ref().unwrap();
                let up = Vec2::from_angle(angle - em * g.advance * 0.5);
                let right = -up.perp();
                let center = up * r * (1. + em * (g.baseline - 0.82));
                let quad = unit_square()
                    .map(|p| d.point(center + (up * p.y + right * p.x) * (r * em * 0.5)));
                self.quad(quad, s.uv, 1., [5., s.px_range, 0., 0.]);
                angle -= advance(i) * em;
            }
        }
    }

    fn lace(&mut self, d: Disc, s: &Sprite) {
        let slice = s.slice.as_ref().unwrap();
        let [u, v, x, y] = s.uv;
        let sectors = (TAU / slice.span).round() as i32;
        for k in 0..sectors {
            for j in 0..32 {
                let unit = |n| n as f32 / 32.;
                let a = |n| d.spin + slice.span * (k as f32 + unit(n) - slice.axis);
                let tex = |n| u + (x - u) * if k % 2 == 0 { unit(n) } else { 1. - unit(n) };
                let at = |n, r| d.point(polar(a(n), d.radius * r));
                self.quad(
                    [at(j, 0.98), at(j + 1, 0.98), at(j + 1, 0.83), at(j, 0.83)],
                    [tex(j), v, tex(j + 1), y],
                    0.76,
                    [5., s.px_range, 0., 0.],
                );
            }
        }
    }
}
