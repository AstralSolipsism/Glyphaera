//! Partition the strip between two star-shaped polygons in the same radial frame.
use super::{Composition, Frame, Pair, line, score};
use crate::geometry::COPLANAR;
use anyhow::{Result, ensure};
use bevy::math::Vec2;
use serde_json::{Value, json};
use std::f32::consts::TAU;

impl Composition {
    pub(in crate::generate) fn band(k: &[u8; 32]) -> Self {
        let n = 6 + usize::from(k[5] % 4);
        let opening = usize::from(k[6]) % n;
        let seats = (0..n)
            .map(|i| {
                (i != opening).then(|| {
                    let outer = if k[18 + i] & 1 == 0 {
                        Self::Insert
                    } else {
                        Self::Local
                    };
                    [Some(Box::new(outer)), None]
                })
            })
            .collect();
        Self::Band {
            tiled: k[7] & 1 != 0,
            hole: 0.16 + 0.0015 * f32::from(k[8]),
            rim: k[9..9 + n]
                .iter()
                .map(|&v| 1. - 0.001 * f32::from(v))
                .collect(),
            seats,
        }
    }
}

// Map a triangle's base to the diameter used by split, then invert the map.
fn incircle(a: Vec2, b: Vec2, tip: Vec2) -> (Vec2, f32) {
    let mid = (a + b) * 0.5;
    let half = (b - a) * 0.5;
    let local = Vec2::new(half.dot(tip - mid), half.perp_dot(tip - mid)) / half.length_squared();
    let (center, r) = rig::incircle(local);
    (mid + half.rotate(center), half.length() * r)
}

// Two discs on the bisector. At distance x the radial walls allow radius s*x.
// Consecutive circles touching both walls have ratio q=(1-s)/(1+s).
// Preserve q when the hole pushes the pair outward. With outer wall normal m,
// the available length on the ray is r/(m·axis) + r + 2*q*r.
fn pack(axis: Vec2, a: Vec2, b: Vec2, inner: Vec2) -> [(Vec2, f32); 2] {
    let s = axis.perp_dot(inner.normalize()).abs();
    let q = (1. - s) / (1. + s);
    let normal = (a - b).perp().normalize();
    let slope = normal.dot(axis);
    let reach = normal.dot(a);
    let sides = reach * s / (slope + s);
    let hole = (reach - slope * inner.dot(axis)) / (1. + slope * (1. + 2. * q));
    let r = sides.min(hole);
    let x = (reach - r) / slope;
    [(axis * x, r), (axis * (x - r - q * r), q * r)]
}

impl Frame<'_> {
    pub(super) fn band(
        &self,
        axis: Vec2,
        tiled: bool,
        hole: f32,
        rim: &[f32],
        seats: &mut [Option<Pair>],
    ) -> Result<Value> {
        let n = rim.len();
        ensure!(
            (3..=12).contains(&n) && seats.len() == n,
            "band requires 3 to 12 matching sectors"
        );
        let step = TAU / n as f32;
        // The smaller triangle has the inner edge as base. Keep both above
        // the same area tolerance as the cell checker, in either mode.
        let area_factor = hole * step.sin();
        ensure!(
            hole > 0.
                && rim
                    .iter()
                    .all(|&r| r <= 1. && (r - hole) * area_factor > COPLANAR),
            "band requires a nondegenerate strip inside the unit disc"
        );
        let rays: Vec<_> = (0..n)
            .map(|i| axis.rotate(Vec2::from_angle(step * i as f32)))
            .collect();
        let mut paths = Vec::new();
        let mut edge = |a, b| {
            paths.push(line(&[a, b], 3.));
            [paths.len() - 1, 0]
        };
        // One physical wall for both neighbors, including the wraparound seam.
        let spokes: Vec<_> = (0..n)
            .map(|i| {
                let left = seats[(i + n - 1) % n].is_some();
                let right = seats[i].is_some();
                (left != right || (tiled && left)).then(|| edge(rays[i] * hole, rays[i] * rim[i]))
            })
            .collect();
        let mut layout = score(vec![], vec![]);
        let mut relations = Vec::new();
        for (i, pair) in seats.iter_mut().enumerate() {
            let j = (i + 1) % n;
            let [a, b, c, d] = [
                rays[i] * rim[i],
                rays[j] * rim[j],
                rays[j] * hole,
                rays[i] * hole,
            ];
            let inner = edge(c, d);
            let Some(pair) = pair else { continue };
            let outer = edge(a, b);
            let bisector = (rays[i] + rays[j]).normalize();
            let discs = if tiled {
                let diagonal = edge(a, c);
                for (seat, walls) in [
                    (2 * i, [outer, spokes[j].unwrap(), diagonal]),
                    (2 * i + 1, [inner, spokes[i].unwrap(), diagonal]),
                ] {
                    relations.push(json!({"cell":{"seat":seat.to_string(),"walls":walls}}));
                }
                [incircle(a, b, c), incircle(c, d, a)]
            } else {
                pack(bisector, a, b, d)
            };
            for (k, ((center, r), plan)) in discs.into_iter().zip(pair).enumerate() {
                self.place(
                    &mut layout,
                    &(2 * i + k).to_string(),
                    center,
                    bisector,
                    [r; 2],
                    plan,
                )?;
            }
        }
        layout["rings"][0]["motif"]["drawing"]["paths"] = paths.into();
        layout["relations"] = relations.into();
        Ok(layout)
    }
}
