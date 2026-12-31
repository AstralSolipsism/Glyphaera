//! A ruled surface from a pole to a tapered helix. The radius budget,
//! local frames and socket graph are determined before any ink is drawn.
use super::{
    Attempt, Composition, Frame, Region, Reservation, Scope, Trace, circle, line, score, socket,
};
use crate::{
    Camera, Formation, POSTER_SIZE, Playback,
    generate::{
        composition::{path, plane, polygon},
        node_id, quality,
    },
};
use anyhow::{Result, ensure};
use bevy::math::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spatial {
    /// Inclusive, in traversal order. Equal endpoints mean one fixed view.
    pub yaw_deg: [f32; 2],
    pub spine: Option<Spine>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spine {
    pub count: u8,
    pub sweep_deg: f32,
    /// Axial distance from the first rim seat to the last.
    pub rise: f32,
    /// Height of the pole above the midpoint of the rim.
    pub apex: f32,
    pub incline_deg: f32,
}

impl Spatial {
    pub(in crate::generate) fn validate(self) -> Result<()> {
        ensure!(
            self.yaw_deg.iter().all(|x| (-180.0..=180.).contains(x)),
            "yaw outside ±180°"
        );
        if let Some(s) = self.spine {
            ensure!(
                (3..=8).contains(&s.count)
                    && (120.0..=360.).contains(&s.sweep_deg)
                    && s.rise.abs() <= 1.2
                    && s.apex.abs() <= 0.6
                    && s.incline_deg.abs() <= 90.,
                "invalid spatial spine"
            );
        }
        Ok(())
    }

    pub(crate) fn angles(self) -> impl Iterator<Item = f32> {
        let [start, end] = self.yaw_deg;
        let n = (end - start).abs().ceil() as u32;
        (0..=n).map(move |i| {
            let yaw = if i == n {
                end
            } else {
                start + (end - start) * (i as f32 / n as f32)
            };
            yaw.to_radians()
        })
    }

    /// Check an existing still without refitting or choosing a different variant.
    pub fn inspect(self, score: &Formation) -> Result<()> {
        self.validate()?;
        ensure!(
            score.playback() == Playback::Static,
            "expected static formation"
        );
        quality::inspect_with(score, Some(self), |_, _| {}).map_err(anyhow::Error::msg)?;
        Ok(())
    }

    /// Keep this observation interval for all future actions, including
    /// replacements and mid-flight redirects on the saved layout.
    pub fn scene(self, score: &Formation) -> Result<crate::Scene> {
        self.inspect(score)?;
        let mut scene = crate::Scene::from_formation(score);
        scene.0.world_mut().resource_mut::<crate::Frame>().spatial = Some(self);
        scene.0.update();
        Ok(scene)
    }

    pub(in crate::generate) fn construct(
        self,
        key: &[u8; 32],
        trace: &mut Trace,
        reservations: &mut Vec<Reservation>,
        mut record: Option<&mut Attempt>,
    ) -> Result<(&'static str, Value)> {
        let spine = self.spine.unwrap_or_else(|| Spine::seeded(key));
        let start = f32::from(key[3]) * TAU / 256.;
        let name = if spine.closed() {
            "crown"
        } else if spine.rise == 0. {
            "fan"
        } else {
            "helix"
        };
        if let Some(r) = &mut record {
            r.origin = "spatial";
            r.planning.push(json!({"spine":spine,"start_rad":start}));
        }
        trace.regions.push(Region {
            available: &["crown", "fan", "helix"],
            ..Region::root(name)
        });
        let mut layout = spine.guides(start);
        layout["playback"] = json!(Playback::Static);
        layout["yaw_deg"] = self.yaw_deg[0].into();
        let nodes = spine.nodes(start);
        let mut base = Formation::deserialize(&layout)?.initial_pose();
        let cameras: Vec<_> = self
            .angles()
            .map(|yaw| {
                base.yaw = yaw;
                Camera::new(&base, POSTER_SIZE).mounted(base.rings[0])
            })
            .collect();
        let size = Vec2::from(POSTER_SIZE.map(|x| x as f32));

        for (i, &(center, normal)) in nodes.iter().enumerate() {
            let distance = |j: usize| center.distance(nodes[j].0);
            let room = (0..nodes.len())
                .filter(|&j| j != i)
                .map(distance)
                .fold(f32::INFINITY, f32::min);
            let id = node_id(i);
            let mut plan = (i == 0).then(|| Box::new(spine.focus(key[7])));
            let (radius, arm) = if i == 0 {
                // A divided pole needs room for its inscribed independent seat.
                let share = if matches!(plan.as_deref(), Some(Composition::Split { .. })) {
                    0.5
                } else {
                    0.43
                };
                ((share * room).min(0.44), nodes[1].0 - center)
            } else {
                // Each new seat joins the nearest earlier mount in 3D.
                let j = (0..i)
                    .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
                    .unwrap();
                layout["links"]
                    .as_array_mut()
                    .unwrap()
                    .push(socket(&node_id(j), &id, 1));
                let share = 0.21 + 0.14 * f32::from(key[8 + i]) / 255.;
                ((share * room).min(0.26), nodes[j].0 - center)
            };
            // Fold the +Z face onto the surface normal. Express the incoming
            // strut in that face before passing its direction to the engraver.
            let axis = Vec3::Z.cross(normal).try_normalize().unwrap_or(Vec3::X);
            let fold = normal.z.clamp(-1., 1.).acos();
            let rotation = Quat::from_axis_angle(axis, fold);
            let face = rig::Disc {
                center,
                rotation,
                ..base.rings[0]
            };
            // Budget each branch at its own smallest resting projection.
            let pixels = cameras
                .iter()
                .map(|c| c.mounted(face).pixel_radius(size))
                .fold(f32::INFINITY, f32::min);
            let mut frame = Frame {
                key,
                trace: Some(trace),
                reservations,
                record: record.as_deref_mut(),
                cache: None,
                scope: Scope::Disc,
                path: "",
                pixels,
            };
            let heading = (rotation.inverse() * arm).truncate().normalize_or(Vec2::X);
            frame.place(
                &mut layout,
                &id,
                center.truncate(),
                heading,
                [radius; 2],
                &mut plan,
            )?;
            let seat = &mut layout["children"][i];
            seat["offset"][2] = center.z.into();
            seat["axis_deg"] = axis.truncate().to_angle().to_degrees().into();
            seat["fold_deg"] = fold.to_degrees().into();
            if i == 0 {
                seat["focus"] = 0.42.into();
            } else if matches!(plan.as_deref(), Some(Composition::Blank)) {
                // Keep the socket on the outer wall, leaving the axis clear.
                seat["face"] = json!({"annulus":{"inner":0.78}});
            }
        }
        Ok((name, layout))
    }
}

impl Spine {
    fn seeded(k: &[u8; 32]) -> Self {
        let family = k[2] % 3;
        let signed = |x: u8, min: f32, span: f32| {
            (min + span * f32::from(x >> 1) / 127.).copysign(if x & 1 == 0 { 1. } else { -1. })
        };
        Self {
            count: 3 + k[4] % 6,
            sweep_deg: if family == 0 {
                360.
            } else {
                136. + f32::from(k[5] % 187)
            },
            rise: if family == 2 {
                signed(k[6], 0.56, 0.54)
            } else {
                0.
            },
            apex: signed(k[17], 0.21, 0.26),
            incline_deg: signed(k[18], 11., 27.),
        }
    }

    fn focus(self, draw: u8) -> Composition {
        match draw % 4 {
            0 => Composition::Local,
            1 => Composition::Imprint {
                sectors: self.count,
                gap: (!self.closed()).then_some(0),
            },
            2 => Composition::Insert,
            _ => Composition::Split {
                chord_deg: None,
                links: vec![],
                tip: Some([0., 1.]),
                bottom: None,
                north: Some(Box::new(Composition::Insert)),
                south: None,
            },
        }
    }

    fn closed(self) -> bool {
        self.sweep_deg == 360. && self.rise == 0.
    }

    fn nodes(self, start: f32) -> Vec<(Vec3, Vec3)> {
        let pole = Vec3::Z * self.apex;
        // Keep the slant length from the pole to the equator constant.
        let equator = (0.85_f32.powi(2) - self.apex.powi(2)).sqrt();
        let sweep = self.sweep_deg.to_radians();
        let intervals = self.count - u8::from(!self.closed());
        let mut nodes = vec![(pole, Vec3::Z)];
        for i in 0..self.count {
            let t = f32::from(i) / f32::from(intervals);
            let axis = Vec2::from_angle(start + sweep * t);
            let z = (t - 0.5) * self.rise;
            // The helix narrows toward the positive end of the axis.
            let radial = axis * (equator - 0.24 * z);
            let at = radial.extend(z);
            let tangent = (radial.perp() * sweep - axis * (0.24 * self.rise)).extend(self.rise);
            nodes.push((at, (at - pole).cross(tangent).normalize()));
        }
        nodes
    }

    fn guides(self, start: f32) -> Value {
        let mut layout = if self.closed() {
            // Concentric, unequal great circles leave the common diameter clear.
            let mut shell = score(vec![circle(1.)], vec![]);
            let cross = plane(
                json!({"regions":[circle(0.88)]}),
                self.incline_deg + 90.,
                0.,
            );
            shell["rings"].as_array_mut().unwrap().push(cross);
            shell["relations"] = json!([{"orthogonal_rims":["base","meridian"]}]);
            shell
        } else {
            let points =
                crate::geometry::spiral(Vec2::ZERO, start.to_degrees(), self.sweep_deg, [0.98; 2]);
            let curve: Vec<_> = (0..=96).map(|i| points(i as f32 / 96.)).collect();
            score(vec![], vec![line(&curve, 2.)])
        };
        layout["rings"][0]["fold_deg"] = self.incline_deg.into();
        // Carry the graduation dial between the pole and the equator.
        let tracery = if self.closed() {
            json!({"arches":{"lobes":self.count,"inner":0.52,"shoulder":0.85}})
        } else if self.rise == 0. {
            json!({"star":{"tips":self.count*2,"inner":0.62}})
        } else {
            json!({"hypotrochoid":{"lobes":self.count,"reach":1. + self.rise.abs()}})
        };
        let mut dial = plane(
            json!({
                "regions":[circle(1.),circle(0.93),circle(0.54)],
                "border":true,
                "paths":[polygon(self.count,0.96,start.to_degrees()),
                    path(json!({"ticks":{"count":self.count*16,"major":4,"inner":0.85}}),0.93,start.to_degrees(),1.6),
                    path(tracery,0.9,start.to_degrees(),2.)]
            }),
            self.incline_deg * 0.5 + self.rise * 24.,
            0.,
        );
        dial["radius"] = 0.64.into();
        dial["depth"] = (self.apex * 0.5).into();
        layout["rings"].as_array_mut().unwrap().push(dial);
        layout
    }
}
