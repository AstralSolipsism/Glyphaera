//! Fit a pocket across a seam without adding mounts or consuming seal draws.
use super::{band::incircle, line};
use crate::generate::composition::{MIN_RIM_PX, eye};
use crate::{POSTER_SIZE, geometry::COPLANAR};
use bevy::math::Vec2;
use serde_json::Value;

#[derive(Clone, Copy)]
pub(super) struct Flank {
    center: Vec2,
    radius: f32,
    // Radial extent reserved for the opening, inner plate or relay.
    reserve: f32,
    edge: Option<Vec2>,
}

impl Flank {
    pub(super) fn new(center: Vec2, radius: f32, reserve: f32) -> Self {
        Self {
            center,
            radius,
            reserve,
            edge: None,
        }
    }

    pub(super) fn along(mut self, end: Vec2) -> Self {
        self.edge = Some(end);
        self
    }

    // Extend the tangent to an existing wall instead of outlining it twice.
    // Its foot on the wall lies on or below the common supporting line.
    fn endpoint(self, tip: Vec2, contact: Vec2, normal: Vec2) -> Vec2 {
        let Some(end) = self.edge else { return contact };
        let edge = end - tip;
        tip + edge * (normal.dot(contact - tip) / normal.dot(edge))
    }
}

pub(super) fn corner(
    layout: &mut Value,
    tip: Vec2,
    left: Option<Flank>,
    right: Option<Flank>,
    wall: bool,
) {
    let (Some(a), Some(b)) = (left, right) else {
        return;
    };
    // The outer common tangent has n·(B-A) = rA-rB. It survives
    // contact and partial overlap, but disappears at containment.
    let delta = b.center - a.center;
    let span = delta.length();
    let dr = a.radius - b.radius;
    if span <= dr.abs() + COPLANAR {
        return;
    }
    let slope = dr / span;
    let normal = (delta * slope - delta.perp() * (1. - slope * slope).sqrt()) / span;
    let p = a.center + normal * a.radius;
    let q = b.center + normal * b.radius;
    let height = normal.dot(p);
    let reserve = a.reserve.max(b.reserve);
    // Both contacts must face this seam. Keep the entire cap outside
    // the reserved inner space before extending it to the sector walls.
    if height <= reserve
        || normal.dot(tip) <= height + COPLANAR
        || a.center.perp_dot(normal) <= 0.
        || normal.perp_dot(b.center) <= 0.
        || p.perp_dot(tip) <= 0.
        || tip.perp_dot(q) <= 0.
    {
        return;
    }
    let start = a.endpoint(tip, p, normal);
    let end = b.endpoint(tip, q, normal);
    let drawing = &mut layout["rings"][0]["motif"]["drawing"];
    let mut add = |(center, r): (Vec2, f32)| {
        let [rim, mark] = eye(center, normal, r, r, 0.78 * r, 4, 0.44);
        drawing["regions"].as_array_mut().unwrap().push(rim);
        drawing["paths"].as_array_mut().unwrap().push(mark);
    };
    // Keep the shared tangent only once. A spoke already divides the
    // cap and continues into the opening below it.
    let min = MIN_RIM_PX / (POSTER_SIZE[1] as f32 * 0.5);
    let size = if wall {
        let seam = tip * (height / normal.dot(tip));
        let halves = [incircle(start, seam, tip), incircle(seam, end, tip)];
        if halves.iter().any(|&(_, r)| r < min) {
            return;
        }
        halves.into_iter().for_each(add);
        halves[0].1.min(halves[1].1)
    } else {
        let cap = incircle(start, end, tip);
        if cap.1 < min {
            return;
        }
        add(cap);
        // Below the same line, the distances between tangencies are
        // 2√(rA*r) and 2√(rB*r). This fixes the third circle uniquely.
        let sum = a.radius.sqrt() + b.radius.sqrt();
        let r = p.distance_squared(q) / (4. * sum * sum);
        let center = p.lerp(q, a.radius.sqrt() / sum) - normal * r;
        if r >= min
            && height - 2. * r >= reserve
            && a.center.normalize().perp_dot(center) >= r
            && center.perp_dot(b.center.normalize()) >= r
        {
            add((center, r));
        }
        cap.1
    };
    let outline = [tip, start, end, tip];
    let from = usize::from(a.edge.is_some());
    let to = 3 - usize::from(b.edge.is_some());
    let mut border = line(&outline[from..=to], 2.);
    border["min_radius_px"] = (MIN_RIM_PX / size).into();
    drawing["paths"].as_array_mut().unwrap().push(border);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::composition::score;

    #[test]
    fn tangent_and_overlapping_rims_can_share_a_cap_without_filling_a_slit() {
        let build = |half, tip, reserve| {
            let mut layout = score(vec![], vec![]);
            let flank = |y| Some(Flank::new(Vec2::new(0.55, y), 0.2, reserve));
            corner(
                &mut layout,
                Vec2::new(tip, 0.),
                flank(-half),
                flank(half),
                false,
            );
            layout["rings"][0]["motif"]["drawing"].take()
        };
        for half in [0.2, 0.16] {
            let drawing = build(half, 1., 0.3);
            let rims: Vec<rig::Region> =
                serde_json::from_value(drawing["regions"].clone()).unwrap();
            let [outer, inner] = rims.as_slice() else {
                panic!()
            };
            let eye = &inner.outer;
            let center = Vec2::new(eye.x[0], eye.y[0]);
            for side in [-half, half] {
                assert!(
                    (center.distance(Vec2::new(0.55, side)) - 0.2 - eye.radius[0]).abs() < 1e-6
                );
            }
            assert!((center.x + eye.radius[0] - 0.75).abs() < 1e-6);
            assert!((outer.outer.x[0] - outer.outer.radius[0] - 0.75).abs() < 1e-6);
            let narrow = build(half, 0.755, 0.3);
            assert!(narrow["paths"].as_array().unwrap().is_empty());
            assert!(narrow["regions"].as_array().unwrap().is_empty());
            // Cross x = 0.75 from either side, far enough that a reversed
            // cap would still clear the minimum drawing size.
            assert_eq!(narrow, build(half, 0.65, 0.3));
            assert_eq!(narrow, build(half, 1., 0.76));
            let reserved = build(half, 1., 0.72);
            assert_eq!(
                &reserved["regions"].as_array().unwrap()[..],
                &drawing["regions"].as_array().unwrap()[..1]
            );
        }
    }

    #[test]
    fn a_divided_cap_needs_two_distinct_rims_and_room_on_both_sides() {
        let flank = |y| Some(Flank::new(Vec2::new(0.55, y), 0.2, 0.3));
        let empty = score(vec![], vec![]);
        // Coincident rims, then a narrow left half beside a roomy right half.
        for left in [0.2, -0.005] {
            let mut layout = empty.clone();
            corner(&mut layout, Vec2::X, flank(left), flank(0.2), true);
            assert_eq!(layout, empty);
        }
    }
}
