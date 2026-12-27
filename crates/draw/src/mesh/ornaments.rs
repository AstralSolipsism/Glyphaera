use super::{
    GAUGE, INTAGLIO, LETTERS, LUNATION, Pen, RUNES, SEALS, VINES, WATCH, polar, unit_square,
};
use atlas::Kind;
use bevy::math::{Vec2, Vec3};
use rig::{Disc, Link, Pose};
use std::f32::consts::TAU;

// Local +Y points to the tip of the engraving.
fn stamp_points(d: Disc, center: Vec2, angle: f32, size: Vec2) -> [Vec3; 4] {
    let up = Vec2::from_angle(angle);
    unit_square().map(|p| {
        let offset = p * size * 0.5;
        d.point(center + up * offset.y - up.perp() * offset.x)
    })
}

fn concentric(parent: Disc, scale: f32, weight: f32) -> Disc {
    Disc {
        radius: parent.radius * scale,
        opacity: parent.opacity * weight,
        ..parent
    }
}

impl Pen<'_> {
    pub(super) fn stamp(
        &mut self,
        key: &str,
        d: Disc,
        center: Vec2,
        angle: f32,
        size: Vec2,
        alpha: f32,
    ) {
        let s = &self.sprites[key];
        let points = stamp_points(d, center, angle, size);
        self.quad(points, s.uv, d.opacity * alpha, [5., s.px_range, 0., 0.]);
    }

    pub(super) fn cap(&mut self, disc: Disc, [l, r]: [Vec3; 2], weight: f32) {
        let s = &self.sprites["cap"];
        let up = r - l;
        let right = up.cross(disc.rotation * Vec3::Z);
        let points = unit_square().map(|p| (l + r) * 0.5 + (up * p.y + right * p.x) * 2.8);
        self.quad(points, s.uv, weight, [5., s.px_range, 0., 0.]);
    }

    // Each path supplies position and unit tangent at an arc length. The same
    // em scale drives both axes of every glyph, even on the moving short arcs.
    fn ribbon<const N: usize>(
        &mut self,
        d: Disc,
        keys: [&str; N],
        repeats: usize,
        roll: f32,
        path: impl Fn(f32) -> (Vec2, Vec2, f32),
        length: f32,
    ) {
        let glyphs = keys.map(|key| &self.sprites[key]);
        let advance = |i: usize| {
            glyphs[i].glyph.as_ref().unwrap().advance
                + if i + 1 == N || (N == LETTERS.len() && i == 3) {
                    0.9
                } else {
                    0.18
                }
        };
        let period = length / repeats as f32;
        let em = period / (0..N).map(advance).sum::<f32>();
        let mut cursor = roll.rem_euclid(1.) * period;
        for _ in 0..repeats {
            for (i, s) in glyphs.iter().enumerate() {
                let g = s.glyph.as_ref().unwrap();
                let distance = (cursor + g.advance * em * 0.5).rem_euclid(length);
                let (origin, tangent, alpha) = path(distance);
                let up = tangent.perp();
                let center = origin + up * (g.baseline - 0.5) * em;
                let points = unit_square()
                    .map(|p| d.point(center + (up * p.y + tangent * p.x) * (em * 0.5)));
                self.quad(points, s.uv, d.opacity * alpha, [5., s.px_range, 0., 0.]);
                cursor += advance(i) * em;
            }
        }
    }

    pub(super) fn inscription<const N: usize>(&mut self, d: Disc, keys: [&str; N], repeats: usize) {
        let r = d.radius * 0.906;
        self.ribbon(
            d,
            keys,
            repeats,
            -d.spin * repeats as f32 / TAU,
            |s| {
                let up = Vec2::from_angle(-s / r);
                (up * r, -up.perp(), 1.)
            },
            TAU * r,
        );
    }

    fn lunation(&mut self, d: Disc, count: f32) {
        self.dial(d, [LUNATION, d.spin, count, 0.]);
    }

    // The cutout uses the same seal as a positive stamp, turned with its seat.
    fn intaglio(&mut self, d: Disc, key: &str) {
        let s = &self.sprites[key];
        let points = stamp_points(d, Vec2::ZERO, d.spin, Vec2::splat(2. * d.radius));
        self.quad(points, s.uv, d.opacity, [INTAGLIO, s.px_range, 0., 0.]);
    }

    // These ornaments and their tangent arcs stay in the bezel plane. Only
    // the outer ends extend as the shell opens. The two roots hug the rim.
    fn signet_pair(&mut self, bezel: Disc, pose: &Pose) {
        for (bearing, radius, key, azimuth, size, glyph) in [
            (1.3, 0.142, "oracle", 0.20, 0.176, "gate"),
            (3.98, 0.20, "lyre", 3.70, 0.12, "eclipse"),
        ] {
            let a = bearing + 0.09 * bezel.spin.sin();
            let rim = Disc {
                center: bezel.point(polar(a, bezel.radius + radius * 0.78)),
                radius,
                spin: -bezel.spin,
                opacity: self.globe,
                ..bezel
            };
            let b = azimuth + 0.12 * bezel.spin.cos();
            let outer = Disc {
                center: bezel.point(polar(b, 0.92 + 0.30 * pose.extrude)),
                radius: size,
                spin: b,
                ..rim
            };
            self.bridge(Link {
                start: rim,
                end: outer,
                bend: 0.48,
                weight: self.globe,
            });
            self.dial(outer, [2., outer.spin, pose.mask, GAUGE * 0.5 / size]);
            self.lunation(outer, 16.);
            self.inscription(concentric(outer, 0.82, 1.), RUNES, 5);
            self.intaglio(concentric(outer, 0.60, 1.), glyph);
            self.stamp(
                "cipher",
                outer,
                polar(b + 0.74, 1.55 * size),
                b + 0.74,
                Vec2::new(1.1, 0.7) * size,
                0.84,
            );
            self.dial(rim, [2., rim.spin, pose.mask, GAUGE * 0.5 / radius]);
            self.inscription(rim, RUNES, 7);
            let inset = Disc {
                center: rim.point(polar(a + 0.7, 0.19 * radius)),
                radius: 0.63 * radius,
                ..rim
            };
            self.dial(inset, [2., a, pose.mask, 0.]);
            self.star(inset, 8);
            self.stamp(key, inset, Vec2::ZERO, a, Vec2::splat(inset.radius), 1.);
            self.stamp(
                "cipher",
                rim,
                polar(a + 3.84, 0.56 * radius),
                a,
                Vec2::new(0.39, 0.31) * radius,
                0.85,
            );
        }
    }

    pub(super) fn bezel(&mut self, d: Disc, pose: &Pose) {
        let r = (0.285 + d.radius * 0.89) * 0.5 - 0.011;
        let length = TAU * r;
        self.ribbon(
            d,
            RUNES,
            10,
            d.spin * 2.,
            |s| {
                let angle = -s / r;
                let up = Vec2::from_angle(angle);
                let arc = ((angle - d.spin) * 3.).rem_euclid(TAU);
                let alpha = (arc.min(pose.arc - arc) / 0.23).clamp(0., 1.);
                (up * r, -up.perp(), alpha)
            },
            length,
        );
        if self.globe > 0. {
            self.signet_pair(d, pose);
        }
    }

    pub(super) fn knot(&mut self, d: Disc) {
        self.star(d, 8);
        let r = d.radius;
        for side in [0., TAU * 0.5] {
            let a = side + d.spin;
            let up = Vec2::from_angle(a);
            let tangent = -up.perp();
            let length = 0.85 * r;
            let origin = up * (0.61 * r) - tangent * (length * 0.5);
            self.line(
                d.point(origin),
                d.point(origin + tangent * length),
                0.78,
                0.6,
            );
            self.ribbon(
                d,
                RUNES,
                3,
                d.spin,
                |s| {
                    (
                        origin + tangent * s,
                        tangent,
                        (s.min(length - s) / (0.06 * r)).min(1.),
                    )
                },
                length,
            );
            self.stamp(
                "braid",
                d,
                up.perp() * (0.81 * r),
                a + TAU * 0.25,
                Vec2::new(0.39, 0.24) * r,
                0.9,
            );
        }
        if self.globe > 0. {
            let border = concentric(d, 1., self.globe);
            self.lunation(border, 32.);
            self.inscription(
                concentric(border, 1.165, 1.),
                ["quill", "S", "quill", "blackletter", "venus", "quill"],
                22,
            );
        }
    }

    // The three strips wind through the gaps at different depths. Grow
    // along the arc, keeping the UVs of already exposed thorns fixed.
    pub(super) fn vine(&mut self, pose: &Pose, layer: usize) {
        let s = &self.sprites[VINES[layer]];
        let kind = if s.kind == Kind::Sdf { 8. } else { 5. };
        let [u, v, x, y] = s.uv;
        let d = pose.rings[0];
        for (start, span, scale) in [(2.46, 1.12, 1.), (-0.58, 0.84, 0.84)] {
            let point = |t: f32, side: f32| {
                let phase = t * TAU + layer as f32 * 1.9;
                let a = start + t * span + d.spin * 0.32 + layer as f32 * 0.085;
                let r = 1.061 + scale * (0.085 * side + 0.045 * phase.sin());
                // Normal offsets project downwards as the furnace base tilts.
                let z = pose.extrude * 0.04 * (layer as f32 + phase.cos());
                d.point(polar(a, r * d.radius)) + d.rotation * Vec3::Z * z
            };
            for i in 0..40 {
                let l = i as f32 / 40.;
                let r = (i + 1) as f32 / 40.;
                let tex = |t| u + (x - u) * t;
                let growth =
                    ((pose.extrude * 1.18 - l) / 0.18).clamp(0., 1.) * (1. - 0.72 * self.globe);
                self.quad(
                    [point(l, 1.), point(r, 1.), point(r, -1.), point(l, -1.)],
                    [tex(l), v, tex(r), y],
                    growth * [0.56, 0.86, 1.][layer],
                    [kind, s.px_range, 0., 0.],
                );
            }
        }
    }

    fn tile(&mut self, d: Disc, key: &str) {
        let r = d.radius;
        let tile = &self.sprites[key];
        self.quad(
            unit_square().map(|p| d.point(p * r)),
            tile.uv,
            d.opacity * 0.48,
            [7., r * 12., d.spin, tile.uv[2] - tile.uv[0]],
        );
    }

    // The iris turns inside its parent. Leave the wide side of the
    // crescent for divisions and seat a small seal on the inner rim.
    fn iris(&mut self, d: Disc, mask: f32) -> Disc {
        let globe = self.globe;
        let r = d.radius;
        let axis = polar(d.spin, r);
        let inner = Disc {
            center: d.point(-axis * 0.21),
            radius: 0.62 * r,
            ..d
        };
        self.inscription(d, LETTERS, 6);
        if globe > 0. {
            self.inscription(concentric(d, 0.84, globe), RUNES, 10);
        }
        for n in -8..=8 {
            let a = d.spin + n as f32 * 0.14;
            let start = if n % 4 == 0 { 0.39 } else { 0.68 };
            self.line(
                d.point(polar(a, start * r)),
                d.point(polar(a, 0.84 * r)),
                d.opacity * (1. - globe * 0.72),
                0.75,
            );
        }
        self.dial(inner, [2., d.spin, mask, 0.]);
        self.tile(inner, "chart");
        self.star(inner, 6);
        if globe > 0. {
            self.lunation(concentric(inner, 1., globe), 16.);
        }
        let lock = Disc {
            center: inner.point(axis * 0.60),
            radius: 0.132 * r,
            ..d
        };
        self.dial(lock, [2., d.spin, mask, 0.]);
        self.stamp(
            "trident",
            lock,
            Vec2::ZERO,
            d.spin,
            Vec2::splat(1.7 * lock.radius),
            1.,
        );
        inner
    }

    pub(super) fn satellite(&mut self, d: Disc, i: usize, pose: &Pose) {
        let globe = self.globe;
        let r = d.radius;
        let face = if i == 2 { WATCH } else { 2. };
        self.dial(d, [face, d.spin, pose.mask, GAUGE * 0.5 / r]);
        let mut hub = d;
        match i {
            0 => self.star(d, 7),
            1 => hub = self.iris(d, pose.mask),
            2 => {
                self.tile(d, "hatch");
                self.star(
                    Disc {
                        opacity: d.opacity * 0.28,
                        ..d
                    },
                    12,
                );
                self.stamp("wheel", d, Vec2::ZERO, -d.spin, Vec2::splat(1.42 * r), 0.46);
                self.stamp(
                    "hand",
                    d,
                    polar(d.spin, 0.5 * r),
                    d.spin,
                    Vec2::new(0.28, 0.78) * r,
                    1.,
                );
                self.stamp(
                    "roman",
                    d,
                    Vec2::Y * (0.6 * r),
                    TAU * 0.25,
                    Vec2::new(0.47, 0.27) * r,
                    1.,
                );
            }
            3 => self.star(d, 5),
            _ => {
                self.inscription(d, RUNES, 10);
                for (k, key) in ["eclipse", "lyre", "gate"].into_iter().enumerate() {
                    let a = d.spin + k as f32 * TAU / 3.;
                    let petal = Disc {
                        // Leave a clear central field for the hourglass as the
                        // inner inscriptions roll into the three petals.
                        center: d.point(polar(a, (0.31 - 0.055 * globe) * r)),
                        radius: (0.54 + 0.03 * globe) * r,
                        ..d
                    };
                    self.dial(petal, [2., d.spin, 0., 0.]);
                    if globe > 0. {
                        self.inscription(concentric(petal, 1., globe * 0.72), RUNES, 7);
                        let seal = Disc {
                            center: d.point(polar(a, 0.63 * r)),
                            radius: 0.155 * r,
                            opacity: d.opacity * globe,
                            spin: a,
                            ..d
                        };
                        self.intaglio(seal, key);
                    }
                    self.flare(
                        d.point(polar(a, 0.65 * r)),
                        r * 0.12,
                        d.opacity * (1. - globe),
                    );
                }
            }
        }
        let seal_size = [0.86, 0.87, 0.52, 1.3, 0.56][i];
        self.stamp(
            SEALS[i],
            hub,
            Vec2::ZERO,
            d.spin,
            Vec2::splat(seal_size * hub.radius),
            1.,
        );
        self.flare(hub.center, hub.radius * 0.17, d.opacity);
        let bearing = d.center.y.atan2(d.center.x);
        if i == 0 || i == 2 {
            let a = bearing + if i == 0 { 1.73 } else { 1.05 };
            self.stamp(
                "cipher",
                d,
                polar(a, 1.63 * r),
                a,
                Vec2::new(1.15, 0.74) * r,
                0.89 - 0.52 * globe,
            );
        }
        self.chain(d, i, bearing, pose.extrude);
    }

    fn chain(&mut self, d: Disc, i: usize, bearing: f32, extrude: f32) {
        let mut a = bearing + [1.06, 0.38, -1.23, -0.6, 3.68][i] + d.spin.sin() * 0.14;
        let mut radius = (d.radius * 0.28).min(0.068);
        let count = [3, 4, 2, 1, 5][i];
        for j in 0..count {
            // Each bead rests on the same parent rim, even during a fold.
            let half = (radius / (d.radius + radius)).asin();
            a -= half;
            let center = polar(a, d.radius + radius);
            let opacity = d.opacity * (extrude * count as f32 - j as f32).clamp(0., 1.);
            let bead = Disc {
                center: d.point(center),
                radius,
                opacity,
                ..d
            };
            self.dial(bead, [2., d.spin, 0.8, 0.]);
            self.stamp(
                SEALS[(i + 5 + j) % SEALS.len()],
                bead,
                Vec2::ZERO,
                a,
                Vec2::splat(radius * 1.72),
                1.,
            );
            if j == 0 && (i == 0 || i == 2) {
                for angle in [a - 0.42, a + 0.42] {
                    let tip = d.point(center + polar(angle, radius * 1.64));
                    self.line(bead.point(polar(angle, radius)), tip, opacity, 1.);
                    self.dial(
                        Disc {
                            center: tip,
                            radius: radius * 0.32,
                            ..bead
                        },
                        [2., angle, 0.8, 0.],
                    );
                    self.flare(tip, radius * 0.58, opacity);
                }
            }
            a -= half;
            radius *= 0.69;
        }
    }
}
