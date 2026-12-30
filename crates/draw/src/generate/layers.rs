//! Each operator owns its boundary and passes an inscribed unit frame to
//! the requested seats. Only ordinary local drawings and relations are saved.
use super::composition::{insert, line, mount, score};
use crate::geometry::spiral;
use anyhow::{Result, ensure};
use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Static construction input. Omitted children leave a seat for the dresser.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Composition {
    /// The existing seed-selected dial or strand.
    Insert,
    Split {
        /// Upper vertex in the chord frame, before rotation.
        tip: Option<[f32; 2]>,
        north: Option<Box<Self>>,
        south: Option<Box<Self>>,
    },
    Rail {
        /// Signed angle in degrees. The unoccupied sector faces the parent opening.
        sweep: Option<f32>,
        start: Option<Box<Self>>,
        relay: Option<Box<Self>>,
        end: Option<Box<Self>>,
    },
}

impl Composition {
    pub(super) fn seeded(k: &[u8; 32]) -> Self {
        let split = || {
            Box::new(Self::Split {
                tip: None,
                north: None,
                south: None,
            })
        };
        let rail = || {
            Box::new(Self::Rail {
                sweep: None,
                start: None,
                relay: None,
                end: None,
            })
        };
        let first = k[4] & 1 == 0;
        if k[0] & 16 == 0 {
            let paired = k[3] & 1 != 0;
            let cell = |along| {
                if !paired && along {
                    rail()
                } else {
                    Box::new(Self::Insert)
                }
            };
            Self::Split {
                tip: None,
                north: Some(cell(first)),
                south: Some(cell(!first)),
            }
        } else {
            Self::Rail {
                sweep: None,
                start: first.then(split),
                relay: (!first).then(split),
                end: None,
            }
        }
    }

    pub(super) fn build(&self, k: &[u8; 32]) -> Result<(&'static str, Value)> {
        let axis = Vec2::from_angle((f32::from(k[2]) / 255. - 0.5) * 1.2);
        self.layer(k, axis)
    }

    fn layer(&self, k: &[u8; 32], axis: Vec2) -> Result<(&'static str, Value)> {
        match self {
            Self::Insert => Ok(("insert", insert(k))),
            Self::Split { tip, north, south } => {
                let top = Vec2::new((f32::from(k[5]) / 255. - 0.5) * 1.1, 0.8);
                // A mirrored pair shares the original draw, not subsequent tip edits.
                let bottom = if k[3] & 1 != 0 {
                    -top
                } else {
                    Vec2::new(f32::from(k[6]) / 255. - 0.5, -0.62)
                };
                let top = tip.map(Vec2::from).unwrap_or(top);
                ensure!(
                    top.y > 0. && top.length_squared() <= 1.,
                    "split tip must lie in the upper unit half-disc"
                );
                let wall = [-axis, axis.rotate(top), axis, axis.rotate(bottom), -axis];
                let mut layout = score(vec![], vec![line(&wall, 4.), line(&[-axis, axis], 3.)]);
                for (id, point, plan) in [("north", top, north), ("south", bottom, south)] {
                    // Compute the incircle before rotating so mirrored radii agree exactly.
                    let x = Vec2::X.distance(point);
                    let y = Vec2::NEG_X.distance(point);
                    let perimeter = x + y + 2.;
                    let center = (Vec2::X * (y - x) + point * 2.) / perimeter;
                    let radius = 2. * point.y.abs() / perimeter;
                    let heading = axis.rotate((point - center).normalize());
                    mount(
                        &mut layout,
                        id,
                        axis.rotate(center),
                        radius,
                        0.,
                        child(k, id, plan, heading)?,
                    );
                }
                layout["relations"] = json!([
                    {"cell":{"seat":"north","walls":[[0,0],[0,1],[1,0]]}},
                    {"cell":{"seat":"south","walls":[[0,2],[0,3],[1,0]]}}
                ]);
                Ok(("split", layout))
            }
            Self::Rail {
                sweep,
                start,
                relay,
                end,
            } => {
                let sweep = sweep.unwrap_or(175. + f32::from(k[7]) * 0.44);
                ensure!(
                    sweep.abs() > 0. && sweep.abs() < 360.,
                    "expected an open arc with 0 < |sweep| < 360 degrees"
                );
                let angle = axis.to_angle().to_degrees() + 180. - sweep * 0.5;
                let radius = 0.61 + f32::from(k[8]) * 0.0004;
                let at = spiral(Vec2::ZERO, angle, sweep, [radius; 2]);
                let points: Vec<_> = (0..=120).map(|i| at(i as f32 / 120.)).collect();
                let mut layout = score(vec![], vec![line(&points, 3.)]);
                let seats = ["start", "traveller", "relay", "end"];
                let anchors = [points[0], points[40], points[80], points[120]];
                for (i, plan) in [start, &None, relay, end].into_iter().enumerate() {
                    let point = anchors[i];
                    // Spend at most half the distance to any neighbor, including
                    // the other end across the gap, and stay inside the mount.
                    let room = anchors
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != i)
                        .map(|(_, q)| point.distance(*q) * 0.5)
                        .fold(1. - radius, f32::min);
                    let weight = if plan.is_some() {
                        0.94
                    } else {
                        [0.68, 0.12, 0.58, 0.42][i]
                    };
                    let seat = mount(
                        &mut layout,
                        seats[i],
                        point,
                        room * weight,
                        0.,
                        child(k, seats[i], plan, -point.normalize().perp())?,
                    );
                    if i == 1 {
                        seat["face"] = json!("dot");
                    }
                }
                layout["relations"] = json!([{"on_arc":{"seats":seats,"path":0,
                    "hub":[0,0],"radius":radius,"start":angle,"sweep":sweep}}]);
                Ok(("rail", layout))
            }
        }
    }
}

// A branch draws from its address, independent of edits or draws elsewhere.
// Repeated inserts share the parent’s material selection.
fn child(
    k: &[u8; 32],
    id: &str,
    plan: &Option<Box<Composition>>,
    direction: Vec2,
) -> Result<Option<Value>> {
    let Some(plan) = plan.as_deref() else {
        return Ok(None);
    };
    if matches!(plan, Composition::Insert) {
        return Ok(Some(insert(k)));
    }
    let key = blake3::Hasher::new()
        .update(&k[2..])
        .update(id.as_bytes())
        .finalize();
    Ok(Some(plan.layer(key.as_bytes(), direction)?.1))
}
