use super::{Pen, polar};
use bevy::math::{Vec2, Vec3};
use rig::{Disc, Pose};
use std::f32::consts::TAU;

fn pulse(angle: f32) -> f32 {
    0.5 + 0.5 * angle.cos()
}

pub(super) fn nest_wave(t: f32, layer: usize) -> f32 {
    pulse(t * 2.1 - layer as f32 * 1.4)
}

impl Pen<'_> {
    // A single clock also drives the engraving. Dissolve the local lights
    // with their crest, including on an interrupted opening.
    pub(super) fn lights(&mut self, pose: &Pose) {
        let [new, quarter, gibbous, full] = pose.crests;
        let core = pose.rings[5];
        let t = pose.seconds;
        if new > 0. {
            self.hound(core, new, t);
        }
        if quarter > 0. {
            for (side, tip) in [(-1., pose.satellites[2]), (1., pose.satellites[0])] {
                self.wing(core, tip, side, quarter, t);
            }
        }
        if gibbous > 0. {
            self.flock(pose, gibbous, t);
        }
        if full > 0. {
            self.furnace(pose, full, t);
        }
    }

    fn hound(&mut self, core: Disc, power: f32, t: f32) {
        let breath = pulse(1.9 * t);
        // Eye facets of the hound master, in the crest's 0.492 square.
        for x in [-0.059, 0.059] {
            self.spark(
                core.point(Vec2::new(x, -0.017)),
                0.049,
                power * (0.34 + 0.56 * breath),
                0.,
            );
        }
        for i in 0..68 {
            let seed = i as f32;
            let u = (t * (0.22 + 0.03 * seed.sin()) + seed * 0.347 + 0.29 * (seed * 1.17).sin())
                .fract();
            let a = seed * 2.4 + 0.21 * u;
            let p = core.point(polar(a, 1.16 - 0.87 * u));
            self.spark(p, 0.04 + 0.024 * u, power * 4. * u * (1. - u), 0.);
        }
    }

    fn wing(&mut self, core: Disc, tip: Disc, side: f32, power: f32, t: f32) {
        let root = core.point(Vec2::new(side * 0.17, -0.018));
        let end = tip.point(Vec2::X * (-side * tip.radius));
        let at = |u: f32| root.lerp(end, u) + Vec3::Y * (0.42 * u * (1. - u));
        let phase = (t * 0.44).fract();
        for i in 0..=9 {
            let u = i as f32 / 9.;
            let flash = pulse(TAU * (phase - 0.62 * u)).powi(14);
            let p = at(u);
            if i < 9 {
                let q = at(u + 1. / 9.);
                self.line(p, q, power * (0.22 + 0.78 * flash), 0.9 + 2. * flash);
                let vane = Disc { center: p, ..core };
                self.stamp(
                    "wing",
                    vane,
                    Vec2::new(0., -0.055),
                    TAU * 0.25 + side * 0.54,
                    Vec2::new(0.094, 0.155),
                    power * (0.14 + 0.86 * flash),
                );
            }
            self.spark(p, 0.065 + 0.081 * flash, power * flash, 1.);
        }
        self.spark(
            tip.center,
            0.21,
            power * pulse(TAU * (phase - 0.72)).powi(42),
            1.,
        );
    }

    fn flock(&mut self, pose: &Pose, power: f32, t: f32) {
        for (i, d) in pose.rings[..5].iter().enumerate() {
            let k = i as f32;
            let wave = nest_wave(t, i);
            for j in 0..7 {
                let a = d.spin + j as f32 * 2.4 + t * (0.83 + k * 0.12);
                self.spark(
                    d.point(polar(a, d.radius)),
                    0.046 + 0.058 * wave,
                    power,
                    0.3,
                );
            }
        }
        // Bank three pairs of wings and leave short trails on the equator.
        let d = pose.rings[0];
        for i in 0..3 {
            let a = d.spin - 1.46 * t + i as f32 * 0.19;
            let at = |s| d.point(polar(a + s, 0.85 + 0.054 * i as f32));
            let head = at(0.);
            let lift = 0.03 + 0.047 * (t * 9. + i as f32).sin();
            for side in [-1., 1.] {
                let tip = d.rotation * polar(a, side * lift).extend(0.);
                self.line(head, at(0.068) + tip, power, 2.4);
            }
            for j in 0..12 {
                let u = j as f32 / 12.;
                self.spark(at(u * 0.42), 0.078 * (1. - 0.68 * u), power * (1. - u), 0.);
            }
        }
    }

    fn furnace(&mut self, pose: &Pose, power: f32, t: f32) {
        let [base, _, crown, ..] = pose.rings;
        let lower = pose.satellites[4];
        let upper = pose.bowl;
        // Give the outlying stars different phases and periods, including
        // those far from the two joined constellations.
        for i in 0..38 {
            let k = i as f32;
            let radius = 0.88 + 0.42 * pulse(4.87 * k);
            let p = pose.rings[5].point(polar(k * 2.4, radius));
            let flash = pulse(t * (3.4 + (k * 0.69).sin()) + k * 1.83).powi(5);
            self.spark(p, 0.028 + 0.086 * flash, power * (0.24 + 0.76 * flash), 1.);
        }
        for side in [-1., 1.] {
            // A constellation spans the two planes, clear of the crest.
            let star = |i: f32| {
                let u = i / 9.;
                let x = side * (0.53 + 0.15 * (i * 2.53 + side).cos());
                base.point(Vec2::X * x).lerp(crown.point(Vec2::X * x), u)
            };
            for i in 0..=9 {
                let k = i as f32;
                let p = star(k);
                let flicker = pulse(t * (2.9 + 1.32 * (k + side).sin()) + k * 2.4 + side).powi(4);
                if i < 9 {
                    let flash = pulse(1.65 * t - side * k * 0.56).powi(9);
                    self.line(p, star(k + 1.), power * (0.16 + 0.84 * flash), 0.85 + flash);
                }
                self.spark(
                    p,
                    0.05 + 0.115 * flicker,
                    power * (0.45 + 0.55 * flicker),
                    1.,
                );
            }
            // Twin streams cross at the waist, one rising, one falling.
            let stream = |u: f32| {
                let offset = Vec2::X * (0.09 * side);
                lower.point(offset).lerp(upper.point(-offset), u)
            };
            self.line(stream(0.), stream(1.), 0.58 * power, 1.);
            for i in 0..18 {
                let u = (side * t * 0.56 - side * i as f32 * 0.014).rem_euclid(1.);
                let intensity = 1. - i as f32 / 18.;
                self.spark(
                    stream(u),
                    0.094 * intensity,
                    power * intensity * 4. * u * (1. - u),
                    0.,
                );
            }
        }
    }
}
