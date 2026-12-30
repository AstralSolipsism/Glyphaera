//! Invert the entire strip, including the walls of its opening, in mount units.
use super::line;
use crate::geometry::{COPLANAR, arc_points};
use anyhow::{Result, ensure};
use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Inversion {
    #[serde(default)]
    pub pole: [f32; 2],
    pub radius: f32,
}

impl Inversion {
    pub(super) fn seeded(k: &[u8; 32], apothem: f32) -> Option<Self> {
        if k[31] & 1 == 0 {
            return None;
        }
        let unit = |i: usize| f32::from(k[i]) / 255.;
        let offset = if k[31] & 2 == 0 {
            0.
        } else {
            apothem * 0.18 * unit(29)
        };
        let pole = Vec2::from_angle(std::f32::consts::TAU * unit(30)) * offset;
        // Fit even the nearest point of the inscribed circle of the hole.
        let limit = (apothem - offset) * (1. - offset);
        Some(Self {
            pole: pole.to_array(),
            radius: (limit * (0.76 + 0.22 * unit(28))).sqrt(),
        })
    }

    pub(super) fn check(self, rays: &[Vec2], apothem: f32) -> Result<()> {
        let p = Vec2::from(self.pole);
        // The preimage of the exterior of the unit disc is a disc of
        // radius t = R²/(1-|p|²) centered at (1+t)p. Keep it in the hole
        // against every wall, including extrema between sampled vertices.
        let support = rays
            .iter()
            .zip(rays.iter().cycle().skip(1))
            .map(|(&a, &b)| (a + b).normalize().dot(p))
            .fold(f32::NEG_INFINITY, f32::max);
        ensure!(
            support < apothem - COPLANAR,
            "inversion pole must be strictly inside the hole"
        );
        ensure!(
            self.radius > 0. && self.radius.powi(2) > COPLANAR,
            "degenerate inversion radius"
        );
        let limit = ((1. - p.length_squared()) * (apothem - support) / (1. + support)).sqrt();
        ensure!(
            self.radius <= limit,
            "inverted boundary outside unit disc: radius {} exceeds {limit}",
            self.radius
        );
        Ok(())
    }

    fn point(self, at: Vec2) -> Vec2 {
        let p = Vec2::from(self.pole);
        let d = at - p;
        p + d * (self.radius.powi(2) / d.length_squared())
    }

    pub(super) fn edge(self, a: Vec2, b: Vec2) -> Value {
        // The angle bisector at the pole splits the image arc equally.
        // Using the source midpoint can undersample the end near the pole.
        let p = Vec2::from(self.pole);
        let via = a.lerp(b, a.distance(p) / (a.distance(p) + b.distance(p)));
        let [start, via, end] = [a, via, b].map(|at| self.point(at).extend(0.));
        // A line through the pole stays straight. No admitted segment
        // contains the pole, so both endpoints lie on the same ray.
        if (via - start).cross(end - start).length() <= COPLANAR * start.distance(end) {
            return line(&[start.truncate(), end.truncate()], 3.);
        }
        let points: Vec<_> = arc_points(start, via, end).map(|v| v.truncate()).collect();
        line(&points, 3.)
    }

    pub(super) fn seat(self, center: Vec2, r: f32, axis: Vec2) -> (Vec2, f32, Vec2) {
        let p = Vec2::from(self.pole);
        let d = center - p;
        // The hole excludes the pole from every disc. Map the directed
        // rim point as well: the image of the center is not the new center.
        let scale = self.radius.powi(2) / (d.length_squared() - r * r);
        let image = p + d * scale;
        let direction = (self.point(center + r * axis) - image).normalize();
        (image, r * scale, direction)
    }
}
