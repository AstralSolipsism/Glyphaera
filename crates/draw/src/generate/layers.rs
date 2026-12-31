//! Each operator owns its boundary and passes an inscribed unit frame to
//! the requested seats. Only ordinary local drawings and relations are saved.
mod band;
mod edit;
mod etch;
mod frieze;
mod gaps;
mod group;
mod inversion;
mod planning;
mod spatial;
pub use band::Sector;
pub(super) use edit::Cache;
pub use edit::Editor;
pub use frieze::Ornament;
use gaps::Flank;
pub(super) use group::reserve_cast;
pub use inversion::Inversion;
pub use spatial::{Spatial, Spine};

use super::{
    composition::{circle, insert, insert_at, line, mount, offset_circle, path, polygon, score},
    decisions::{self, Adjustment, Attempt},
    quality::{self, Mount, Shortfall},
};
use crate::{
    Camera, Formation, POSTER_SIZE, Playback, Pose,
    geometry::spiral,
    mesh::{MIN_INSTANCE_RADIUS_PX, MIN_SEAL_PX},
};
use anyhow::{Result, ensure};
use bevy::math::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

// Keep the clearance used by ordinary rail construction when refitting.
const RAIL_FILL: f32 = 0.94;

type Pair = [Option<Box<Composition>>; 2];

/// Static construction input. Omitted children leave a seat for the dresser.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Composition {
    /// Keep the seeded root plate distribution and specify only its bridges.
    Cluster { links: Vec<Value> },
    /// The seeded distribution with an editable drawing at each node.
    Group {
        links: Vec<Value>,
        seats: Vec<Option<Box<Self>>>,
        /// Fixed [x, y, radius] in the root plane. Unspecified mounts follow the seed.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        mounts: Vec<Option<[f32; 3]>>,
    },
    /// The existing seed-selected dial or strand.
    Insert,
    /// A drawing chosen from this seat's own stream.
    Local,
    /// Grow embedded marks within a single drawing. A gap keeps its angle.
    Imprint { sectors: u8, gap: Option<u8> },
    /// Spend at most this many strokes on the supporting plate itself.
    Etch { budget: u8 },
    /// Reserve the plate without a drawing or a seal.
    Blank,
    /// One radial sector per entry. A vacant sector keeps its angular address.
    Orbit {
        #[serde(default)]
        gaps: bool,
        #[serde(default)]
        mirror: bool,
        inset: Option<usize>,
        seats: Vec<Option<Box<Self>>>,
    },
    /// Two mounts per sector, from rim to hole. None opens the whole sector.
    Band {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inversion: Option<Inversion>,
        tiled: bool,
        hole: f32,
        rim: Vec<f32>,
        seats: Vec<Option<Pair>>,
    },
    /// Each sector supplies its own operator on the shared radial boundaries.
    Radial {
        #[serde(default)]
        gaps: bool,
        hole: f32,
        /// Omit for shared, seed-derived vertices. Supplied vertices are fixed.
        #[serde(default)]
        rim: Vec<f32>,
        sectors: Vec<Option<Sector>>,
    },
    /// Repeat the parent split in the incircle's own directed frame.
    Inherit {
        north: Option<Box<Self>>,
        south: Option<Box<Self>>,
    },
    Split {
        /// Rotate both halves around the center, in degrees.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chord_deg: Option<f32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        links: Vec<Value>,
        /// Upper vertex in the chord frame, before rotation.
        tip: Option<[f32; 2]>,
        /// Lower vertex, shared by all inheriting descendants.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bottom: Option<[f32; 2]>,
        north: Option<Box<Self>>,
        south: Option<Box<Self>>,
    },
    Rail {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        links: Vec<Value>,
        /// Signed angle in degrees. The unoccupied sector faces the parent opening.
        sweep: Option<f32>,
        start: Option<Box<Self>>,
        relay: Option<Box<Self>>,
        end: Option<Box<Self>>,
    },
}

fn socket(from: &str, to: &str, start: impl Serialize) -> Value {
    json!({"from":from,"to":to,"power":"always",
        "route":{"beam":{"gauge":0.035,"rim":[start,1]}}})
}

// Grow a graph over the existing mounts. Each new seat may start a
// component, extend a prior edge, or join one or two distinct predecessors.
// No containment, contact or crossing is interpreted as an edge.
fn connect(key: &[u8; 32], layout: &Value) -> Result<Vec<Value>> {
    let seats = Vec::<rig::Child>::deserialize(&layout["children"])?;
    let mut links = Vec::new();
    let mut trunk = None;
    let clear = |seat: &rig::Child| {
        layout["formations"][&seat.id]["children"]
            .as_array()
            .is_none_or(Vec::is_empty)
    };
    for (i, seat) in seats.iter().enumerate().skip(1) {
        let draw = blake3::Hasher::new()
            .update(b"links")
            .update(key)
            .update(seat.id.as_bytes())
            .finalize();
        let &[op, a, b, ..] = draw.as_bytes();
        let op = op % 8;
        if op == 0 {
            continue;
        }
        // A curved route or fork runs to a center. Only expose it between
        // sockets without nested mounts, regardless of how this group of mounts was laid out.
        if let Some((beam, start, gap)) = trunk.take()
            && clear(seat)
        {
            let link: &mut Value = &mut links[beam];
            match op {
                1 => {
                    let at = start + gap * (0.35 + 0.3 * f32::from(a) / 255.);
                    link["route"]["beam"] =
                        json!({"gauge":0.035,"branches":[{"at":at,"to":seat.id}]});
                    continue;
                }
                2 => {
                    link["route"] = json!({"arc":{"via":link["to"],"width":3}});
                    link["to"] = json!(seat.id);
                    continue;
                }
                _ => {}
            }
        }
        let mut join = |j: usize| {
            let other = &seats[j];
            let span = Vec3::from(other.offset).distance(seat.offset.into());
            let gap = span - other.scale - seat.scale;
            // Overlapping plates may coexist without an exposed beam.
            if gap > 0. {
                if clear(seat) && clear(other) {
                    trunk = Some((links.len(), other.scale / span, gap / span));
                }
                links.push(socket(&other.id, &seat.id, 1));
            }
        };
        let first = usize::from(a) % i;
        join(first);
        if i > 1 && op >= 5 {
            join((first + 1 + usize::from(b) % (i - 1)) % i);
        }
    }
    Ok(links)
}

impl Mount<'_> {
    fn fit_sweep(&self, inner: &[Mount], needed: f32, adjusted: bool) -> Option<f32> {
        let rig::Relation::OnArc { radius, sweep, .. } = self.parent.relations()[0] else {
            unreachable!()
        };
        // Three equal steps and the remaining gap must each span a diameter.
        let limit = (1. - radius) * RAIL_FILL;
        let half_chord = needed.min(limit) / RAIL_FILL;
        let step = 2. * (half_chord / radius).asin().to_degrees();
        let (lo, hi) = (3. * step, 360. - step);
        let mut fitted = sweep.clamp(lo, hi);
        if needed >= limit {
            // At full size allow one turn, then leave this interval fixed.
            // Otherwise siblings could turn the same rail back and forth.
            if adjusted && fitted == sweep {
                return None;
            }
            // The whole branch turns around the hub. Express the deficient
            // disc's center in this rail's frame at the full mount radius.
            let local = inner.iter().fold(Vec2::ZERO, |p, m| {
                Vec3::from(m.seat().offset).truncate() + m.seat().scale * p
            });
            let center = Vec3::from(self.seat().offset).truncate() + limit * local;
            let rate = |i: usize| i as f32 / 3. - 0.5;
            let phase = (center.to_angle() - self.toward_camera.to_angle()).to_degrees()
                - sweep * rate(self.index);
            // Directly mounted discs share the same radius and angular origin.
            let rates: Vec<_> = self
                .parent
                .children()
                .iter()
                .enumerate()
                .filter(|(i, seat)| {
                    *i == self.index || (inner.is_empty() && seat.instance.is_some())
                })
                .map(|(i, _)| rate(i))
                .collect();
            fitted = shared_sweep(lo, hi, phase, &rates);
        }
        (fitted != sweep).then_some(fitted)
    }
}

// At constant radius the smallest projection belongs to the plate nearest
// the far side (180° from the camera). Maximize that angular clearance.
fn shared_sweep(lo: f32, hi: f32, phase: f32, rates: &[f32]) -> f32 {
    let clearance = |s: f32| {
        rates
            .iter()
            .map(|r| ((phase + r * s).rem_euclid(360.) - 180.).abs())
            .fold(180., f32::min)
    };
    let mut best = if clearance(lo) > clearance(hi) {
        lo
    } else {
        hi
    };
    // Interior maxima occur at a stationary point or where two plates
    // exchange depth order. In both cases their mean angle is k * 180°.
    // Each seat turns by less than half a revolution across the interval.
    for (i, a) in rates.iter().enumerate() {
        for b in &rates[i..] {
            let rate = (a + b) * 0.5;
            if rate == 0. {
                continue;
            }
            let mid = phase + rate * (lo + hi) * 0.5;
            let s = ((mid / 180.).round() * 180. - phase) / rate;
            if (lo..=hi).contains(&s) && clearance(s) > clearance(best) {
                best = s;
            }
        }
    }
    best
}

#[derive(Clone, Copy, PartialEq)]
enum Bounds {
    Automatic,
    SharedRim,
    Explicit,
    Cast,
}

impl Composition {
    fn child(&mut self, id: &str) -> &mut Option<Box<Self>> {
        match (self, id) {
            (Self::Group { seats, .. }, id) => {
                &mut seats[id["node".len()..].parse::<usize>().unwrap()]
            }
            (Self::Band { seats, .. }, index) => {
                let i = index.parse::<usize>().unwrap();
                &mut seats[i / 2].as_mut().unwrap()[i % 2]
            }
            (Self::Radial { sectors, .. }, index) => {
                let i = index.parse::<usize>().unwrap();
                sectors[i / 2].as_mut().unwrap().child(i % 2)
            }
            (Self::Orbit { seats, .. }, index) => &mut seats[index.parse::<usize>().unwrap()],
            (Self::Split { north, .. } | Self::Inherit { north, .. }, "north") => north,
            (Self::Split { south, .. } | Self::Inherit { south, .. }, "south") => south,
            (Self::Rail { start, .. }, "start") => start,
            (Self::Rail { relay, .. }, "relay") => relay,
            (Self::Rail { end, .. }, "end") => end,
            _ => unreachable!("only mounted seats can request space"),
        }
    }

    fn expand(
        &mut self,
        original: &mut Self,
        path: &[Mount],
        factor: f32,
        bounds: Bounds,
        mut step: Option<&mut Adjustment>,
    ) -> Option<String> {
        let (mount, rest) = path.split_last()?;
        let seat = mount.seat();
        let child = self.child(&seat.id).as_deref_mut().unwrap();
        let source = original.child(&seat.id).as_deref_mut().unwrap();
        // Omitting the root rim never unlocks a child's supplied geometry.
        let nested = match bounds {
            Bounds::SharedRim => Bounds::Explicit,
            other => other,
        };
        if let Some(change) = child.expand(source, rest, factor, nested, step.as_deref_mut()) {
            return Some(format!("{}/{}", seat.id, change));
        }

        // Locks come from the input. A second child may need to enlarge
        // the same boundary again until it reaches its limit.
        // An inherited wall has no local parameter: carry its demand to
        // the owner of the shared vertices before enlarging the carrier.
        let inherited = if matches!(child, Self::Inherit { .. }) {
            rest.last()
        } else {
            None
        };
        let mut wall = seat;
        let mut needed = wall.scale * factor;
        let (boundary, change) = match (self, original) {
            (
                Self::Split { tip, bottom, .. },
                Self::Split {
                    tip: upper,
                    bottom: lower,
                    ..
                },
            ) => {
                // An explicit plan keeps the seeded lower vertex unless supplied.
                let mut boundary = if seat.id == "south" {
                    "fixed_south"
                } else {
                    "locked_tip"
                };
                let mut change = None;
                // A repeated wall contributes its radius twice to this path.
                let repeated = inherited.is_some_and(|m| m.seat().id == seat.id);
                let growth = if repeated { factor.sqrt() } else { factor };
                for target in inherited.filter(|_| !repeated).into_iter().chain([mount]) {
                    let (vertex, sign, name, limit) = match target.seat().id.as_str() {
                        "north" if upper.is_none() => (&mut *tip, 1., "tip", "tip_limit"),
                        "south" if bounds == Bounds::Automatic && lower.is_none() => {
                            (&mut *bottom, -1., "bottom", "bottom_limit")
                        }
                        _ => continue,
                    };
                    wall = target.seat();
                    needed = wall.scale * growth;
                    // Invert the largest inradius at height h, r = h / (1 + sqrt(1+h²)).
                    let r = needed.min(std::f32::consts::SQRT_2 - 1.);
                    let h = sign * 2. * r / (1. - r * r);
                    if *vertex == Some([0., h]) {
                        boundary = limit;
                        continue;
                    }
                    *vertex = Some([0., h]);
                    boundary = name;
                    change = Some(format!("{name}=[0,{h}]"));
                    break;
                }
                (boundary, change)
            }
            (Self::Rail { sweep, .. }, Self::Rail { sweep: lock, .. })
                if lock.is_none() || bounds == Bounds::Cast =>
            {
                if let Some(fitted) = mount.fit_sweep(rest, needed, sweep.is_some()) {
                    *sweep = Some(fitted);
                    ("sweep", Some(format!("sweep={fitted}")))
                } else {
                    ("sweep_limit", None)
                }
            }
            (
                Self::Band {
                    inversion: Some(inv),
                    hole,
                    rim,
                    ..
                },
                _,
            ) if bounds == Bounds::Automatic => {
                if inv.expand(*hole, rim.len(), factor) {
                    (
                        "inversion",
                        Some(format!("inversion radius={}", inv.radius)),
                    )
                } else {
                    ("inversion_limit", None)
                }
            }
            (Self::Radial { rim, .. } | Self::Band { rim, .. }, _)
                if bounds != Bounds::Explicit =>
            {
                let i = seat.id.parse::<usize>().unwrap() / 2;
                let j = (i + 1) % rim.len();
                if rim[i] == 1. && rim[j] == 1. {
                    ("rim_limit", None)
                } else {
                    for v in [i, j] {
                        rim[v] = (rim[v] * factor).min(1.);
                    }
                    (
                        "rim",
                        Some(format!("rim[{i}]={}, rim[{j}]={}", rim[i], rim[j])),
                    )
                }
            }
            (_, Self::Radial { .. } | Self::Band { .. }) => ("locked_rim", None),
            (_, Self::Inherit { .. }) => ("inherited", None),
            (_, Self::Rail { .. }) => ("locked_sweep", None),
            _ => ("fixed", None),
        };
        if let Some(step) = step {
            step.boundaries.push(json!({
                "seat": wall.id, "boundary": boundary, "scale": wall.scale, "needed": needed
            }));
        }
        change
    }

    fn adjust(
        &mut self,
        original: &mut Self,
        missing: &Shortfall<'_>,
        bounds: Bounds,
        mut step: Option<&mut Adjustment>,
    ) -> Result<String, String> {
        let reason = missing.reason();
        // Leave one pixel for the perspective shift of the moving center.
        // Reproject after each adjustment, even at the geometric limit.
        let growth = (MIN_INSTANCE_RADIUS_PX + 1.) / missing.pixels;
        if let Some(change) =
            self.expand(original, &missing.path, growth, bounds, step.as_deref_mut())
        {
            return Ok(format!("{reason}, try {change}"));
        }
        if bounds != Bounds::Automatic {
            return Err(reason);
        }
        // Discard unsuccessful geometry changes, retain every other seed draw.
        // A blank plate consumes no seal from the dressing stream.
        let (last, parents) = missing.path.split_first().unwrap();
        let mut parent = &mut *original;
        for mount in parents.iter().rev() {
            parent = parent.child(&mount.seat().id).as_deref_mut().unwrap();
        }
        let removed = parent
            .child(&last.seat().id)
            .replace(Box::new(Self::Blank))
            .unwrap();
        self.clone_from(original);
        let change = format!(
            "{reason}, no room, reset geometry and replace {} with blank",
            json!(removed)
        );
        if let Some(step) = step {
            step.action = "blank";
            step.removed = Some(removed);
        }
        Ok(change)
    }

    fn orbit(k: &[u8; 32]) -> Self {
        let count = 3 + usize::from(k[5] % 6);
        let material = if k[9] & 1 == 0 {
            Self::Insert
        } else {
            Self::imprint(k[10])
        };
        let mut seats = vec![Some(Box::new(material)); count];
        let i = usize::from(k[6]) % count;
        let mut inset = None;
        match k[7] % 4 {
            1 => inset = Some(i),
            2 => seats[i] = None,
            3 => seats[i] = Some(Box::new(Self::Local)),
            _ => {}
        }
        Self::Orbit {
            gaps: true,
            mirror: k[8] & 1 != 0,
            inset,
            seats,
        }
    }

    fn fractal(k: &[u8; 32]) -> Self {
        // Even the largest incircle contracts by sqrt(2)-1. A third
        // generation is below 48 px even at the poster's full half-height.
        fn repeat(depth: u8) -> Option<Box<Composition>> {
            (depth > 0).then(|| {
                Box::new(Composition::Inherit {
                    north: repeat(depth - 1),
                    south: repeat(depth - 1),
                })
            })
        }
        let mut branches = [
            match k[8] % 4 {
                1 => None,
                2 => Some(Box::new(Self::Blank)),
                3 => repeat(1),
                _ => repeat(2),
            },
            repeat(2),
        ];
        if k[7] & 1 != 0 {
            branches.swap(0, 1);
        }
        let [north, south] = branches;
        Self::Split {
            chord_deg: None,
            links: Vec::new(),
            bottom: None,
            tip: Some([(f32::from(k[5]) / 255. - 0.5) * 0.68, 0.9]),
            north,
            south,
        }
    }

    // The same draw is available on any free disc. Only the root can
    // distribute an unbounded group, and only a cell can repeat its walls.
    fn seeded(
        k: &[u8; 32],
        scope: Scope,
        lead: Result<frieze::Lead, f32>,
        path: &str,
        log: &mut Vec<String>,
    ) -> Option<Self> {
        Some(match (k[0], scope) {
            (0x40..=0x47, Scope::Root) => Self::fractal(k),
            (0x40..=0x47, Scope::Cell(_)) => Self::Inherit {
                north: None,
                south: None,
            },
            (0x80..=0xaf, Scope::Root) => Self::group(k),
            (0x50..=0x5f, _) => Self::orbit(k),
            (0x68..=0x6f, _) => Self::band(k),
            // Share the radial draw. Keep non-radial candidate streams intact.
            (0xc0..=0xd7, _) => Self::mixed(k),
            (0xd8..=0xdf, _) => match lead {
                Ok(lead) => lead.compose(k),
                Err(half) => {
                    log.push(format!(
                        "{path}: frieze half-width {half:.2} px below detail budget ({} px), use mixed",
                        crate::mesh::MIN_SEAL_PX
                    ));
                    Self::mixed(k)
                }
            },
            (0x20.., Scope::Root) => return None,
            (byte, _) if byte & 16 == 0 => Self::Split {
                chord_deg: None,
                links: Vec::new(),
                tip: None,
                bottom: None,
                north: None,
                south: None,
            },
            _ => Self::Rail {
                links: Vec::new(),
                sweep: None,
                start: None,
                relay: None,
                end: None,
            },
        })
    }

    pub(super) fn root(k: &[u8; 32], log: &mut Vec<String>) -> Option<Self> {
        let lead = frieze::Lead::new(k, POSTER_SIZE[1] as f32 * 0.5);
        Self::seeded(k, Scope::Root, lead, "root", log)
    }

    fn imprint(draw: u8) -> Self {
        Self::Imprint {
            sectors: 3 + draw % 6,
            gap: None,
        }
    }

    fn layer(&mut self, mut frame: Frame, axis: Vec2) -> Result<(&'static str, Value)> {
        if let Some(cache) = &mut frame.cache {
            cache.dependencies(frame.path, self)?;
        }
        let parent = std::mem::replace(&mut frame.scope, Scope::Disc);
        let k = frame.key;
        match self {
            Self::Cluster { .. } => anyhow::bail!("cluster requires the root frame"),
            Self::Group {
                links,
                seats,
                mounts,
            } => {
                ensure!(
                    matches!(parent, Scope::Root),
                    "group requires the root frame"
                );
                ensure!(
                    mounts.is_empty() || mounts.len() == seats.len(),
                    "group mount count mismatch"
                );
                let group = Group {
                    frame: &mut frame,
                    seats,
                    mounts,
                };
                let (name, mut layout) = super::compose(k, Playback::Static, true, Some(group))?;
                if frame.trace.is_some() {
                    *links = connect(k, &layout)?;
                }
                layout["links"] = json!(links);
                Ok((name, layout))
            }
            Self::Insert => Ok(("insert", insert(k))),
            Self::Local => Ok(("local", super::local(k[3] % 8, 4 + k[4] % 6, false))),
            Self::Imprint { sectors, gap } => {
                ensure!(
                    (3..=8).contains(sectors) && gap.is_none_or(|i| i < *sectors),
                    "imprint requires 3 to 8 sectors and an in-range gap"
                );
                Ok((
                    "imprint",
                    super::composition::imprint(k, axis, *sectors, *gap),
                ))
            }
            Self::Blank => anyhow::bail!("blank requires a parent seat"),
            Self::Etch { .. } => anyhow::bail!("etch requires a parent seat"),
            Self::Orbit {
                gaps,
                mirror,
                inset,
                seats,
            } => {
                let layout = frame.orbit(axis, *mirror, *inset, seats, *gaps)?;
                Ok(("orbit", layout))
            }
            Self::Band {
                inversion,
                tiled,
                hole,
                rim,
                seats,
            } => {
                // Borrow the original slots so fitting still edits the input tree.
                let op = if *tiled { Sector::Tile } else { Sector::Pack };
                let mut sectors: Vec<_> = seats
                    .iter_mut()
                    .map(|s| s.as_mut().map(|p| op(p.each_mut())))
                    .collect();
                let layout = frame.band(
                    axis,
                    *hole,
                    rim,
                    &mut sectors,
                    band::Mode::Uniform(*inversion),
                )?;
                Ok((if *tiled { "tiling" } else { "packing" }, layout))
            }
            Self::Radial {
                hole,
                rim,
                sectors,
                gaps,
            } => {
                let layout = frame.band(axis, *hole, rim, sectors, band::Mode::Mixed(*gaps))?;
                let name = if sectors
                    .iter()
                    .flatten()
                    .any(|s| matches!(s, Sector::Frieze { .. }))
                {
                    "frieze"
                } else {
                    "mixed"
                };
                Ok((name, layout))
            }
            Self::Split {
                chord_deg,
                links,
                tip,
                bottom,
                north,
                south,
            } => {
                let (axis, points) = split_frame(k, axis, *chord_deg, *tip, *bottom)?;
                let (name, mut layout) = frame.split(axis, points, north, south)?;
                layout["links"] = json!(links);
                Ok((name, layout))
            }
            Self::Inherit { north, south } => {
                let Scope::Cell(points) = parent else {
                    anyhow::bail!("inherit requires a parent split")
                };
                let (_, layout) = frame.split(axis, points, north, south)?;
                Ok(("inherit", layout))
            }
            Self::Rail {
                links,
                sweep,
                start,
                relay,
                end,
            } => {
                let (angle, sweep, radius, points) = rail_frame(k, axis, *sweep)?;
                let mut layout = score(vec![], vec![line(&points, 3.)]);
                let seats = ["start", "traveller", "relay", "end"];
                let anchors = rail_seats(radius, &points);
                for (i, plan) in [Some(start), None, Some(relay), Some(end)]
                    .into_iter()
                    .enumerate()
                {
                    let (point, room) = anchors[i];
                    let bare = room * [0.68, 0.12, 0.58, 0.42][i];
                    if let Some(plan) = plan {
                        frame.place(
                            &mut layout,
                            seats[i],
                            point,
                            -point.normalize().perp(),
                            [room * RAIL_FILL, bare],
                            plan,
                        )?;
                    } else {
                        mount(&mut layout, seats[i], point, bare, 0., None)["face"] = json!("dot");
                    }
                }
                if frame.trace.is_some() {
                    *links = connect(k, &layout)?;
                }
                layout["links"] = json!(links);
                layout["relations"] = json!([{"on_arc":{"seats":seats,"path":0,
                    "hub":[0,0],"radius":radius,"start":angle,"sweep":sweep}}]);
                Ok(("rail", layout))
            }
        }
    }
}

/// Mount decisions use the first-pass estimate. Plate strokes use the
/// projected radius after fitting and their branch's remaining allowance.
#[derive(Clone, Debug, Serialize)]
pub struct Region {
    pub path: String,
    pub budget_px: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_strokes: Option<u8>,
    pub available: &'static [&'static str],
    pub selected: &'static str,
}

impl Region {
    pub(super) fn root(selected: &'static str) -> Self {
        Self {
            path: String::new(),
            budget_px: POSTER_SIZE[1] as f32 * 0.5,
            budget_strokes: None,
            available: &[
                "split", "rail", "strand", "shell", "orbit", "packing", "tiling", "mixed",
                "frieze", "spiral", "zigzag", "scatter", "flanks",
            ],
            selected,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Root,
    Disc,
    Cell([Vec2; 2]),
    Arm,
}

impl Scope {
    fn operations(self, pixels: f32, plate: f32, frieze: bool) -> &'static [&'static str] {
        const OPS: &[&str] = &[
            "inherit", "stop", "blank", "etch", "insert", "local", "imprint", "split", "rail",
            "orbit", "packing", "tiling", "mixed", "frieze",
        ];
        // Only a split cell can inherit. An arm must retain its plate.
        let first = match self {
            Self::Cell(_) => 0,
            Self::Arm => 2,
            _ => 1,
        };
        if pixels < MIN_INSTANCE_RADIUS_PX {
            &OPS[first.max(1)..3 + usize::from(plate >= MIN_SEAL_PX)]
        } else {
            &OPS[first..OPS.len() - usize::from(!frieze)]
        }
    }
}

#[derive(Default)]
pub(super) struct Trace {
    pub(super) regions: Vec<Region>,
    pub(super) adjustments: Vec<String>,
    direction: Option<super::Intent>,
    request: Option<(String, f32)>,
}

#[derive(Clone)]
pub(super) enum Reservation {
    Strip(frieze::Reservation),
    Etch(etch::Etch),
}

pub(super) struct Group<'a, 'b> {
    frame: &'a mut Frame<'b>,
    seats: &'a mut [Option<Box<Composition>>],
    mounts: &'a [Option<[f32; 3]>],
}

impl Group<'_, '_> {
    pub(super) fn place(
        &mut self,
        layout: &mut Value,
        i: usize,
        at: Vec2,
        axis: Vec2,
        radius: f32,
    ) -> Result<()> {
        let [x, y, r] = self
            .mounts
            .get(i)
            .copied()
            .flatten()
            .unwrap_or([at.x, at.y, radius]);
        self.frame.place(
            layout,
            &super::node_id(i),
            Vec2::new(x, y),
            axis,
            [r; 2],
            &mut self.seats[i],
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Cell(Vec2, Vec2),
    Plate(Vec2, Vec2, [f32; 2]),
}

struct Frame<'a> {
    key: &'a [u8; 32],
    pixels: f32,
    path: &'a str,
    // Only the first automatic pass can make new choices.
    trace: Option<&'a mut Trace>,
    record: Option<&'a mut Attempt>,
    scope: Scope,
    reservations: &'a mut Vec<Reservation>,
    cache: Option<&'a mut Cache>,
}

pub(super) fn child_key(key: &[u8; 32], id: &str) -> blake3::Hash {
    blake3::Hasher::new()
        .update(&key[2..])
        .update(id.as_bytes())
        .finalize()
}

pub(super) fn root_axis(key: &[u8; 32]) -> Vec2 {
    Vec2::from_angle((f32::from(key[2]) / 255. - 0.5) * 1.2)
}

fn static_layout(
    key: &[u8; 32],
    plan: &mut Composition,
    trace: Option<&mut Trace>,
    reservations: &mut Vec<Reservation>,
    record: Option<&mut Attempt>,
    cache: Option<&mut Cache>,
) -> Result<(&'static str, Value, Formation)> {
    let axis = root_axis(key);
    reservations.clear();
    let frame = Frame {
        reservations,
        cache,
        key,
        pixels: POSTER_SIZE[1] as f32 * 0.5,
        path: "",
        trace,
        record,
        scope: Scope::Root,
    };
    let (name, mut layout) = plan.layer(frame, axis)?;
    layout["playback"] = json!(Playback::Static);
    let wire = if matches!(plan, Composition::Group { .. }) {
        super::outline::apply(&mut layout, key[6], &[])?.unwrap()
    } else {
        Formation::deserialize(&layout)?
    };
    Ok((name, layout, wire))
}

// Every trial after the first draw uses the same addresses and edit cache.
struct Rebuild<'a> {
    key: &'a [u8; 32],
    cache: Option<&'a mut Cache>,
}

impl Rebuild<'_> {
    fn layout(
        &mut self,
        plan: &mut Composition,
        reservations: &mut Vec<Reservation>,
    ) -> Result<(Value, Formation)> {
        let (_, layout, wire) = static_layout(
            self.key,
            plan,
            None,
            reservations,
            None,
            self.cache.as_deref_mut(),
        )?;
        Ok((layout, wire))
    }
}

// Only the initial build may draw occupants. The original tree records locks
// and survives retries.
pub(super) fn fit(
    key: &[u8; 32],
    automatic: bool,
    current: &mut Composition,
    trace: &mut Trace,
    reservations: &mut Vec<Reservation>,
    mut record: Option<&mut Attempt>,
    mut cache: Option<&mut Cache>,
) -> Result<(&'static str, Value, Formation, Option<String>)> {
    let mut original = None;
    let bounds = current.prepare(key, automatic);
    let (name, mut layout, mut wire) = static_layout(
        key,
        current,
        automatic.then_some(trace),
        reservations,
        record.as_deref_mut(),
        cache.as_deref_mut(),
    )?;
    let mut pose = wire.initial_pose();
    if let Some(r) = &mut record {
        r.initial = Some(decisions::snapshot(&pose, Some(current)));
    }
    let mut rebuild = Rebuild { key, cache };
    let planned = if let Some(bounds) = bounds
        && let Some((candidate, next)) = trace.plan(
            &mut rebuild,
            bounds,
            current,
            &pose,
            reservations,
            record.as_deref_mut(),
        ) {
        layout = candidate;
        wire = next;
        pose = wire.initial_pose();
        true
    } else {
        false
    };
    let log = &mut trace.adjustments;
    if !planned
        && let Composition::Group { mounts, .. } = current
        && let Some(positions) = group::fit(&pose, &layout, mounts, record.as_deref_mut())
    {
        *mounts = positions;
        (layout, wire) = rebuild.layout(current, reservations)?;
        pose = wire.initial_pose();
        if let Some(r) = &mut record {
            r.fitted = Some(decisions::snapshot(&pose, Some(current)));
        }
        log.push("refit group mounts and bridge sockets".into());
    }
    // Keep an omitted outer rim adjustable when falling back to the initial layout.
    let bounds = if automatic {
        Bounds::Automatic
    } else {
        bounds.unwrap_or(Bounds::Explicit)
    };
    'fit: loop {
        if let Err(missing) = quality::readable(&pose, Camera::new(&pose, POSTER_SIZE)) {
            let source = original.get_or_insert_with(|| current.clone());
            let mut step = record.as_deref_mut().map(|r| r.request(&missing, "static"));
            match current.adjust(source, &missing, bounds, step.as_deref_mut()) {
                Ok(change) => log.push(change),
                Err(reason) => {
                    if let Some(step) = step {
                        step.action = "reject";
                    }
                    return Ok((name, layout, wire, Some(reason)));
                }
            }
            (layout, wire) = rebuild.layout(current, reservations)?;
            pose = wire.initial_pose();
            if let Some(step) = step {
                step.trial = Some(decisions::snapshot(&pose, Some(current)));
            }
            continue;
        }

        // Never spend a seat or a candidate on side-view headroom. Trial
        // changes use the same tree and must preserve the other branches.
        let mut side = pose;
        side.yaw = quality::SIDE_YAW;
        for missing in demands(&side, None) {
            let source = original.get_or_insert_with(|| current.clone());
            let mut trial = current.clone();
            let mut step = record
                .as_deref_mut()
                .map(|r| r.request(&missing, "swept_38"));
            let change = match trial.adjust(source, &missing, Bounds::Explicit, step.as_deref_mut())
            {
                Ok(change) => change,
                Err(reason) => {
                    if let Some(step) = step {
                        step.action = "keep_static";
                        step.reason = Some("no adjustable boundary".into());
                    }
                    log.push(format!(
                        "38°: {reason}, no adjustable boundary, keep static"
                    ));
                    continue;
                }
            };
            let mut pending = Vec::new();
            let (candidate, next) = rebuild.layout(&mut trial, &mut pending)?;
            let projected = next.initial_pose();
            if let Some(step) = &mut step {
                step.trial = Some(decisions::snapshot(&projected, Some(&trial)));
            }
            pose = match clearance(
                projected,
                &side,
                &missing,
                step.as_deref_mut().map(|s| (&candidate, s)),
            ) {
                Ok(accepted) => accepted,
                Err(reason) => {
                    if let Some(step) = step {
                        step.action = "keep_static";
                        step.reason = Some(reason.clone());
                    }
                    log.push(format!("38°: {change}, {reason}, keep static"));
                    continue;
                }
            };
            log.push(format!("38°: {change}"));
            *reservations = pending;
            *current = trial;
            layout = candidate;
            wire = next;
            continue 'fit;
        }
        if let Some(r) = record {
            r.fitted();
        }
        return Ok((name, layout, wire, None));
    }
}

// A generated sweep may already have been fitted for the static view.
// Re-open it for the selected motion, never a supplied angle.
pub(super) fn reserve_detail(
    key: &[u8; 32],
    plan: &mut Composition,
    wire: &mut Formation,
    layout: &mut Value,
    reservations: &mut Vec<Reservation>,
    log: &mut Vec<String>,
) -> Result<()> {
    let targets = crate::Forms::cast_extremes(&wire.initial_pose())?;
    let mut trial = plan.clone();
    let mut original = plan.clone();
    let mut changes = Vec::new();
    for mut view in targets {
        view.yaw = quality::SIDE_YAW;
        for missing in demands(&view, None) {
            let growth = (MIN_INSTANCE_RADIUS_PX + 1.) / missing.pixels;
            if let Some(change) =
                trial.expand(&mut original, &missing.path, growth, Bounds::Cast, None)
            {
                changes.push(format!("cast {}, try {change}", missing.reason()));
            }
        }
    }
    if !changes.is_empty() {
        let mut pending = Vec::new();
        if let Ok((_, candidate, next)) =
            static_layout(key, &mut trial, None, &mut pending, None, None)
            && quality::inspect(&next).is_ok()
            && quality::readable(
                &next.initial_pose(),
                Camera::new(&next.initial_pose(), POSTER_SIZE),
            )
            .is_ok()
        {
            *layout = candidate;
            *wire = next;
            *plan = trial;
            *reservations = pending;
            log.extend(changes);
        }
    }
    Ok(())
}

fn demands<'a>(pose: &'a Pose, rest: Option<&Pose>) -> impl Iterator<Item = Shortfall<'a>> {
    let camera = Camera::new(pose, POSTER_SIZE);
    pose.instances
        .iter()
        .enumerate()
        .filter_map(move |(slot, &(index, ref local))| {
            let reference = rest.map(|base| {
                (
                    &base.instances[slot].1,
                    camera.mounted(base.satellites[index]),
                )
            });
            let mut missing =
                quality::spinning(local, camera.mounted(pose.satellites[index]), reference)
                    .err()?;
            missing.path.push(Mount {
                parent: &pose.formation,
                index,
                toward_camera: -camera.w_gradient(),
            });
            Some(missing)
        })
}

fn clearance(
    mut pose: Pose,
    rest: &Pose,
    request: &Shortfall<'_>,
    mut record: Option<(&Value, &mut Adjustment)>,
) -> Result<Pose, String> {
    quality::readable(&pose, Camera::new(&pose, POSTER_SIZE)).map_err(|m| m.reason())?;
    let mut report = |hit: &quality::Conflict, view: &Pose| {
        if let Some((layout, step)) = &mut record {
            step.conflict = Some(hit.describe(layout, view));
        }
    };
    quality::check_with(&pose, &mut report)?;
    let yaw = pose.yaw;
    pose.yaw = quality::SIDE_YAW;
    quality::check_with(&pose, report)?;
    if let Some((_, step)) = record {
        step.swept_trial = Some(decisions::projection(&pose, true));
    }
    if let Some(missing) = demands(&pose, Some(rest)).next() {
        return Err(missing.reason());
    }
    if demands(&pose, None).any(|m| {
        m.pixels <= request.pixels
            && m.path
                .iter()
                .map(|p| p.index)
                .eq(request.path.iter().map(|p| p.index))
    }) {
        return Err("no projection gain".into());
    }
    pose.yaw = yaw;
    Ok(pose)
}

fn hub_score(n: usize, hub: f32, angle: f32) -> Value {
    let scale = hub / 0.27;
    score(
        vec![circle(hub), circle(0.24 * scale), circle(0.065 * scale)],
        vec![
            polygon(2 * n as u8, 0.22 * scale, angle),
            path(
                json!({"petals":{"lobes":2*n,"inner":0.42}}),
                0.22 * scale,
                angle,
                2.4,
            ),
        ],
    )
}

// Reflect the relay and its two rim beams across the local axis.
fn connect_arm(
    layout: &mut Value,
    id: &str,
    axis: Vec2,
    hub: f32,
    elbow: Vec2,
    radius: f32,
    mirror: bool,
) {
    for (side, sign) in [("left", 1.), ("right", -1.)]
        .into_iter()
        .take(1 + usize::from(mirror))
    {
        let joint = format!("{side}{id}");
        let point = axis.rotate(Vec2::new(elbow.x, elbow.y * sign));
        mount(layout, &joint, point, radius, 0., None);
        layout["links"]
            .as_array_mut()
            .unwrap()
            .extend([socket("base", &joint, hub), socket(&joint, id, 1)]);
    }
}

// Spend at most half the distance to any neighbour, including the other
// end across the gap. The outer rim limits the remaining room.
pub(super) fn rail_seats(radius: f32, points: &[Vec2]) -> [(Vec2, f32); 4] {
    let anchors = [points[0], points[40], points[80], points[120]];
    std::array::from_fn(|i| {
        let point = anchors[i];
        let room = anchors
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, q)| point.distance(*q) * 0.5)
            .fold(1. - radius, f32::min);
        (point, room)
    })
}

pub(super) fn rail_frame(
    k: &[u8; 32],
    axis: Vec2,
    sweep: Option<f32>,
) -> Result<(f32, f32, f32, Vec<Vec2>)> {
    let sweep = sweep.unwrap_or(175. + f32::from(k[7]) * 0.44);
    ensure!(
        sweep.abs() > 0. && sweep.abs() < 360.,
        "expected an open arc with 0 < |sweep| < 360 degrees"
    );
    let angle = axis.to_angle().to_degrees() + 180. - sweep * 0.5;
    let radius = 0.61 + f32::from(k[8]) * 0.0004;
    let at = spiral(Vec2::ZERO, angle, sweep, [radius; 2]);
    let points: Vec<_> = (0..=120).map(|i| at(i as f32 / 120.)).collect();
    Ok((angle, sweep, radius, points))
}

pub(super) fn split_frame(
    k: &[u8; 32],
    axis: Vec2,
    chord_deg: Option<f32>,
    tip: Option<[f32; 2]>,
    bottom: Option<[f32; 2]>,
) -> Result<(Vec2, [Vec2; 2])> {
    let [top, low] = tips(k);
    let bottom = bottom.map(Vec2::from).unwrap_or(low);
    ensure!(
        bottom.y < 0. && bottom.length_squared() <= 1.,
        "split bottom must lie in the lower unit half-disc"
    );
    let top = tip.map(Vec2::from).unwrap_or(top);
    ensure!(
        top.y > 0. && top.length_squared() <= 1.,
        "split tip must lie in the upper unit half-disc"
    );
    let axis = if let Some(degrees) = chord_deg {
        axis.rotate(Vec2::from_angle(degrees.to_radians()))
    } else {
        axis
    };
    Ok((axis, [top, bottom]))
}

fn tips(k: &[u8; 32]) -> [Vec2; 2] {
    let top = Vec2::new((f32::from(k[5]) / 255. - 0.5) * 1.1, 0.8);
    // A mirrored pair shares the original draw, not subsequent tip edits.
    let bottom = if k[3] & 1 != 0 {
        -top
    } else {
        Vec2::new(f32::from(k[6]) / 255. - 0.5, -0.62)
    };
    [top, bottom]
}

pub(super) fn wall(axis: Vec2, [top, bottom]: [Vec2; 2]) -> [Vec2; 5] {
    [-axis, axis.rotate(top), axis, axis.rotate(bottom), -axis]
}

pub(super) fn cell(axis: Vec2, tip: Vec2) -> (Vec2, Vec2, f32) {
    let (center, radius) = rig::incircle(tip);
    (
        axis.rotate(center),
        axis.rotate((tip - center).normalize()),
        radius,
    )
}

impl Frame<'_> {
    fn split(
        mut self,
        axis: Vec2,
        [top, bottom]: [Vec2; 2],
        north: &mut Option<Box<Composition>>,
        south: &mut Option<Box<Composition>>,
    ) -> Result<(&'static str, Value)> {
        self.scope = Scope::Cell([top, bottom]);
        let wall = wall(axis, [top, bottom]);
        let mut layout = score(vec![], vec![line(&wall, 4.), line(&[-axis, axis], 3.)]);
        for (id, point, plan) in [("north", top, north), ("south", bottom, south)] {
            self.build(&mut layout, id, Slot::Cell(axis, point), plan)?;
        }
        layout["relations"] = json!([
            {"cell":{"seat":"north","walls":[[0,0],[0,1],[1,0]]}},
            {"cell":{"seat":"south","walls":[[0,2],[0,3],[1,0]]}}
        ]);
        Ok(("split", layout))
    }

    fn orbit(
        &mut self,
        axis: Vec2,
        mirror: bool,
        inset: Option<usize>,
        seats: &mut [Option<Box<Composition>>],
        gaps: bool,
    ) -> Result<Value> {
        self.scope = Scope::Arm;
        let n = seats.len();
        ensure!((2..=8).contains(&n), "orbit requires 2 to 8 sectors");
        if let Some(i) = inset {
            ensure!(
                i < n && seats[i].is_some(),
                "inset requires an occupied sector"
            );
        }
        let half = std::f32::consts::PI / n as f32;
        let angle = axis.to_angle().to_degrees();
        let hub = 0.27;
        let mut layout = hub_score(n, hub, angle);
        let elbow = Vec2::from_angle(half * 0.54) * 0.42;
        let mut rims = vec![None; n];
        let joint = 0.045;
        for (i, plan) in seats.iter_mut().enumerate() {
            if plan.is_none() {
                continue;
            }
            let id = i.to_string();
            let radial = axis.rotate(Vec2::from_angle(2. * half * i as f32));
            let at = radial * if inset == Some(i) { 0.66 } else { 0.79 };
            // A symmetry break frees one seat without moving its neighbors.
            if self.trace.is_some() && matches!(plan.as_deref(), Some(Composition::Local)) {
                *plan = None;
            }
            self.place(&mut layout, &id, at, radial, [0.18; 2], plan)?;
            let rim = 0.20;
            rims[i] = Some(Flank::new(at, rim, elbow.length() + joint));
            layout["rings"][0]["motif"]["drawing"]["regions"]
                .as_array_mut()
                .unwrap()
                .push(offset_circle(at, rim));

            connect_arm(&mut layout, &id, radial, hub, elbow, joint, mirror);
        }
        if gaps && n > 2 {
            for (i, &left) in rims.iter().enumerate() {
                let tip = axis.rotate(Vec2::from_angle(half * (2 * i + 1) as f32));
                gaps::corner(&mut layout, tip, left, rims[(i + 1) % n], false);
            }
        }
        Ok(layout)
    }

    // Only the first automatic pass can fill a free seat or release a
    // binding too small to render. Report the same budget used for the draw.
    fn choose(
        &mut self,
        plan: &mut Option<Box<Composition>>,
        plate: f32,
    ) -> (&'static [&'static str], Option<f32>) {
        let Some(trace) = &mut self.trace else {
            return (&[], None);
        };
        // The directed split's inner insert must reach the projection fit,
        // just like its carrier. Seeded descendants may still stop here.
        if let Some(binding) = plan.as_deref()
            && (self.pixels >= MIN_INSTANCE_RADIUS_PX
                || trace.direction.is_some_and(|intent| {
                    !self.path.contains('/')
                        || (intent.intricate == Some(true)
                            && matches!(binding, Composition::Insert))
                }))
        {
            return (&[], None);
        }
        let k = self.key;
        let lead = frieze::Lead::new(k, self.pixels);
        let available = self.scope.operations(self.pixels, plate, lead.is_ok());
        let draw_px = self.pixels * f32::from(k[1]) / 256.;
        let choice = if draw_px < MIN_INSTANCE_RADIUS_PX {
            if k[0] & 1 != 0 {
                Some(Composition::Blank)
            } else if plate >= MIN_SEAL_PX && k[10] & 1 != 0 {
                Some(Composition::Etch { budget: 12 })
            } else {
                // A missing orbit sector removes the arm and invalidates an inset.
                matches!(self.scope, Scope::Arm).then_some(Composition::Blank)
            }
        } else {
            match k[0] & 3 {
                0 => Some(Composition::Insert),
                1 if k[2] & 1 != 0 => Some(Composition::imprint(k[3])),
                1 => Some(Composition::Local),
                _ if trace
                    .direction
                    .is_some_and(|intent| intent.intricate.is_some()) =>
                {
                    Some(Composition::Insert)
                }
                _ => Composition::seeded(k, self.scope, lead, self.path, &mut trace.adjustments),
            }
        };
        *plan = choice.map(Box::new);
        (available, Some(draw_px))
    }

    fn place(
        &mut self,
        layout: &mut Value,
        id: &str,
        center: Vec2,
        direction: Vec2,
        [full, bare]: [f32; 2],
        plan: &mut Option<Box<Composition>>,
    ) -> Result<()> {
        self.build(
            layout,
            id,
            Slot::Plate(center, direction, [full, bare]),
            plan,
        )
    }

    fn build(
        &mut self,
        layout: &mut Value,
        id: &str,
        slot: Slot,
        plan: &mut Option<Box<Composition>>,
    ) -> Result<()> {
        let path = decisions::child_path(self.path, id);
        let before = self.reservations.len();
        let input = if let Some(cache) = &mut self.cache {
            let input = cache.input(&path, self.scope, slot, self.pixels, plan.clone());
            if cache.restore(&path, &input, layout, self.reservations) {
                return Ok(());
            }
            cache.visits.push(path.clone());
            Some(input)
        } else {
            None
        };
        let (center, direction, [full, bare]) = match slot {
            Slot::Cell(axis, point) => {
                let (center, heading, radius) = cell(axis, point);
                (center, heading, [radius; 2])
            }
            Slot::Plate(center, heading, radii) => (center, heading, radii),
        };
        // Draw from the address, independent of edits or draws in other seats.
        let key = child_key(self.key, id);
        let pixels = self.pixels * full;
        let mut child = Frame {
            cache: self.cache.as_deref_mut(),
            key: key.as_bytes(),
            pixels,
            path: &path,
            trace: self.trace.as_deref_mut(),
            record: self.record.as_deref_mut(),
            scope: self.scope,
            reservations: self.reservations,
        };
        let plate_px = self.pixels * bare;
        let vacant = plan.is_none();
        let (available, draw_px) = child.choose(plan, plate_px);
        if vacant
            && pixels < MIN_INSTANCE_RADIUS_PX
            && let Some(draw) = draw_px
            && let Some(trace) = &mut child.trace
        {
            // A draw stopped by its carrier can request a share of that carrier.
            // Never reopen a draw that stopped with a sufficient budget.
            if draw >= full * MIN_INSTANCE_RADIUS_PX
                && trace.request.as_ref().is_none_or(|(_, best)| draw > *best)
            {
                trace.request = Some((path.clone(), draw));
            }
        }
        let (selected, local) = match plan.as_deref_mut() {
            None => ("stop", None),
            Some(Composition::Blank) => ("blank", None),
            Some(Composition::Etch { budget }) => {
                child.reserve_etch(direction, *budget);
                ("etch", None)
            }
            Some(Composition::Insert) => {
                let angle = if matches!(self.scope, Scope::Arm) {
                    direction.to_angle().to_degrees()
                } else {
                    0.
                };
                ("insert", Some(insert_at(self.key, angle)))
            }
            Some(node) => {
                let (name, drawing) = node.layer(child, direction).inspect_err(|_| {
                    if let Some(r) = &mut self.record {
                        r.conflict.get_or_insert_with(|| json!({"path":path}));
                    }
                })?;
                (name, Some(drawing))
            }
        };
        let region = Region {
            path,
            budget_px: pixels,
            budget_strokes: None,
            available,
            selected,
        };
        if let Some(r) = &mut self.record {
            r.choice(&region, self.trace.is_some(), plate_px, draw_px);
        }
        let radius = if local.is_some() { full } else { bare };
        let seat = mount(layout, id, center, radius, 0., local);
        if matches!(
            plan.as_deref(),
            Some(Composition::Blank | Composition::Etch { .. })
        ) {
            seat["seal"] = Value::Null;
        }
        if let (Some(cache), Some(input)) = (&mut self.cache, input) {
            cache.save(
                &region.path,
                input,
                seat.clone(),
                layout["formations"].get(id).cloned(),
                &self.reservations[before..],
            );
        }
        if let Some(trace) = &mut self.trace {
            trace.regions.push(region);
        }
        Ok(())
    }
}
