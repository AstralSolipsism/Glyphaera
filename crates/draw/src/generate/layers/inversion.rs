//! Invert the entire strip, including the walls of its opening, in mount units.
use super::line;
use crate::geometry::{COPLANAR, arc_points};
use anyhow::{Result, ensure};
use bevy::math::{DVec2, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Inversion {
    #[serde(default)]
    pub pole: [f32; 2],
    pub radius: f32,
}

impl Inversion {
    fn radius_squared_limit(apothem: f32, offset: f32) -> f32 {
        (apothem - offset) * (1. - offset)
    }

    // Image radii scale with the square of the inversion radius. Use the same
    // inscribed-hole bound as seeding, leaving room for rounded arc chords.
    pub(super) fn expand(&mut self, hole: f32, sectors: usize, factor: f32) -> bool {
        let apothem = hole * (std::f32::consts::PI / sectors as f32).cos();
        let offset = Vec2::from(self.pole).length();
        let limit = Self::radius_squared_limit(apothem, offset).sqrt() * (1. - COPLANAR);
        if self.radius >= limit {
            return false;
        }
        self.radius = (self.radius * factor.sqrt()).min(limit);
        true
    }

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
        let limit = Self::radius_squared_limit(apothem, offset);
        Some(Self {
            pole: pole.to_array(),
            radius: (limit * (0.76 + 0.22 * unit(28))).sqrt(),
        })
    }

    pub(super) fn check(self, hole: &[Vec2]) -> Result<()> {
        let p = Vec2::from(self.pole).as_dvec2();
        // The preimage of the exterior of the unit disc has radius
        // t = R²/(1-|p|²) and center (1+t)p. Bound t by each actual wall:
        // rounding the rotated vertices changes their distance to a close pole.
        let mut limit = f64::INFINITY;
        for (&a, &b) in hole.iter().zip(hole.iter().cycle().skip(1)) {
            let a = a.as_dvec2();
            let normal = (a - b.as_dvec2()).perp().normalize();
            let gap = (a - p).dot(normal);
            ensure!(
                gap > f64::from(COPLANAR),
                "inversion pole must be strictly inside the hole"
            );
            limit = limit.min(gap / (1. + p.dot(normal)));
        }
        ensure!(
            self.radius > 0. && self.radius.powi(2) > COPLANAR,
            "degenerate inversion radius"
        );
        let limit = ((1. - p.length_squared()) * limit).sqrt();
        ensure!(
            f64::from(self.radius) <= limit,
            "inverted boundary outside unit disc: radius {} exceeds {limit}",
            self.radius
        );
        Ok(())
    }

    fn point(self, at: DVec2) -> DVec2 {
        let p = Vec2::from(self.pole).as_dvec2();
        let d = at - p;
        p + d * (f64::from(self.radius).powi(2) / d.length_squared())
    }

    pub(super) fn edge(self, a: Vec2, b: Vec2) -> Result<Value> {
        // Interpolate on the checked segment before rounding to drawing precision.
        // The angle bisector at the pole splits the image arc equally.
        let [a, p, b] = [a, self.pole.into(), b].map(|v| v.as_dvec2());
        let via = a.lerp(b, a.distance(p) / (a.distance(p) + b.distance(p)));
        let [start, via, end] = [a, via, b].map(|at| self.point(at).as_vec2().extend(0.));
        // A line through the pole stays straight.
        let points = if (via - start).cross(end - start).length() <= COPLANAR * start.distance(end)
        {
            vec![start.truncate(), end.truncate()]
        } else {
            arc_points(start, via, end).map(|v| v.truncate()).collect()
        };
        // The saved chords also have to fit after f32 arc reconstruction.
        ensure!(
            points.iter().all(|v| v.as_dvec2().length_squared() <= 1.),
            "inverted path outside unit disc"
        );
        Ok(line(&points, 3.))
    }

    pub(super) fn seat(self, center: Vec2, r: f32, axis: Vec2) -> Result<(Vec2, f32, Vec2)> {
        let p = Vec2::from(self.pole).as_dvec2();
        let center = center.as_dvec2();
        let r = f64::from(r);
        let d = center - p;
        // Map the directed rim point as well: the image of the center is not the new center.
        let scale = f64::from(self.radius).powi(2) / (d.length_squared() - r * r);
        let image = p + d * scale;
        let direction = (self.point(center + r * axis.as_dvec2()) - image).normalize();
        let (at, radius) = (image.as_vec2(), (r * scale) as f32);
        ensure!(
            at.as_dvec2().length() + f64::from(radius) <= 1.,
            "inverted seat outside unit disc"
        );
        Ok((at, radius, direction.as_vec2()))
    }
}
