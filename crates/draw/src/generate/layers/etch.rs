//! Continue a construction on a plate without allocating any more poses.
//! Resolve after fitting, so even a trial that moved an ancestor cannot
//! leave marks in the wrong frame or spend a sibling's drawing budget.
use super::{
    Camera, Frame, MIN_SEAL_PX, POSTER_SIZE, Pose, Region, Reservation, Scope, Trace, cell, line,
    tips, wall,
};
use crate::generate::composition::{MARK_ORBIT, MARK_SCALE, satellites, star};
use bevy::math::Vec2;
use serde_json::Value;

#[derive(Clone, Copy)]
enum Rule {
    Split([Vec2; 2]),
    Orbit(u8),
}

#[derive(Clone)]
pub(in crate::generate) struct Etch {
    pub(super) path: String,
    key: [u8; 32],
    axis: Vec2,
    parent: Option<Rule>,
    pub(super) budget: u8,
}

impl Frame<'_> {
    pub(super) fn reserve_etch(&mut self, axis: Vec2, budget: u8) {
        self.reservations.push(Reservation::Etch(Etch {
            path: self.path.into(),
            key: *self.key,
            axis,
            parent: match self.scope {
                Scope::Cell(points) => Some(Rule::Split(points)),
                _ => None,
            },
            budget,
        }));
    }
}

impl Etch {
    pub(in crate::generate) fn dress(
        mut self,
        mut layout: &mut Value,
        mut pose: &Pose,
        trace: &mut Trace,
    ) {
        let mut camera = Camera::new(pose, POSTER_SIZE);
        let mut ids = self.path.split('/').peekable();
        let seat = loop {
            let id = ids.next().unwrap();
            let index = pose.formation.seat_index(id).unwrap();
            camera = camera.mounted(pose.satellites[index]);
            if ids.peek().is_none() {
                break index;
            }
            pose = &pose.instances.iter().find(|(i, _)| *i == index).unwrap().1;
            layout = &mut layout["formations"][id];
        };
        let pixels = camera.pixel_radius(Vec2::from(POSTER_SIZE.map(|n| n as f32)));
        let mut strokes = Vec::new();
        self.path.push_str("/ink");
        self.grow(Vec2::ZERO, 1., pixels, &mut strokes, trace);
        if !strokes.is_empty() {
            layout["children"][seat]["etch"] = strokes.into();
        }
    }

    // An orbit needs room for at least one satellite. A split is a
    // visible outline even when both of its incircles stay empty.
    fn operations(&self, px: f32) -> &'static [&'static str] {
        if self.budget == 0 || px <= MIN_SEAL_PX {
            return &["stop"];
        }
        const OPS: &[&str] = &["stop", "star", "split", "orbit", "inherit", "turn"];
        if px * MARK_SCALE <= MIN_SEAL_PX {
            return if matches!(self.parent, Some(Rule::Split(_))) {
                &["stop", "star", "split", "inherit", "turn"]
            } else {
                &OPS[..3]
            };
        }
        if self.parent.is_some() {
            OPS
        } else {
            &OPS[..4]
        }
    }

    fn grow(
        self,
        center: Vec2,
        radius: f32,
        pixels: f32,
        strokes: &mut Vec<Value>,
        trace: &mut Trace,
    ) {
        let px = radius * pixels;
        let k = &self.key;
        let mut axis = self.axis;
        let available = self.operations(px);
        let selected = available[usize::from(k[2]) % available.len()];
        let region = Region {
            path: self.path,
            budget_px: px,
            budget_strokes: Some(self.budget),
            available,
            selected,
        };
        let rule = match selected {
            "stop" => {
                trace.regions.push(region);
                return;
            }
            "star" => None,
            "split" => Some(Rule::Split(tips(k))),
            "orbit" => Some(Rule::Orbit(3 + k[4] % 4)),
            "turn" => {
                axis = axis.perp();
                self.parent
            }
            "inherit" => self.parent,
            _ => unreachable!(),
        };

        // Divide the remaining strokes by address before visiting a branch.
        // An empty slot keeps its share, exactly like an opening in a band.
        let child = |i: u8, count: u8, axis| {
            let left = self.budget - 1;
            Self {
                key: *blake3::keyed_hash(k, &[i]).as_bytes(),
                path: format!("{}/{i}", region.path),
                budget: left / count + u8::from(i < left % count),
                axis,
                parent: rule,
            }
        };
        let extent = radius * 0.9;
        let mut stroke = match rule {
            Some(Rule::Split(points)) => {
                // The closing corner starts the common chord.
                let [a, b, c, d, e] = wall(axis, points);
                line(&[a, b, c, d, e, c].map(|p| center + p * extent), 2.)
            }
            _ => {
                let reach = if rule.is_none() { 0.79 } else { 0.37 };
                star(
                    center,
                    axis,
                    radius * reach,
                    4 + k[0] % 3,
                    0.38 + 0.001 * f32::from(k[1]),
                )
            }
        };
        stroke["min_radius_px"] = (MIN_SEAL_PX / radius).into();
        strokes.push(stroke);
        match rule {
            Some(Rule::Split(points)) => {
                for (i, tip) in points.into_iter().enumerate() {
                    let (at, heading, r) = cell(axis, tip);
                    child(i as u8, 2, heading).grow(
                        center + at * extent,
                        r * extent,
                        pixels,
                        strokes,
                        trace,
                    );
                }
            }
            Some(Rule::Orbit(n)) => {
                for (i, dir) in satellites(axis, n) {
                    child(i, n, dir).grow(
                        center + dir * (MARK_ORBIT * radius),
                        radius * MARK_SCALE,
                        pixels,
                        strokes,
                        trace,
                    );
                }
            }
            None => {}
        }
        trace.regions.push(region);
    }
}
