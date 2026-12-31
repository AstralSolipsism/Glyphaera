//! Pixel-space construction. Local paths use the same unit coordinates as an
//! engraving, but their carriers are paint layers, not moving instances.
use super::{
    Composition, POOL_SIZE, Selection,
    composition::{circle, line, offset_circle, path, star},
    decisions::child_path,
    default_slot, keys,
    layers::{cell, child_key, rail_frame, rail_seats, root_axis, split_frame, wall},
    variants,
};
use crate::{Style, mesh};
use anyhow::{Context, Result, bail, ensure};
use bevy::math::Vec2;
use rig::Drawing;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::f32::consts::PI;

/// A local operator can also be used as the starting geometry of a print.
#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum PlanarPlan {
    Frame { frame: u8 },
    Knot { knot: u8 },
    Shared(Composition),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layer {
    pub address: String,
    pub center: [f32; 2],
    pub radius: f32,
    #[serde(skip)]
    pub reach: f32,
    pub cover: bool,
    pub drawing: Drawing,
    pub detail: Option<Drawing>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheet {
    size: [u32; 2],
    index: usize,
    style: Style,
    layers: Vec<Layer>,
}

/// Resolved print. The ordered drawings, not a seed or a generation recipe,
/// are the replay format. Keep deserialization behind the same admission check.
#[derive(Serialize)]
#[serde(transparent)]
pub struct Planar {
    sheet: Sheet,
    #[serde(skip)]
    pub(crate) motion: crate::forms::planar::Motion,
}

impl Planar {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        Self::admit(serde_json::from_slice(bytes)?)
    }

    pub fn size(&self) -> [u32; 2] {
        self.sheet.size
    }
    pub fn index(&self) -> usize {
        self.sheet.index
    }
    pub(crate) fn style(&self) -> Style {
        self.sheet.style
    }
    pub(crate) fn layers(&self) -> &[Layer] {
        &self.sheet.layers
    }

    pub(crate) fn check_size(size: [u32; 2]) -> Result<()> {
        ensure!(!size.contains(&0), "empty planar target");
        Ok(())
    }

    fn admit(mut sheet: Sheet) -> Result<Self> {
        Self::check_size(sheet.size)?;
        ensure!(!sheet.layers.is_empty(), "empty print");
        let half = Vec2::from(sheet.size.map(|n| n as f32 * 0.5));
        for layer in &mut sheet.layers {
            layer.reach = layer.check(Vec2::from(layer.center), 0., half)?;
        }
        Ok(Self {
            sheet,
            motion: Default::default(),
        })
    }

    /// Same original indices, byte addresses and default lottery as select().
    pub fn select(
        seed: u64,
        size: [u32; 2],
        variant: Option<usize>,
        plan: Option<&PlanarPlan>,
    ) -> Result<Selection<(), Self>> {
        Self::check_size(size)?;
        let mut pool = Vec::new();
        let mut trials = Vec::new();
        for (index, key) in keys(seed, variants(variant)?) {
            let root = Field {
                key,
                address: String::new(),
                center: Vec2::ZERO,
                radius: size[0].min(size[1]) as f32 * 0.46,
                axis: if plan.is_some() {
                    root_axis(&key)
                } else {
                    Vec2::from_angle(f32::from(key[2]) * PI / 128.)
                },
            };
            let mut layers = Vec::new();
            let result = root.grow(&mut layers, plan).and_then(|_| {
                Self::admit(Sheet {
                    size,
                    index,
                    layers,
                    style: if key[1] & 1 == 0 {
                        Style::Frost
                    } else {
                        Style::Amber
                    },
                })
            });
            trials.push(
                result
                    .map(|print| pool.push(print))
                    .map_err(|e| format!("{e:#}")),
            );
            if pool.len() == POOL_SIZE {
                break;
            }
        }
        if pool.is_empty() {
            let first = trials[0].as_ref().unwrap_err();
            if let Some(index) = variant {
                bail!("seed {seed} variant {index} rejected: {first}");
            }
            bail!("seed {seed} exhausted {} variants: {first}", trials.len());
        }
        Ok(Selection {
            winner: pool.swap_remove(default_slot(seed, pool.len())),
            trials,
        })
    }
}

impl Layer {
    pub(crate) fn check(&self, center: Vec2, angle: f32, half: Vec2) -> Result<f32> {
        let radius = self.radius;
        ensure!(radius > 0., "invalid radius at /{}", self.address);
        if self.cover {
            ensure!(
                radius + 1. <= (half - center.abs()).min_element(),
                "clipped cover at /{}",
                self.address
            );
        }
        let check = |drawing, px| {
            mesh::validate_planar(drawing, px, center, angle, half)
                .with_context(|| format!("layer /{}", self.address))
        };
        let mut reach = check(&self.drawing, radius)?;
        if self.cover {
            reach = reach.max(radius + 1.);
        }
        if let Some(detail) = &self.detail {
            reach = reach.max(check(detail, mesh::interior(radius, self.drawing.border))?);
        }
        Ok(reach)
    }
}

/// A directed region inside a completed boundary. All positions below are
/// relative to it. Siblings draw their own bytes from their stable address.
struct Field {
    key: [u8; 32],
    address: String,
    center: Vec2,
    radius: f32,
    axis: Vec2,
}

impl Field {
    fn child(&self, id: &str, at: Vec2, radius: f32, axis: Vec2) -> Self {
        Self {
            key: *child_key(&self.key, id).as_bytes(),
            address: child_path(&self.address, id),
            center: self.center + at * self.radius,
            radius: self.radius * radius,
            axis,
        }
    }

    fn width(&self, fraction: f32) -> f32 {
        (self.radius * fraction).max(0.85)
    }

    fn seal(&self, i: usize) -> &'static str {
        mesh::SEALS[self.key[i] as usize % mesh::SEALS.len()]
    }

    fn paint(
        &self,
        out: &mut Vec<Layer>,
        cover: bool,
        base: Value,
        detail: Option<Value>,
    ) -> Result<()> {
        let mut drawing: Drawing = serde_json::from_value(base)?;
        let px = mesh::interior(self.radius, drawing.border);
        for region in &mut drawing.regions {
            if region.reverse {
                let n = mesh::planar_seal_count(region, px);
                region.seals = (0..n).map(|i| self.seal(12 + i).to_owned()).collect();
            }
        }
        out.push(Layer {
            address: self.address.clone(),
            center: self.center.into(),
            radius: self.radius,
            reach: 0.,
            cover: cover || !self.address.is_empty(),
            drawing,
            detail: detail.map(serde_json::from_value).transpose()?,
        });
        Ok(())
    }

    // Successive circles tangent to a vertex and to their predecessor
    // contract by (1 - sin(half angle)) / (1 + sin(half angle)).
    fn corners(&self, axis: Vec2, tips: [Vec2; 2], strokes: &mut Vec<Value>) -> Vec<Value> {
        let mut eyes = Vec::new();
        let count = 2 + self.key[8] % 5;
        for tip in tips {
            let (center, _, r) = cell(axis, tip);
            for vertex in [-axis, axis.rotate(tip), axis] {
                let d = vertex.distance(center);
                let ratio = (d - r) / (d + r);
                let mut scale = ratio;
                for _ in 0..count {
                    if r * scale * self.radius <= 6. {
                        break;
                    }
                    let p = vertex.lerp(center, scale);
                    let radius = r * scale * 0.81;
                    if radius * self.radius > 12. {
                        let mut mark = star(p, vertex - center, radius * 0.84, 4, 0.44);
                        mark["width"] = self.width(0.003).into();
                        strokes.push(mark);
                    }
                    eyes.push(offset_circle(p, radius));
                    scale *= ratio;
                }
            }
        }
        eyes
    }

    fn grow(&self, out: &mut Vec<Layer>, plan: Option<&PlanarPlan>) -> Result<()> {
        let k = self.key;
        let auto;
        let plan = if let Some(plan) = plan {
            plan
        } else {
            auto = match k[0] % 4 {
                0 => PlanarPlan::Frame {
                    frame: 3 + k[3] % 5,
                },
                1 => PlanarPlan::Knot {
                    knot: 3 + 2 * (k[3] % 3),
                },
                2 => PlanarPlan::Shared(Composition::Split {
                    chord_deg: None,
                    links: vec![],
                    tip: None,
                    bottom: None,
                    north: None,
                    south: None,
                }),
                _ => PlanarPlan::Shared(Composition::Rail {
                    links: vec![],
                    sweep: None,
                    start: None,
                    relay: None,
                    end: None,
                }),
            };
            &auto
        };
        match plan {
            PlanarPlan::Frame { frame } => self.frames(out, *frame),
            PlanarPlan::Knot { knot } => self.knot(out, *knot),
            PlanarPlan::Shared(plan) => self.shared(out, plan),
        }
    }

    fn shared(&self, out: &mut Vec<Layer>, plan: &Composition) -> Result<()> {
        let k = &self.key;
        match plan {
            Composition::Split {
                chord_deg,
                tip,
                bottom,
                north,
                south,
                links,
            } => {
                ensure!(links.is_empty(), "spatial links are not planar strokes");
                let (axis, tips) = split_frame(k, self.axis, *chord_deg, *tip, *bottom)?;
                let walls = wall(axis, tips);
                let mut hatching = Vec::new();
                for tip in tips {
                    let (at, _, _) = cell(axis, tip);
                    let corners = [-axis, axis.rotate(tip), axis, -axis];
                    // Parallel insets end at the common chord instead of repainting it.
                    let count = (self.radius / 42.).min(16.) as usize;
                    for i in 1..=count {
                        let t = 0.22 * i as f32 / count as f32;
                        hatching.push(line(&corners.map(|p| p.lerp(at, t)), self.width(0.002)));
                    }
                }
                let mut eyes = self.corners(axis, tips, &mut hatching);
                for tip in tips {
                    let (at, _, r) = cell(axis, tip);
                    eyes.push(offset_circle(at, r));
                }
                self.paint(
                    out,
                    false,
                    json!({"paths":[line(&walls,self.width(0.015)),
                    line(&[-axis,axis],self.width(0.009))],"regions":eyes}),
                    (!hatching.is_empty()).then(|| json!({"paths":hatching,"intensity":0.68})),
                )?;
                for ((id, plan), tip) in [("north", north), ("south", south)].into_iter().zip(tips)
                {
                    let (at, heading, radius) = cell(axis, tip);
                    self.child(id, at, radius, heading)
                        .fill(out, plan.as_deref())?;
                }
                Ok(())
            }
            Composition::Rail {
                links,
                sweep,
                start,
                relay,
                end,
            } => {
                ensure!(links.is_empty(), "spatial links are not planar strokes");
                let (_, _, radius, points) = rail_frame(k, self.axis, *sweep)?;
                let mut arc = line(&points, self.width(0.015));
                arc["seal"] = self.seal(10).into();
                let mut tracks = Vec::new();
                for scale in [0.90, 0.94, 1.06] {
                    tracks.push(line(
                        &points.iter().map(|p| p * scale).collect::<Vec<_>>(),
                        self.width(0.003),
                    ));
                }
                if self.radius > 90. {
                    for (i, &p) in points.iter().enumerate() {
                        let inner = if i % 5 == 0 { 0.90 } else { 0.94 };
                        tracks.push(line(&[p * inner, p * 0.98], self.width(0.002)));
                    }
                }
                // A displaced aperture thickens the band opposite the
                // opening, leaving the interior visible on the open side.
                let mut moon = circle(radius * 0.86);
                moon["cut"] =
                    offset_circle(self.axis * radius * 0.35, radius * 0.76)["outer"].take();
                moon["reverse"] = true.into();
                self.paint(
                    out,
                    false,
                    json!({"paths":[arc],"regions":[moon]}),
                    Some(json!({"paths":tracks})),
                )?;
                let seats = rail_seats(radius, &points);
                for (i, (name, plan)) in [
                    ("start", start.as_deref()),
                    ("traveller", None),
                    ("relay", relay.as_deref()),
                    ("end", end.as_deref()),
                ]
                .into_iter()
                .enumerate()
                {
                    let (at, room) = seats[i];
                    let r = room * [0.98, 0.23, 0.74, 0.54][i];
                    self.child(name, at, r, -at.normalize().perp())
                        .fill(out, plan)?;
                }
                // The open sector remains empty. Size the core to the inside
                // edge of the largest seat, not to the length of the arc.
                self.child("hub", Vec2::ZERO, (2. * radius - 1.) * 0.86, self.axis)
                    .dial(out)
            }
            Composition::Blank => self.paint(out, true, json!({"regions":[circle(0.9)]}), None),
            Composition::Insert => self.dial(out),
            Composition::Local => self.grow(out, None),
            _ => bail!("expected planar frame, knot, split, rail, blank, local or insert"),
        }
    }

    fn fill(&self, out: &mut Vec<Layer>, plan: Option<&Composition>) -> Result<()> {
        ensure!(
            self.radius >= 3.,
            "{}: less than 3 px for a rim",
            self.address
        );
        if let Some(plan) = plan {
            return self.shared(out, plan);
        }
        if self.radius > 100. && self.key[4] & 1 == 0 {
            self.grow(out, None)
        } else {
            self.dial(out)
        }
    }

    // Two rotated polygons partition the outer strip into congruent tips.
    // The incircle of each tip is tangent to two sides and the opposite wall.
    fn frames(&self, out: &mut Vec<Layer>, n: u8) -> Result<()> {
        ensure!(n >= 3, "frame requires at least three sides");
        let half = PI / f32::from(n);
        let vertex = 0.94;
        let apothem = vertex * half.cos();
        let r = (vertex - apothem) / (1. + 1. / half.cos());
        let w = self.width(0.016);
        ensure!(
            r * self.radius > w + 1.,
            "frame cell too narrow for its walls"
        );
        let angle = self.axis.to_angle();
        let frame = |a: f32, scale, width| {
            path(json!({"polygon":{"sides":n}}), scale, a.to_degrees(), width)
        };
        let mut second = frame(angle + half, vertex, w);
        second["weave"] = json!({"with":0,"gap":(w+1.5)/self.radius/half.sin()});
        let mut edges = Vec::new();
        for a in [angle, angle + half] {
            edges.push(frame(a, vertex - 0.036, self.width(0.003)));
        }
        let ring = apothem * 0.97;
        if self.radius > 115. {
            edges.push(path(
                json!({"ticks":{"count":(n*(240/n/5)*5),"major":5,"inner":0.92}}),
                ring,
                angle.to_degrees(),
                self.width(0.003),
            ));
        }
        self.paint(
            out,
            false,
            json!({"paths":[frame(angle,vertex,w),second]}),
            Some(json!({"paths":edges,"regions":[circle(ring)]})),
        )?;
        for i in 0..2 * u16::from(n) {
            let axis = Vec2::from_angle(angle + f32::from(i) * half);
            let at = axis * (apothem + r);
            self.child(&i.to_string(), at, r * 0.87, axis).dial(out)?;
        }
        self.child("heart", Vec2::ZERO, apothem * 0.88, self.axis.perp())
            .fill(out, None)
    }

    fn knot(&self, out: &mut Vec<Layer>, n: u8) -> Result<()> {
        ensure!(
            (3..=31).contains(&n) && n % 2 == 1,
            "knot needs 3..31 odd lobes"
        );
        let inner = 0.30 + f32::from(self.key[6]) * 0.00085;
        let angle = self.axis.to_angle();
        let scale = 0.96;
        let w = self.width(0.025);
        // Adjacent crossings share the chord between their waist points.
        let waist = (1. + inner) * 0.5;
        let clearance = (1.3 * w + 1.5) / self.radius;
        ensure!(
            clearance < scale * waist * (PI / f32::from(n)).sin(),
            "knot underpasses would merge"
        );
        // At the waist the two tangents have opposite radial slopes (dr/dθ)/r.
        // Project the pen and its clearance onto the lower strand. Admission
        // checks the resulting tips against the actual sampled curve.
        let slope = f32::from(n) * (1. - inner) / (2. * (1. + inner));
        let sin = 2. * slope / (1. + slope * slope);
        let gap = clearance / sin;
        let band = path(
            json!({"knot":{"lobes":n,"inner":inner,"gap":gap}}),
            scale,
            angle.to_degrees(),
            w,
        );
        // Align points with the lobe centres. Crossing at the waist would
        // cut both visits of the same strand at its own underpass.
        let star = path(
            json!({"star":{"tips":n,"inner":inner+0.04}}),
            0.98,
            angle.to_degrees() + 180. / f32::from(n),
            self.width(0.009),
        );
        let mut detail = Vec::new();
        let count = (self.radius / 70.).clamp(1., 6.) as usize;
        for j in 0..count {
            let t = j as f32 / count as f32;
            detail.push(path(
                json!({"arches":{"lobes":n,"inner":inner+0.06,"shoulder":0.42+0.34*t}}),
                0.92 - 0.15 * t,
                angle.to_degrees(),
                self.width(0.002),
            ));
        }
        detail.push(path(
            json!({"polygon":{"sides":n}}),
            waist,
            angle.to_degrees(),
            self.width(0.004),
        ));
        self.paint(
            out,
            false,
            json!({"paths":[band,star]}),
            Some(json!({"paths":detail,"intensity":0.77})),
        )?;
        // The two radii at a given azimuth sum to (1 + inner) * scale.
        // The broad ends contain the satellites, the waist carries no marks.
        for i in 0..n {
            let axis = Vec2::from_angle(angle + (1. + 2. * f32::from(i)) * PI / f32::from(n));
            let r = (0.41 * (1. - inner)).min(0.77 / f32::from(n));
            self.child(&i.to_string(), axis * (0.57 + 0.34 * inner), r, axis)
                .dial(out)?;
        }
        self.child("eye", Vec2::ZERO, scale * inner * 0.88, self.axis)
            .fill(out, None)
    }

    // A seal, a hollow eccentric annulus and a fine band share the same
    // boundary. The gap between the annulus and script is deliberately bare.
    fn dial(&self, out: &mut Vec<Layer>) -> Result<()> {
        let k = self.key;
        let border = self.radius >= 112.;
        let px = mesh::interior(self.radius, border);
        if px < 17. {
            return self.paint(
                out,
                true,
                json!({"regions":[{"outer":{"radius":0.62},
                "fill": if k[1]&1 == 0 {1.} else {0.}}]}),
                None,
            );
        }
        let angle = self.axis.to_angle().to_degrees();
        let count = 3 + k[3] % 6;
        let mut paths = vec![path(
            json!({"polygon":{"sides":count}}),
            0.92,
            angle,
            self.width(0.009),
        )];
        let mut detail = Vec::new();
        if px > 36. {
            let count = 5 * ((px * 0.25).min(48.) as u8);
            detail.push(path(
                json!({"ticks":{"count":count,"major":5,"inner":0.9}}),
                0.97,
                angle,
                self.width(0.003),
            ));
        }
        let mut regions = vec![circle(0.98)];
        if k[5] & 1 == 0 && px >= 45. {
            let offset = self.axis * (0.14 + 0.0005 * f32::from(k[7]));
            let mut moon = circle(0.78);
            moon["cut"] = offset_circle(offset, 0.49)["outer"].take();
            moon["reverse"] = true.into();
            regions.push(moon);
            paths[0]["behind"] = json!([1]);
            let mut ink = star(offset, self.axis, 0.41, count, 0.52);
            ink["width"] = self.width(0.01).into();
            if px > 63. {
                ink["seal"] = self.seal(9).into();
            }
            paths.push(ink);
        } else {
            let mut ink = star(Vec2::ZERO, self.axis, 0.79, count, 0.47);
            ink["width"] = self.width(0.014).into();
            if px > 35. {
                ink["seal"] = self.seal(9).into();
            }
            paths.push(ink);
            regions.push(circle(0.34));
            if px > 48. {
                let repeats = (px / 33.).min(7.) as usize;
                for i in 0..repeats {
                    let t = i as f32 / repeats as f32;
                    detail.push(path(
                        json!({"arches":{"lobes":count,"inner":0.45,"shoulder":0.54+t*0.38}}),
                        0.87 - t * 0.18,
                        angle + 180. / f32::from(count),
                        self.width(0.004),
                    ));
                }
            }
        }
        self.paint(
            out,
            true,
            json!({"paths":paths,"regions":regions,"border":border}),
            (!detail.is_empty()).then(|| json!({"paths":detail,"intensity":0.75})),
        )
    }
}
