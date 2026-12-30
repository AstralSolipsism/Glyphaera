//! Each operator owns its boundary and passes an inscribed unit frame to
//! the requested seats. Only ordinary local drawings and relations are saved.
use super::composition::{insert, line, mount, score};
use crate::{POSTER_SIZE, geometry::spiral, mesh::MIN_INSTANCE_RADIUS_PX};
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
    /// A drawing chosen from this seat's own stream.
    Local,
    /// Reserve the plate without a drawing or a seal.
    Blank,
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
    fn seeded(k: &[u8; 32]) -> Self {
        if k[0] & 16 == 0 {
            Self::Split {
                tip: None,
                north: None,
                south: None,
            }
        } else {
            Self::Rail {
                sweep: None,
                start: None,
                relay: None,
                end: None,
            }
        }
    }

    fn occupant(k: &[u8; 32], pixels: f32) -> Option<Box<Self>> {
        // Draw within the available radius. Tight seats stop more often,
        // and below the renderer's minimum they can only be bare or sealed.
        if pixels * f32::from(k[1]) / 256. < MIN_INSTANCE_RADIUS_PX {
            return (k[0] & 1 != 0).then(|| Box::new(Self::Blank));
        }
        Some(Box::new(match k[0] & 3 {
            0 => Self::Insert,
            1 => Self::Local,
            _ => Self::seeded(k),
        }))
    }

    fn layer(&mut self, frame: Frame, axis: Vec2) -> Result<(&'static str, Value)> {
        let k = frame.key;
        match self {
            Self::Insert => Ok(("insert", insert(k))),
            Self::Local => Ok(("local", super::local(k[3] % 8, 4 + k[4] % 6, false))),
            Self::Blank => anyhow::bail!("blank requires a parent seat"),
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
                    frame.place(
                        &mut layout,
                        id,
                        axis.rotate(center),
                        heading,
                        [radius; 2],
                        plan,
                    )?;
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
                for (i, plan) in [Some(start), None, Some(relay), Some(end)]
                    .into_iter()
                    .enumerate()
                {
                    let point = anchors[i];
                    // Spend at most half the distance to any neighbor, including
                    // the other end across the gap, and stay inside the mount.
                    let room = anchors
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != i)
                        .map(|(_, q)| point.distance(*q) * 0.5)
                        .fold(1. - radius, f32::min);
                    let bare = room * [0.68, 0.12, 0.58, 0.42][i];
                    if let Some(plan) = plan {
                        frame.place(
                            &mut layout,
                            seats[i],
                            point,
                            -point.normalize().perp(),
                            [room * 0.94, bare],
                            plan,
                        )?;
                    } else {
                        mount(&mut layout, seats[i], point, bare, 0., None)["face"] = json!("dot");
                    }
                }
                layout["relations"] = json!([{"on_arc":{"seats":seats,"path":0,
                    "hub":[0,0],"radius":radius,"start":angle,"sweep":sweep}}]);
                Ok(("rail", layout))
            }
        }
    }
}

struct Frame<'a> {
    key: &'a [u8; 32],
    // None when replaying an explicit tree, including all stops.
    pixels: Option<f32>,
}

pub(super) fn build(
    key: &[u8; 32],
    plan: &mut Option<Composition>,
) -> Result<(&'static str, Value)> {
    let axis = Vec2::from_angle((f32::from(key[2]) / 255. - 0.5) * 1.2);
    // Budget against the poster's half-height. The final camera projection
    // still has to pass readable, for both automatic and requested layers.
    let pixels = plan.is_none().then_some(POSTER_SIZE[1] as f32 * 0.5);
    plan.get_or_insert_with(|| Composition::seeded(key))
        .layer(Frame { key, pixels }, axis)
}

impl Frame<'_> {
    fn place(
        &self,
        layout: &mut Value,
        id: &str,
        center: Vec2,
        direction: Vec2,
        [full, bare]: [f32; 2],
        plan: &mut Option<Box<Composition>>,
    ) -> Result<()> {
        // Draw from the address, independent of edits or draws in other seats.
        let key = blake3::Hasher::new()
            .update(&self.key[2..])
            .update(id.as_bytes())
            .finalize();
        let child = Frame {
            key: key.as_bytes(),
            pixels: self.pixels.map(|size| size * full),
        };
        if let Some(px) = child.pixels {
            *plan = Composition::occupant(child.key, px);
        }
        let local = match plan.as_deref_mut() {
            None | Some(Composition::Blank) => None,
            // Repeated inserts share the parent's material selection.
            Some(Composition::Insert) => Some(insert(self.key)),
            Some(node) => Some(node.layer(child, direction)?.1),
        };
        let radius = if local.is_some() { full } else { bare };
        let seat = mount(layout, id, center, radius, 0., local);
        if matches!(plan.as_deref(), Some(Composition::Blank)) {
            seat["seal"] = Value::Null;
        }
        Ok(())
    }
}
