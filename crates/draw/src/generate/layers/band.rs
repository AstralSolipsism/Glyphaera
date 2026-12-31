//! Partition the strip between two star-shaped polygons in the same radial frame.
use super::{Composition, Flank, Frame, Inversion, connect_arm, gaps, hub_score, line, score};
use crate::geometry::COPLANAR;
use anyhow::{Result, ensure};
use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{borrow::BorrowMut, f32::consts::TAU};

/// Slots can be owned by a radial plan or borrowed from a uniform band.
/// Each rule keeps the outer address 2*i across edits.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Sector<T = Option<Box<Composition>>> {
    Pack([T; 2]),
    Tile([T; 2]),
    Arm {
        mirror: bool,
        seat: T,
    },
    Frieze {
        ornament: Option<super::Ornament>,
        seat: T,
    },
}

impl<T> Sector<T> {
    pub(super) fn child(&mut self, index: usize) -> &mut T {
        match self {
            Self::Pack(p) | Self::Tile(p) => &mut p[index],
            Self::Arm { seat, .. } | Self::Frieze { seat, .. } => seat,
        }
    }
}

pub(super) enum Mode {
    Uniform(Option<Inversion>),
    Mixed(bool),
}

impl Composition {
    pub(super) fn mixed_rim(k: &[u8; 32], n: usize) -> Vec<f32> {
        k[9..]
            .iter()
            .take(n)
            .map(|&v| 1. - 0.0016 * f32::from(v))
            .collect()
    }

    // Some outer seats echo the same imprint order. Frame::place grows
    // each seat in its own space, with a key independent of previous sectors.
    pub(super) fn mixed(k: &[u8; 32]) -> Self {
        let n = 4 + usize::from(k[5] % 5);
        let sectors = k[18..18 + n]
            .iter()
            .map(|&v| {
                let seat = (v & 0x30 == 0x10).then(|| Box::new(Self::imprint(k[6])));
                match v % 8 {
                    0 => None,
                    1 | 2 => Some(Sector::Tile([seat, None])),
                    3 | 4 => Some(Sector::Pack([seat, None])),
                    _ => Some(Sector::Arm {
                        mirror: v & 8 != 0,
                        seat,
                    }),
                }
            })
            .collect();
        Self::Radial {
            gaps: true,
            hole: 0.12 + 0.001 * f32::from(k[8]),
            rim: Self::mixed_rim(k, n),
            sectors,
        }
    }

    pub(super) fn band(k: &[u8; 32]) -> Self {
        let n = 6 + usize::from(k[5] % 4);
        let hole = 0.16 + 0.0015 * f32::from(k[8]);
        let inversion = Inversion::seeded(k, hole * (TAU / (2 * n) as f32).cos());
        let opening = usize::from(k[6]) % n;
        let seats = (0..n)
            .map(|i| {
                (i != opening).then(|| {
                    let child = if k[18 + i] & 1 == 0 {
                        Self::Insert
                    } else {
                        Self::Local
                    };
                    let mut pair = [None, None];
                    // Either echo the material or let the mapped seat draw
                    // from its own frame, after inversion and packing.
                    if k[18 + i] & 2 == 0 {
                        pair[usize::from(inversion.is_some())] = Some(Box::new(child));
                    }
                    pair
                })
            })
            .collect();
        Self::Band {
            tiled: k[7] & 1 != 0,
            hole,
            inversion,
            rim: k[9..9 + n]
                .iter()
                .map(|&v| 1. - 0.001 * f32::from(v))
                .collect(),
            seats,
        }
    }
}

// Map a triangle's base to the diameter used by split, then invert the map.
pub(super) fn incircle(a: Vec2, b: Vec2, tip: Vec2) -> (Vec2, f32) {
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

// Aim at the outer midpoint. A disc tangent to the outer wall retreats
// r/slope from that point. Reserve another radius for the relay, then
// bound both the disc and the reflected relay by the closer radial wall.
fn arm(a: Vec2, b: Vec2, [left, right]: [Vec2; 2], hub: f32) -> (Vec2, f32, f32, Vec2) {
    let mid = a.midpoint(b);
    let dir = mid.normalize();
    let slope = (a - b).perp().normalize().dot(dir);
    let side = dir.perp_dot(right).min(left.perp_dot(dir));
    let start = hub / dir.dot((left + right).normalize());
    let r = ((mid.length() - start) / (2. + slope.recip()))
        .min(mid.length() * side / (1. + side / slope));
    let reach = mid.length() - r / slope;
    let gap = reach - r - start;
    let x = start + gap * 0.5;
    let y = (x * side).min(gap) * 0.5;
    (dir, reach, r, Vec2::new(x, y))
}

impl Frame<'_> {
    pub(super) fn band<T: BorrowMut<Option<Box<Composition>>>>(
        &mut self,
        axis: Vec2,
        hole: f32,
        rim: &[f32],
        seats: &mut [Option<Sector<T>>],
        mode: Mode,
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
        let hole_vertices: Vec<_> = rays.iter().map(|ray| ray * hole).collect();
        let hub = hole * (step * 0.5).cos();
        let inversion = match mode {
            Mode::Uniform(inv) => inv,
            Mode::Mixed(_) => None,
        };
        if let Some(inv) = inversion {
            inv.check(&hole_vertices)?;
        }
        let mut paths = Vec::new();
        let edge = |paths: &mut Vec<Value>, a, b, rim: bool| -> Result<_> {
            let mut path = match inversion {
                Some(inv) => inv.edge(a, b)?,
                None => line(&[a, b], 3.),
            };
            if rim {
                path["engrave"] = true.into();
            }
            paths.push(path);
            Ok([paths.len() - 1, 0])
        };
        // One physical wall for both neighbors, including the wraparound seam.
        let spokes = (0..n)
            .map(|i| {
                let left = &seats[(i + n - 1) % n];
                let right = &seats[i];
                let wall = left.is_some() != right.is_some()
                    || [left, right]
                        .into_iter()
                        .flatten()
                        .any(|s| matches!(s, Sector::Tile(_)));
                wall.then(|| edge(&mut paths, hole_vertices[i], rays[i] * rim[i], false))
                    .transpose()
            })
            .collect::<Result<Vec<_>>>()?;
        let mut layout = if matches!(mode, Mode::Mixed(_)) {
            hub_score(n, hub, axis.to_angle().to_degrees())
        } else {
            score(vec![], vec![])
        };
        let mut relations = Vec::new();
        let mut flanks = vec![[None; 2]; n];
        for (i, sector) in seats.iter_mut().enumerate() {
            let j = (i + 1) % n;
            let [a, b, c, d] = [
                rays[i] * rim[i],
                rays[j] * rim[j],
                hole_vertices[j],
                hole_vertices[i],
            ];
            // Inversion exchanges the two boundaries. Never dress the opening.
            let inner = edge(&mut paths, c, d, inversion.is_some() && sector.is_some())?;
            let Some(sector) = sector else { continue };
            if let Sector::Arm { mirror, seat } = sector {
                let (dir, reach, r, elbow) = arm(a, b, [rays[i], rays[j]], hub);
                let id = (2 * i).to_string();
                self.place(
                    &mut layout,
                    &id,
                    dir * reach,
                    dir,
                    [r; 2],
                    seat.borrow_mut(),
                )?;
                let joint = elbow.y * 0.36;
                connect_arm(&mut layout, &id, dir, hub, elbow, joint, *mirror);
                flanks[i] = [Some(Flank::new(dir * reach, r, hole.max(elbow.length() + joint))); 2];
                continue;
            }
            let bisector = (rays[i] + rays[j]).normalize();
            if let Sector::Frieze { ornament, seat } = sector {
                let id = (2 * i).to_string();
                let outer = rim[i].min(rim[j]);
                let (reach, r) =
                    self.reserve(&mut paths, &id, *ornament, bisector, step, [hole, outer])?;
                self.place(
                    &mut layout,
                    &id,
                    bisector * reach,
                    bisector,
                    [r; 2],
                    seat.borrow_mut(),
                )?;
                continue;
            }
            let outer = edge(&mut paths, a, b, inversion.is_none())?;
            let discs = if matches!(sector, Sector::Tile(_)) {
                let diagonal = edge(&mut paths, a, c, false)?;
                // Cell is a straight triangle contract, never bind it to arc chords.
                if inversion.is_none() {
                    for (seat, walls) in [
                        (2 * i, [outer, spokes[j].unwrap(), diagonal]),
                        (2 * i + 1, [inner, spokes[i].unwrap(), diagonal]),
                    ] {
                        relations.push(json!({"cell":{"seat":seat.to_string(),"walls":walls}}));
                    }
                }
                [incircle(a, b, c), incircle(c, d, a)]
            } else {
                pack(bisector, a, b, d)
            };
            // At the start of a tiled sector the diagonal leaves the inner
            // disc against the spoke. At the far end it is the outer disc.
            let [(p, r), (q, s)] = discs;
            let outer = Flank::new(p, r, hole.max(q.length() + s));
            flanks[i] = if matches!(sector, Sector::Tile(_)) {
                [
                    Some(Flank::new(q, s, hole).along(c)),
                    Some(Flank::new(p, r, hole).along(a)),
                ]
            } else {
                [Some(outer.along(b)), Some(outer.along(a))]
            };
            for (k, (center, r)) in discs.into_iter().enumerate() {
                let (center, r, direction) = match inversion {
                    Some(inv) => inv.seat(center, r, bisector)?,
                    None => (center, r, bisector),
                };
                self.place(
                    &mut layout,
                    &(2 * i + k).to_string(),
                    center,
                    direction,
                    [r; 2],
                    sector.child(k).borrow_mut(),
                )?;
            }
        }
        let strokes = &mut layout["rings"][0]["motif"]["drawing"]["paths"];
        paths.append(strokes.as_array_mut().unwrap());
        *strokes = paths.into();
        if matches!(mode, Mode::Mixed(true)) {
            for i in 0..n {
                gaps::corner(
                    &mut layout,
                    rays[i] * rim[i],
                    flanks[(i + n - 1) % n][1],
                    flanks[i][0],
                    spokes[i].is_some(),
                );
            }
        }
        layout["relations"] = relations.into();
        Ok(layout)
    }
}
