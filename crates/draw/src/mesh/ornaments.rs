use super::{GAUGE, LETTERS, Pen, RUNES, SEALS, VINES, polar, unit_square};
use atlas::Kind;
use bevy::math::{Vec2, Vec3};
use rig::{Disc, Pose};
use std::f32::consts::TAU;

impl Pen<'_> {
    // Local +Y points to the tip of the engraving.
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
        let up = Vec2::from_angle(angle);
        let points = unit_square().map(|p| {
            let offset = p * size * 0.5;
            d.point(center + up * offset.y - up.perp() * offset.x)
        });
        self.quad(points, s.uv, d.opacity * alpha, [5., s.px_range, 0., 0.]);
    }

    pub(super) fn cap(&mut self, disc: Disc, [l, r]: [Vec3; 2], weight: f32) {
        let s = &self.sprites["cap"];
        let up = r - l;
        let right = up.cross(disc.rotation * Vec3::Z);
        let points = unit_square().map(|p| (l + r) * 0.5 + (up * p.y + right * p.x) * 1.8);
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
                self.quad(points, s.uv, alpha, [5., s.px_range, 0., 0.]);
                cursor += advance(i) * em;
            }
        }
    }

    pub(super) fn inscription(&mut self, d: Disc) {
        let r = d.radius * 0.906;
        self.ribbon(
            d,
            LETTERS,
            12,
            -d.spin * 12. / TAU,
            |s| {
                let up = Vec2::from_angle(-s / r);
                (up * r, -up.perp(), 1.)
            },
            TAU * r,
        );
    }

    pub(super) fn bezel(&mut self, d: Disc, opening: f32) {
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
                let alpha = (arc.min(opening - arc) / 0.23).clamp(0., 1.);
                (up * r, -up.perp(), alpha)
            },
            length,
        );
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
                let growth = ((pose.extrude * 1.18 - l) / 0.18).clamp(0., 1.);
                self.quad(
                    [point(l, 1.), point(r, 1.), point(r, -1.), point(l, -1.)],
                    [tex(l), v, tex(r), y],
                    growth * [0.56, 0.86, 1.][layer],
                    [kind, s.px_range, 0., 0.],
                );
            }
        }
    }

    pub(super) fn satellite(&mut self, d: Disc, i: usize, pose: &Pose) {
        let r = d.radius;
        self.dial(d, [2., d.spin, pose.mask, GAUGE * 0.5 / r]);
        let tile = &self.sprites[if i % 2 == 0 { "hatch" } else { "chart" }];
        self.quad(
            unit_square().map(|p| d.point(p * r)),
            tile.uv,
            d.opacity * 0.48,
            [7., r * 12., d.spin, tile.uv[2] - tile.uv[0]],
        );
        self.star(
            Disc {
                opacity: d.opacity * if i == 2 { 0.28 } else { 0.62 },
                ..d
            },
            [5, 6, 12, 7, 8][i],
        );
        if i == 2 {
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
        let seal_size = if i == 2 { 0.52 } else { 0.86 };
        self.stamp(
            SEALS[i],
            d,
            Vec2::ZERO,
            d.spin,
            Vec2::splat(seal_size * r),
            1.,
        );
        self.flare(d.center, r * 0.17, d.opacity);
        let bearing = d.center.y.atan2(d.center.x);
        if i == 0 || i == 2 {
            let a = bearing + 1.05;
            self.stamp(
                "cipher",
                d,
                polar(a, 1.63 * r),
                a,
                Vec2::new(1.15, 0.74) * r,
                0.89,
            );
        }
        self.chain(d, i, bearing, pose.extrude);
    }

    fn chain(&mut self, d: Disc, i: usize, bearing: f32, extrude: f32) {
        // Start along the orbit tangent so the tail curls back inside the frame.
        let tangent = bearing - TAU * 0.25;
        let mut anchor = polar(tangent, d.radius);
        let mut radius = d.radius * 0.32;
        for j in 0..5 {
            let a = tangent - j as f32 * 0.43 + d.spin.sin() * 0.16;
            let center = anchor + polar(a, radius * 1.18);
            let opacity = d.opacity * (extrude * 5. - j as f32).clamp(0., 1.);
            let bead = Disc {
                center: d.point(center),
                radius,
                opacity,
                ..d
            };
            self.line(d.point(anchor), bead.center, opacity, 0.6);
            self.dial(bead, [2., d.spin, 0.8, 0.]);
            self.stamp(
                SEALS[(i + 5 + j) % SEALS.len()],
                bead,
                Vec2::ZERO,
                a,
                Vec2::splat(radius * 1.72),
                1.,
            );
            if j == 0 {
                for angle in [a + 1.21, a + 1.92] {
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
            anchor = center + polar(a - 0.45, radius);
            radius *= 0.69;
        }
    }
}
