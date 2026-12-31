//! Lay out a strip before its plate. Keep only the load-bearing arc in
//! the wire and materialize the reserved marks after projection fitting.
use super::{Composition, Frame, RAIL_FILL, Sector, line};
use crate::{generate::composition::eye, mesh};
use anyhow::{Result, ensure};
use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Ornament {
    Script,
    Braid(u8),
    Stars(u8),
}

const MARK_RADIUS: f32 = 0.12;
const FILL: f32 = 0.8;

fn budget(depth: f32, pixels: f32) -> Result<(), f32> {
    let half = depth * 0.5 * pixels;
    (half >= mesh::MIN_SEAL_PX).then_some(()).ok_or(half)
}

fn rim(v: u8) -> f32 {
    1. - 0.0005 * f32::from(v)
}

impl Ornament {
    fn motif(v: u8) -> Self {
        match v % 3 {
            0 => Self::Script,
            1 => Self::Braid(2 + v / 3 % 5),
            _ => Self::Stars(2 + v / 3 % 4),
        }
    }

    fn depth(self, step: f32, outer: f32) -> f32 {
        match self {
            Self::Script => mesh::RIM_DEPTH,
            Self::Braid(0) | Self::Stars(0) => 0.,
            Self::Braid(n) | Self::Stars(n) => {
                // At radius outer - r the half-chord between repeats must hold
                // the mark plus its gap. Solve r <= (outer - r) * s.
                let s = (0.5 * step / f32::from(n)).sin() * FILL;
                2. * (outer * s / (1. + s)).min(MARK_RADIUS)
            }
        }
    }
}

// The lead motif sets the pitch before the number of mounts is known.
pub(super) struct Lead {
    ornament: Ornament,
    count: usize,
}

impl Lead {
    pub(super) fn new(k: &[u8; 32], pixels: f32) -> Result<Self, f32> {
        let lead = Ornament::motif(k[5]);
        let outer = rim(k[9].max(k[10]));
        let pitch = match lead {
            Ornament::Script => mesh::RIM_LENGTH / (outer - mesh::RIM_DEPTH),
            Ornament::Braid(n) | Ornament::Stars(n) => {
                2. * f32::from(n) * (MARK_RADIUS / ((outer - MARK_RADIUS) * FILL)).asin()
            }
        };
        let n = ((TAU / pitch).floor() as usize).clamp(3, 8);
        budget(lead.depth(TAU / n as f32, outer), pixels)?;
        Ok(Self {
            ornament: lead,
            count: n,
        })
    }

    pub(super) fn compose(self, k: &[u8; 32]) -> Composition {
        let n = self.count;
        let sectors = k[18..18 + n]
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                if i != 0 {
                    match v % 8 {
                        0 => return None,
                        1 => return Some(Sector::Pack([None, None])),
                        _ => {}
                    }
                }
                let ornament = if i == 0 || v & 1 == 0 {
                    self.ornament
                } else {
                    Ornament::motif(v)
                };
                Some(Sector::Frieze {
                    ornament: Some(ornament),
                    seat: None,
                })
            })
            .collect();
        Composition::Radial {
            gaps: false,
            hole: 0.18 + 0.0006 * f32::from(k[8]),
            rim: k[9..9 + n].iter().map(|&v| rim(v)).collect(),
            sectors,
        }
    }
}

#[derive(Clone)]
pub(in crate::generate) struct Reservation {
    pub(super) path: String,
    pub(super) seat: String,
    arc: usize,
    ornament: Ornament,
    axis: Vec2,
    step: f32,
    outer: f32,
    pub(super) depth: f32,
    pub(super) reason: Option<&'static str>,
}

fn radial(axis: Vec2, step: f32, t: f32) -> Vec2 {
    axis.rotate(Vec2::from_angle(step * (t - 0.5)))
}

impl Frame<'_> {
    pub(super) fn reserve(
        &mut self,
        paths: &mut Vec<Value>,
        id: &str,
        ornament: Option<Ornament>,
        axis: Vec2,
        step: f32,
        [hole, outer]: [f32; 2],
    ) -> Result<(f32, f32)> {
        let mut wall = outer;
        if let Some(ornament) = ornament {
            let depth = ornament.depth(step, outer);
            ensure!(depth > 0., "frieze requires a positive repeat count");
            // Leave half a strip for the rotating plate and its clearance.
            let reason = if depth > (outer - hole) * 0.5 {
                Some("too narrow for plate clearance")
            } else if budget(depth, self.pixels).is_err() {
                Some("below detail budget")
            } else {
                None
            };
            if reason.is_none() {
                wall -= depth;
            }
            self.reservations
                .push(super::Reservation::Strip(Reservation {
                    path: self.path.to_owned(),
                    seat: id.to_owned(),
                    arc: paths.len(),
                    ornament,
                    axis,
                    step,
                    outer,
                    depth,
                    reason,
                }));
        }
        // Keep the sagitta below half the available width on a thin strip.
        let pieces = ((step * 0.5 / ((wall + hole) / (2. * wall)).acos()).ceil() as usize).max(32);
        let points: Vec<_> = (0..=pieces)
            .map(|i| radial(axis, step, i as f32 / pieces as f32) * wall)
            .collect();
        // The sphere swept about the plate centre must clear the inner
        // opening, both rays and the innermost chord, even mid-fold.
        let limit = wall * (0.5 * step / pieces as f32).cos();
        let s = (step * 0.5).sin();
        let radius = ((limit - hole) * 0.5).min(limit * s / (1. + s));
        paths.push(line(&points, 2.5));
        Ok((limit - radius, radius * RAIL_FILL))
    }
}

impl Reservation {
    pub(in crate::generate) fn dress(self, layout: &mut Value, seal: &str, log: &mut Vec<String>) {
        let mut local = layout;
        for id in self.path.split_terminator('/') {
            local = &mut local["formations"][id];
        }
        let drawing = &mut local["rings"][0]["motif"]["drawing"];
        let label = format!("{}[{}] {:?}", self.path, self.seat, self.ornament);
        if let Some(reason) = self.reason {
            log.push(format!(
                "{label}: {:.4} {reason}, keep bare arc",
                self.depth
            ));
            return;
        }
        log.push(format!(
            "{label}: reserve {:.4} inside {:.4}",
            self.depth, self.outer
        ));
        let radius = self.depth * 0.5;
        let orbit = self.outer - radius;
        let dir = |t| radial(self.axis, self.step, t);
        // Only Trace owns the walls. Otherwise bind the seal to this mark.
        let local = drawing["edging"].is_null();
        let engrave = |path: &mut Value| {
            if local {
                path["seal"] = seal.into();
            } else {
                path["engrave"] = true.into();
            }
        };
        match self.ornament {
            Ornament::Script => engrave(&mut drawing["paths"][self.arc]),
            Ornament::Stars(n) => {
                for i in 0..n {
                    let up = dir((f32::from(i) + 0.5) / f32::from(n));
                    let [rim, mut star] = eye(
                        up * orbit,
                        up,
                        radius,
                        radius * 0.92,
                        radius * 0.79,
                        5,
                        0.55,
                    );
                    engrave(&mut star);
                    drawing["regions"].as_array_mut().unwrap().push(rim);
                    drawing["paths"].as_array_mut().unwrap().push(star);
                }
            }
            Ornament::Braid(n) => {
                let paths = drawing["paths"].as_array_mut().unwrap();
                let first = paths.len();
                let steps = usize::from(n) * 24;
                for sign in [-1., 1.] {
                    let points: Vec<_> = (0..=steps)
                        .map(|i| {
                            let t = i as f32 / steps as f32;
                            dir(t) * (orbit + sign * radius * 0.76 * (TAU * t * f32::from(n)).cos())
                        })
                        .collect();
                    let mut strand = line(&points, 2.4);
                    strand["min_radius_px"] = (mesh::MIN_SEAL_PX / radius).into();
                    if sign > 0. {
                        strand["weave"] = json!({"with":first, "gap":radius*0.28});
                    }
                    paths.push(strand);
                }
            }
        }
    }
}
