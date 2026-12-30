use super::{
    GAUGE, INTAGLIO, LETTERS, LUNATION, Pen, RUNES, SEALS, VINES, WATCH, polar, unit_square,
};
use atlas::Kind;
use bevy::math::{Vec2, Vec3};
use rig::{Chain, Disc, Link, Pose};
use std::f32::consts::TAU;

fn distance_kind(kind: Kind) -> f32 {
    if kind == Kind::Sdf { 8. } else { 5. }
}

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

fn inset(parent: Disc, angle: f32, distance: f32, scale: f32) -> Disc {
    Disc {
        center: parent.point(polar(angle, parent.radius * distance)),
        ..concentric(parent, scale, 1.)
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
        self.quad(
            points,
            s.uv,
            d.opacity * alpha,
            [distance_kind(s.kind), s.px_range, 0., 0.],
        );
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
    pub(super) fn ribbon<const N: usize>(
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

    // Follow the wide side of an eccentric crescent. The short lines
    // have fewer repeats so the pen keeps its scale toward the centre.
    fn verse(&mut self, d: Disc, axis: f32, span: f32, repeats: usize) {
        let length = d.radius * span;
        self.ribbon(
            d,
            ["quill", "blackletter", "quill", "venus", "S", "quill"],
            repeats,
            0.,
            |s| {
                let up = Vec2::from_angle(axis + span * 0.5 - s / d.radius);
                (up * d.radius, -up.perp(), 1.)
            },
            length,
        );
    }

    fn lunation(&mut self, d: Disc, count: f32) {
        self.dial(d, [LUNATION, d.spin, count, 0.]);
    }

    // The cutout uses the same seal as a positive stamp, turned with its seat.
    pub(super) fn intaglio(&mut self, d: Disc, key: &str) {
        let s = &self.sprites[key];
        let points = stamp_points(d, Vec2::ZERO, d.spin, Vec2::splat(2. * d.radius));
        self.quad(points, s.uv, d.opacity, [INTAGLIO, s.px_range, 0., 0.]);
    }

    fn orbits(&mut self, pose: &Pose) {
        for ((track, pivot), key) in pose.orbits().zip(["wing", "chalice"]) {
            let a = track.spin;
            for (scale, span, count) in [(1., 3.10, 10), (0.91, 2.48, 10), (0.72, 1.83, 6)] {
                let line = concentric(track, scale, 1.);
                self.dial(line, [2., a, 0., 0.]);
                self.verse(concentric(line, 0.902, 1.), a, span, count);
            }
            self.dial(pivot, [2., a, pose.mask, GAUGE * 0.5 / pivot.radius]);
            self.inscription(concentric(pivot, 0.88, 1.), RUNES, 4);
            self.lunation(concentric(pivot, 0.66, 1.), 16.);
            self.stamp(key, pivot, Vec2::ZERO, a, Vec2::splat(pivot.radius), 1.);
            self.corona(pivot, self.sweep);
        }
    }

    fn signet_pair(&mut self, pose: &Pose) {
        // Swing the lower inscription alongside the eclipse on its low pass.
        let lower = 0.74 + 1.55 * pose.sweep + 0.92 * pose.layout.y;
        let upper = 0.74 - 0.62 * pose.layout.w;
        let stamps = [("oracle", "gate", upper), ("lyre", "eclipse", lower)];
        for ((a, rim, outer), (key, glyph, offset)) in pose.signets().zip(stamps) {
            let b = outer.spin;
            let size = outer.radius;
            self.bridge(
                Link {
                    start: rim,
                    end: outer,
                    bend: 0.48,
                    weight: rim.opacity,
                },
                false,
            );
            self.dial(outer, [2., outer.spin, pose.mask, GAUGE * 0.5 / size]);
            self.lunation(outer, 16.);
            self.inscription(concentric(outer, 0.82, 1.), RUNES, 5);
            self.intaglio(concentric(outer, 0.60, 1.), glyph);
            self.corona(outer, self.sweep);
            self.stamp(
                "cipher",
                outer,
                polar(b + offset, 1.55 * size),
                b + offset,
                Vec2::new(1.1, 0.7) * size,
                0.84,
            );
            self.dial(rim, [2., rim.spin, pose.mask, GAUGE * 0.5 / rim.radius]);
            self.inscription(rim, RUNES, 9);
            let axis = a + 1.28;
            let field = inset(rim, axis, 0.30, 0.55);
            self.dial(field, [2., a, pose.mask, 0.]);
            self.star(field, 8);
            self.stamp(key, field, Vec2::ZERO, a, Vec2::splat(field.radius), 1.);
            for (r, span, n) in [(0.78, 3.9, 4), (0.65, 2.98, 3), (0.51, 2.16, 2)] {
                self.verse(concentric(rim, r, 0.92), axis + TAU * 0.5, span, n);
            }
            let lock = inset(rim, axis + 1.85, 0.74, 0.24);
            self.dial(lock, [2., axis, pose.mask, 0.]);
            self.intaglio(concentric(lock, 0.72, 1.), "trident");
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
        self.orbits(pose);
        self.signet_pair(pose);
    }

    pub(super) fn knot(&mut self, d: Disc, pose: &Pose) {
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
        let flock = pose.crests[2];
        // Both groups ride the existing inclined calendar, including the
        // calendar's rotation and its crossings with the foreground seals.
        let track = Disc {
            // Give the calendar a steady gear ratio, independent of the
            // current blend. Redirecting cannot wind it back through time.
            spin: d.spin - 0.152 * pose.seconds + 1.18,
            ..d
        };
        self.dial(track, [LUNATION, track.spin, 32., flock]);
        if flock > 0. {
            self.swifts(track, pose.seconds, flock);
        }
        self.inscription(
            concentric(d, 1.165, 1.),
            ["quill", "S", "quill", "blackletter", "venus", "quill"],
            22,
        );
    }

    // Two opposed groups of lunar detents carry the swifts. The bird is
    // sampled from the original luminous mask of the central nest.
    fn swifts(&mut self, d: Disc, seconds: f32, weight: f32) {
        let sprite = &self.sprites["nest"];
        let [u, v, x, y] = sprite.uv;
        let uv = |a: f32, b: f32| {
            [
                u + (x - u) * a,
                v + (y - v) * 0.11,
                u + (x - u) * b,
                v + (y - v) * 0.275,
            ]
        };
        let normal = d.rotation * Vec3::Z;
        for (i, slot) in [18., 21., 24., 2., 8.].into_iter().enumerate() {
            let k = i as f32;
            let radial = Vec2::from_angle(d.spin + TAU * slot / 32.);
            let forward = d.rotation * (-radial.perp()).extend(0.);
            let across = d.rotation * radial.extend(0.);
            let seat = d.point(radial * (0.945 * d.radius));
            let light = (0.5 + 0.5 * (seconds * 1.48 + k * TAU / 5.).cos()).powi(3);
            let scale = 0.118 * weight * (1. + 0.14 * (k * 2.4).cos());
            let rise = 0.29 + 0.24 * (seconds * 2.64 + k * 1.5).sin();
            for side in [-1., 1.] {
                let tip = (across * side * rise.cos() + normal * rise.sin()) * scale;
                let body = forward * (0.55 * scale);
                self.quad(
                    [
                        seat + body,
                        seat + body + tip,
                        seat - body + tip,
                        seat - body,
                    ],
                    uv(0.5, 0.5 + side * 0.15),
                    weight,
                    [18., sprite.px_range, light, 0.],
                );
            }
        }
    }

    // The three strips wind through the gaps at different depths. Grow
    // along the arc, keeping the UVs of already exposed thorns fixed.
    pub(super) fn vine(&mut self, pose: &Pose, layer: usize) {
        self.bias = self.planes[self.base].bias;
        let s = &self.sprites[VINES[layer]];
        let kind = distance_kind(s.kind);
        let [u, v, x, y] = s.uv;
        let d = pose.rings[0];
        let wing = pose.crests[1];
        let level = layer as f32;
        for (start, span, scale, hand) in [(2.46, 1.12, 1., -1.), (-0.58, 0.84, 0.84, 1.)] {
            let point = |t: f32, side: f32| {
                let phase = t * TAU + layer as f32 * 1.9;
                let a = start + t * span + d.spin * 0.32 + layer as f32 * 0.085;
                let r = 1.061 + scale * (0.085 * side + 0.045 * phase.sin());
                // Normal offsets project downwards as the furnace base tilts.
                let z = pose.extrude * 0.04 * (layer as f32 + phase.cos());
                let vine = d.point(polar(a, r * d.radius)) + d.rotation * Vec3::Z * z;
                if wing == 0. {
                    return vine;
                }
                // Re-seat these very same three embossed ribbons on the bezel.
                // The vane tips turn behind the outlying seals as they open.
                let bezel = pose.core();
                let shoulder = 0.28 - 0.43 * level;
                let root =
                    bezel.point(Vec2::from_angle(shoulder) * Vec2::new(hand, 1.) * bezel.radius);
                let lift = (1.76 * pose.seconds - 0.5 * level - 1.2 * t).sin();
                let tip = Vec3::new(
                    hand * (1.35 + level * 0.022),
                    0.89 - 0.46 * level + 0.065 * lift,
                    0.02 - 0.14 * level,
                );
                let arc = t * (1. - t);
                let center = root.lerp(tip, t)
                    + Vec3::new(hand * 0.5, -0.92 + 0.23 * level, 0.52 + 0.21 * lift) * arc;
                let vane = Vec3::new(-hand * (0.27 - 0.12 * level), 1., 0.36 * lift);
                let width = 0.092 * (0.36 + 2.2 * t) * (1. - t * t);
                vine.lerp(center + vane * (side * width), wing)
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
                    growth * (1. - (1. - wing) * [0.44, 0.14, 0.][layer]),
                    if wing > 0. {
                        let phase = pose.seconds * 1.76 - 1.2 - 0.47 * level - 3. * (l + r) * 0.5;
                        [
                            17.,
                            if kind == 8. { -s.px_range } else { s.px_range },
                            phase,
                            wing,
                        ]
                    } else {
                        [kind, s.px_range, 0., 0.]
                    },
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

    // Leave the wide side of the eccentric iris for divisions.
    fn iris(&mut self, d: Disc, pose: &Pose) {
        let mask = pose.mask;
        let r = d.radius;
        let full = pose.layout.w.clamp(0., 1.);
        let nested = (pose.layout.y + pose.layout.z).clamp(0., 1.);
        let inner = pose.iris.unwrap();
        if nested > 0. {
            let d = concentric(d, 1., nested);
            self.inscription(concentric(d, 0.84, 1.), RUNES, 12);
            self.verse(concentric(d, 0.66, 1.), d.spin, 2.7, 3);
            self.verse(concentric(d, 0.55, 0.90), d.spin, 1.72, 2);
            for n in -8..=8 {
                let a = d.spin + n as f32 * 0.14;
                let start = if n % 4 == 0 { 0.39 } else { 0.68 };
                self.line(
                    d.point(polar(a, start * r)),
                    d.point(polar(a, 0.84 * r)),
                    d.opacity * 0.28,
                    0.75,
                );
            }
        }
        self.dial(inner, [2., d.spin, mask, 0.]);
        self.tile(inner, "chart");
        self.star(concentric(inner, 1. + 0.6 * full, 1.), 6);
        if nested > 0. {
            self.lunation(concentric(inner, 1., nested), 16.);
            self.inscription(concentric(inner, 0.84, 0.96 * nested), RUNES, 7);
        }
        let core = inset(inner, d.spin + 1.58, 0.045, 0.62);
        self.dial(core, [2., d.spin, mask, 0.]);
        self.inscription(core, RUNES, 4);
        for (a, key) in [(d.spin + 2.35, "eclipse"), (d.spin - 1.24, "lyre")] {
            let moon = inset(core, a, 0.97 + 1.8 * full, 0.32 + 0.17 * full);
            self.dial(moon, [2., a, mask, 0.]);
            self.intaglio(concentric(moon, 0.69, 1.), key);
        }
        self.stamp(
            SEALS[1],
            inner,
            Vec2::ZERO,
            TAU * 0.25,
            Vec2::splat(0.91 * inner.radius),
            1.,
        );
        self.corona(inner, self.sweep);
    }

    // Each strip keeps its glyph order and its terminal seal as the local
    // half-rim unfurls onto a wing, a meridian or a furnace ring.
    pub(super) fn bands(&mut self, pose: &Pose) {
        for (i, (mut d, span)) in pose.bands().enumerate() {
            let eye = i < 2;
            let axis = d.spin;
            let start = axis + span * 0.5;
            let r = d.radius;
            d.opacity *=
                1. - pose.crests[0] * (0.48 + 0.32 * (pose.seconds * 1.6 + i as f32).sin());
            let path = |s: f32| {
                let up = Vec2::from_angle(start - s / r);
                (up * r, -up.perp(), 1.)
            };
            if eye {
                self.ribbon(d, LETTERS, 3, 0., path, span * r);
            } else {
                self.ribbon(d, RUNES, 4, 0., path, span * r);
            }
            for offset in [-0.032, 0.032] {
                let point = |k: i32| d.point(polar(start - span * k as f32 / 36., r + offset));
                for k in 0..36 {
                    self.line(point(k), point(k + 1), d.opacity, 0.95);
                }
            }
            let key = ["trident", "lyre", "eclipse", "gate"][i];
            let lock = Disc {
                radius: 0.049,
                center: d.point(polar(start, r)),
                ..d
            };
            self.dial(lock, [2., axis, pose.mask, 0.]);
            self.intaglio(concentric(lock, 0.72, 1.), key);
        }
    }

    // Split the original engraving at the waist. The two UV windows
    // reconstruct the entire seal when their seats coincide.
    fn hourglass(&mut self, glass: Disc, pose: &Pose) {
        let split = pose.split;
        let sprite = &self.sprites[SEALS[4]];
        let [u, v, x, y] = sprite.uv;
        let mid = (v + y) * 0.5;
        for (d, side, uv) in [
            (glass, -1., [u, mid, x, y]),
            (pose.bowl.unwrap(), 1., [u, v, x, mid]),
        ] {
            let seat = concentric(d, 1., if side > 0. { split } else { 1. });
            if seat.opacity > 0. {
                self.dial(seat, [2., d.spin, pose.mask, GAUGE * 0.5 / d.radius]);
                self.verse(concentric(seat, 0.74, 1.), d.spin, 3.36, 5);
                self.corona(seat, self.sweep);
            }
            let size = d.radius * (0.84 + 0.42 * split);
            let center = Vec2::Y * (side * size * 0.25 * (1. - split));
            let points = stamp_points(d, center, TAU * 0.25, Vec2::new(size, size * 0.5));
            self.quad(points, uv, d.opacity, [5., sprite.px_range, 0., 0.]);
            let lip = |x| d.point(Vec2::new(x, -side * 0.31) * d.radius);
            self.line(lip(-0.56), lip(0.56), d.opacity * split, 1.3);
            self.mark(lip(0.), 0.046, split, usize::from(side > 0.));
        }
        // The third petal stays nested on the shell and unrolls onto
        // the lower lip when the upper bowl departs.
        let a = glass.spin + 2.1;
        let petal = inset(glass, a, 0.55 + split * 0.24, 0.48 - 0.2 * split);
        self.dial(petal, [2., a, 0., 0.]);
        self.inscription(petal, RUNES, 5);
        self.intaglio(inset(petal, a, 0.62, 0.32), "lyre");
    }

    pub(super) fn child(&mut self, d: Disc, child: &rig::Child, mask: f32, wire: bool) {
        let rim = if child.instance.is_some() {
            0.
        } else {
            GAUGE * 0.5 / d.radius
        };
        match child.face {
            rig::Face::Glass => self.dial(d, [2., d.spin, mask, rim]),
            rig::Face::Plate => self.dial(d, [super::PLATE, 0., 0., 0.]),
            rig::Face::Annulus { inner } => self.dial(d, [super::PLATE, inner, 0., 0.]),
            rig::Face::Dot => self.dial(d, [super::PLATE, 0., 1., 0.]),
            rig::Face::Open { gap_deg } => {
                self.dial(d, [super::PLATE, d.spin, 0., gap_deg.to_radians() * 0.5])
            }
        }
        if wire {
            return;
        }
        if let Some(tile) = &child.tile {
            self.tile(d, tile);
        }
        if let Some(seal) = &child.seal {
            let mut rim = concentric(d, 0.88, 1.);
            if let Some(style) = self.style {
                rim.opacity *=
                    super::detail_weight(self.camera.mounted(d).pixel_radius(self.size), 58.);
                if rim.opacity > 0. {
                    match style {
                        rig::Style::Amber => self.inscription(rim, LETTERS, 3),
                        rig::Style::Frost => self.inscription(rim, RUNES, 5),
                    }
                }
            } else {
                self.inscription(rim, RUNES, 6);
            }
            self.intaglio(concentric(d, 0.68, 1.), seal);
        }
        if child.focus > 0. {
            // The engraving opens toward local +Z. Keep a grazing glint
            // while folded, independent of the viewing camera and spin.
            let normal = d.rotation * Vec3::Z;
            let power = 0.2 + 0.8 * normal.z.abs().powi(3);
            let warm = (self.style == Some(rig::Style::Amber)) as u8 as f32;
            self.point_light(
                d.center,
                d.radius * child.focus * power.sqrt(),
                d.opacity * power.sqrt(),
                [super::FLARE, warm, warm * power, 0.],
            );
        }
        if let Some(tip) = &child.finial {
            let a = d.spin + tip.angle;
            let center = polar(a, 1.12 * d.radius);
            self.stamp(
                &tip.sprite,
                d,
                center,
                a,
                Vec2::new(0.58, 0.82) * d.radius,
                1.,
            );
            self.mark(d.point(center), d.radius * 0.25, d.opacity, 0);
        }
    }

    pub(super) fn satellite(&mut self, d: Disc, i: usize, pose: &Pose, chain: Chain) {
        let r = d.radius;
        let face = if i == 2 { WATCH } else { 2. };
        if i != 4 {
            self.dial(d, [face, d.spin, pose.mask, GAUGE * 0.5 / r]);
        }
        let scale = match i {
            0 => {
                self.star(d, 7);
                self.inscription(d, RUNES, 7);
                self.lunation(concentric(d, 0.59, 1.), 16.);
                self.verse(concentric(d, 1.13, 1.), d.spin, 4.8, 5);
                Some(0.63)
            }
            1 => {
                self.iris(d, pose);
                None
            }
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
                Some(0.52)
            }
            3 => {
                self.star(d, 5);
                Some(1.3)
            }
            _ => {
                self.hourglass(d, pose);
                None
            }
        };
        if let Some(scale) = scale {
            self.stamp(SEALS[i], d, Vec2::ZERO, d.spin, Vec2::splat(scale * r), 1.);
            self.mark(d.center, r * 0.17, d.opacity, i);
        }
        let bearing = d.center.y.atan2(d.center.x);
        if i == 0 || i == 2 {
            let a = bearing
                + if i == 0 {
                    1.73 - 0.91 * pose.layout.y
                } else {
                    1.05
                };
            self.stamp(
                "cipher",
                d,
                polar(a, 1.63 * r),
                a,
                Vec2::new(1.15, 0.74) * r,
                0.89 - 0.52 * self.globe,
            );
        }
        self.chain(d, i, bearing, pose.extrude, chain);
    }

    fn chain(&mut self, d: Disc, i: usize, bearing: f32, extrude: f32, chain: Chain) {
        let mut a = bearing + (chain.angle + self.globe * chain.shell_turn) + d.spin.sin() * 0.14;
        let mut size = (d.radius * 0.28).min(0.068);
        let count = usize::from(chain.count);
        for j in 0..count {
            // Unroll from the parent rim, keeping adjacent beads tangent.
            let growth = (extrude * count as f32 - j as f32).clamp(0., 1.);
            if growth == 0. {
                break;
            }
            let radius = size * growth;
            let half = (radius / (d.radius + radius)).asin();
            a -= half;
            let center = polar(a, d.radius + radius);
            let opacity = d.opacity * growth;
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
                    self.mark(tip, radius * 0.58, opacity, i + usize::from(angle > a));
                }
            }
            a -= half;
            size *= 0.69;
        }
    }
}
