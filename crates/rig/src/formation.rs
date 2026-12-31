use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, f32::consts::FRAC_PI_2, sync::Arc};

pub const DEFAULT_FORMATION: &[u8] = include_bytes!("../formation.json");
pub const DEFINITION: &[u8] = include_bytes!("formation.rs");

pub(super) const ORBIT_PULL: f32 = 0.13;
// A redirect can reach the peak of x(1.6 - 0.6x) at x = 4/3.
const MAX_ORBIT_PULL: f32 = ORBIT_PULL * (16. / 15.);

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Phase {
    #[serde(rename = "01")]
    New,
    #[serde(rename = "02")]
    Quarter,
    #[serde(rename = "03")]
    Gibbous,
    #[serde(rename = "04")]
    Full,
}

impl Phase {
    pub const ALL: [Self; 4] = [Self::New, Self::Quarter, Self::Gibbous, Self::Full];
}

/// The root controls playback for the whole tree. Older packs use the lunar preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Playback {
    Static,
    #[default]
    Lunar,
}

// A constant needs only one editable value. Expand it once at load time so
// the evaluator and the drawing code keep sharing the same channels.
fn channel<'de, D: serde::Deserializer<'de>>(input: D) -> Result<[f32; 4], D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Channel {
        Fixed(f32),
        Animated([f32; 4]),
    }
    let values = match Channel::deserialize(input)? {
        Channel::Fixed(value) => [value; 4],
        Channel::Animated(values) => values,
    };
    // Untagged input buffers JSON numbers as f64 before narrowing to f32.
    if !values.into_iter().all(f32::is_finite) {
        return Err(serde::de::Error::custom("channel outside f32 range"));
    }
    Ok(values)
}

/// Stable slots shared by the static composition and the four-phase preset.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "Layout")]
pub struct Formation(pub(super) Arc<Layout>);

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layout {
    #[serde(default)]
    pub playback: Playback,
    /// Static assets can pin their opening view. Older scores follow the clock.
    pub yaw_deg: Option<f32>,
    #[serde(deserialize_with = "channel")]
    pub tilt_deg: [f32; 4],
    #[serde(deserialize_with = "channel")]
    pub arc_turns: [f32; 4],
    pub shell_xyz_deg: [f32; 3],
    #[serde(default)]
    pub bowl_turn: [f32; 4],
    pub style: Option<Style>,
    #[serde(default)]
    pub assembled: bool,
    pub rings: Vec<Ring>,
    #[serde(default)]
    pub satellites: Vec<Satellite>,
    #[serde(default)]
    pub children: Vec<Child>,
    // Lexical ownership: a reference can only descend into a local definition.
    #[serde(default)]
    pub formations: BTreeMap<String, Formation>,
    #[serde(default)]
    pub orbits: Vec<Orbit>,
    #[serde(default)]
    pub reach: [f32; 4],
    #[serde(default)]
    pub signets: Vec<Signet>,
    #[serde(default)]
    pub bands: Vec<Band>,
    #[serde(default)]
    pub links: Vec<Connection>,
    #[serde(default)]
    pub relations: Vec<Relation>,
    #[serde(skip)]
    pub mounts: BTreeMap<String, Mount>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motif {
    Slice(String),
    Spokes,
    Letters,
    Lace,
    Knot,
    Star,
    Bezel,
    Drawing(Drawing),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Frost,
    Amber,
}

/// All coordinates are in the spinning mount's local plane, in units of its radius.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawing {
    #[serde(default)]
    pub wireframe: bool,
    /// Scale pigment and emission together without weakening an opaque mask.
    pub intensity: Option<f32>,
    /// Positive seal for walls, open arcs, outer rims and star centres.
    pub edging: Option<String>,
    /// Reserve the outer fifth for a border, leaving the interior paths intact.
    #[serde(default)]
    pub border: bool,
    /// Seat id to socket radius in multiples of that seat's radius.
    #[serde(default)]
    pub sockets: BTreeMap<String, f32>,
    #[serde(default)]
    pub regions: Vec<Region>,
    #[serde(default)]
    pub paths: Vec<Path>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Circle {
    #[serde(default, deserialize_with = "channel")]
    pub x: [f32; 4],
    #[serde(default, deserialize_with = "channel")]
    pub y: [f32; 4],
    #[serde(deserialize_with = "channel")]
    pub radius: [f32; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    /// Minimum projected radius of the containing drawing for this detail.
    #[serde(default)]
    pub min_radius_px: f32,
    pub outer: Circle,
    pub cut: Option<Circle>,
    #[serde(default)]
    pub fill: f32,
    #[serde(default)]
    pub reverse: bool,
    #[serde(default)]
    pub seals: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Path {
    /// This outer fold or star centre can carry an impression.
    #[serde(default)]
    pub engrave: bool,
    /// A local impression does not enable tracing on the rest of the drawing.
    pub seal: Option<String>,
    /// Minimum projected radius of the containing drawing for this detail.
    #[serde(default)]
    pub min_radius_px: f32,
    pub shape: Shape,
    #[serde(deserialize_with = "channel")]
    pub scale: [f32; 4],
    #[serde(default, deserialize_with = "channel")]
    pub angle_deg: [f32; 4],
    pub width: f32,
    #[serde(default)]
    pub behind: Vec<usize>,
    pub weave: Option<Weave>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum Shape {
    Polygon {
        sides: u8,
        #[serde(default = "unit_step")]
        step: u8,
        #[serde(default)]
        opening: f32,
        #[serde(default)]
        anchor: f32,
    },
    Fold(Vec<[f32; 2]>),
    Knot {
        lobes: u8,
        #[serde(deserialize_with = "channel")]
        inner: [f32; 4],
        gap: f32,
    },
    Gears {
        driver: u8,
        follower: u8,
        speed: f32,
    },
    Ratchet {
        teeth: u8,
        inner: f32,
    },
    Ticks {
        count: u8,
        major: u8,
        inner: f32,
    },
    Star {
        #[serde(default)]
        center: [f32; 2],
        tips: u8,
        inner: f32,
    },
    Petals {
        lobes: u8,
        inner: f32,
    },
    Rose {
        frequency: u8,
    },
    Hypotrochoid {
        lobes: u8,
        reach: f32,
    },
    Spiral {
        turns: f32,
        inner: f32,
    },
    Arches {
        lobes: u8,
        inner: f32,
        shoulder: f32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Weave {
    pub with: usize,
    pub gap: f32,
}

fn unit_step() -> u8 {
    1
}

// One path is one continuous circuit. Compound stars use multiple paths
// so each circuit has its own seam and crossing order.
fn single_circuit(mut sides: u8, mut step: u8) -> bool {
    if step == 0 || step >= sides {
        return false;
    }
    while step != 0 {
        (sides, step) = (step, sides % step);
    }
    sides == 1
}

impl Drawing {
    pub fn engraving<'a>(&'a self, path: &'a Path) -> Option<&'a str> {
        path.seal
            .as_deref()
            .or(self.edging.as_deref().filter(|_| path.engrave))
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.regions.is_empty() || !self.paths.is_empty(),
            "empty drawing"
        );
        ensure!(
            self.intensity.is_none_or(|k| (0.0..=1.0).contains(&k)),
            "invalid drawing intensity"
        );
        for region in &self.regions {
            ensure!(
                std::iter::once(&region.outer)
                    .chain(&region.cut)
                    .all(|c| c.radius.iter().all(|&r| r > 0.))
                    && region.min_radius_px >= 0.
                    && (0.0..=1.).contains(&region.fill),
                "invalid region radius or fill"
            );
        }
        Self::validate_paths(&self.paths, self.regions.len())
    }

    fn validate_paths(paths: &[Path], regions: usize) -> Result<()> {
        for (i, path) in paths.iter().enumerate() {
            let valid = match &path.shape {
                Shape::Polygon {
                    sides,
                    step,
                    opening,
                    anchor,
                } => {
                    *sides >= 3
                        && single_circuit(*sides, *step)
                        && (0.0..1.).contains(opening)
                        && *anchor >= 0.
                }
                Shape::Rose { frequency } => (1..=32).contains(frequency),
                Shape::Hypotrochoid { lobes, reach } => (3..=32).contains(lobes) && *reach > 0.,
                Shape::Spiral { turns, inner } => {
                    turns.abs() > 0. && turns.abs() <= 32. && (0.0..1.).contains(inner)
                }
                Shape::Arches {
                    lobes,
                    inner,
                    shoulder,
                } => {
                    (3..=32).contains(lobes)
                        && *inner > 0.
                        && *inner < 1.
                        && (0.0..=1.).contains(shoulder)
                }
                Shape::Knot { lobes, inner, gap } => {
                    (3..=31).contains(lobes)
                        && lobes % 2 == 1
                        && inner.iter().all(|&r| r > 0. && r < 1.)
                        && *gap > 0.
                }
                Shape::Gears {
                    driver, follower, ..
                } => *driver >= 18 && *follower >= 18,
                Shape::Ticks {
                    count,
                    major,
                    inner,
                } => {
                    *major > 0
                        && count.is_multiple_of(*major)
                        && *count >= 3
                        && *inner > 0.
                        && *inner < 1.
                }
                Shape::Fold(points) => points.len() >= 2,
                Shape::Ratchet { teeth: tips, inner }
                | Shape::Star { tips, inner, .. }
                | Shape::Petals { lobes: tips, inner } => *tips >= 3 && *inner > 0. && *inner < 1.,
            };
            ensure!(
                valid
                    && (!(path.engrave || path.seal.is_some())
                        || matches!(path.shape, Shape::Fold(_) | Shape::Star { .. }))
                    && path.min_radius_px >= 0.
                    && path.width > 0.
                    && path.scale.iter().all(|&s| s > 0.)
                    && path.behind.iter().all(|&j| j < regions)
                    && path.weave.as_ref().is_none_or(|w| w.with < i && w.gap > 0.),
                "invalid drawing path or reference at {i}"
            );
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ring {
    pub id: Option<String>,
    pub motif: Motif,
    #[serde(deserialize_with = "channel")]
    pub radius: [f32; 4],
    #[serde(deserialize_with = "channel")]
    pub depth: [f32; 4],
    pub offset: f32,
    pub height: f32,
    #[serde(deserialize_with = "channel")]
    pub fold_deg: [f32; 4],
    pub axis_deg: f32,
    pub speed: f32,
    pub twist: f32,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Satellite {
    pub radius: [f32; 4],
    pub bearing: [f32; 4],
    // The globe derives both coordinates from the equator and polar angle.
    pub orbit: [f32; 3],
    pub depth: [f32; 3],
    pub fold_deg: [f32; 4],
    pub swing: f32,
    pub pull: f32,
    pub chain: Chain,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chain {
    pub count: u8,
    pub angle: f32,
    #[serde(default)]
    pub shell_turn: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Orbit {
    pub axis: [f32; 4],
    pub radius: [f32; 4],
    pub angle: f32,
    pub travel: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Signet {
    pub bearing: [f32; 4],
    pub radius: [f32; 4],
    pub azimuth: [f32; 4],
    pub size: f32,
    pub travel: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mount {
    Ring(usize),
    Satellite(usize),
    Bowl,
    Iris,
}

/// Spatial requirements on the evaluated layout. IDs are local to this formation.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum Relation {
    /// Allow this front plate to obscure the other one's engraving.
    Cover([String; 2]),
    /// Two concentric, empty circular traces on perpendicular planes.
    OrthogonalRims([String; 2]),
    /// Three [path, segment] references on the first drawing.
    Cell {
        seat: String,
        walls: [[usize; 2]; 3],
    },
    /// The drawing samples this arc uniformly. Centers follow the arc itself.
    OnArc {
        seats: Vec<String>,
        path: usize,
        hub: [f32; 2],
        radius: f32,
        start: f32,
        sweep: f32,
    },
}

/// A local disc uses the parent radius as its unit of length.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Child {
    pub id: String,
    pub parent: String,
    pub offset: [f32; 3],
    #[serde(default)]
    pub shift: [[f32; 2]; 4],
    /// Additional local displacement at full extension of each phase.
    #[serde(default)]
    pub unfold: [[f32; 3]; 4],
    #[serde(default)]
    pub orbit_speed: f32,
    #[serde(default)]
    pub axis_deg: f32,
    #[serde(default)]
    pub fold_delta_deg: [f32; 4],
    #[serde(default)]
    pub face: Face,
    pub scale: f32,
    #[serde(default)]
    pub fold_deg: f32,
    #[serde(default)]
    pub speed: f32,
    pub instance: Option<Instance>,
    /// Strokes on the solid plate itself, in its spinning unit frame.
    #[serde(default)]
    pub etch: Vec<Path>,
    pub seal: Option<String>,
    pub tile: Option<String>,
    pub finial: Option<Finial>,
    /// Center light radius in seat units when unfolded.
    #[serde(default)]
    pub focus: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum Face {
    #[default]
    Glass,
    Plate,
    /// Opaque material only between the inner and outer rims.
    Annulus {
        inner: f32,
    },
    Dot,
    Open {
        gap_deg: f32,
    },
}

impl Face {
    /// Inner radius in seat units. Glass and interrupted strokes aren't solid.
    pub fn bore(self) -> Option<f32> {
        match self {
            Self::Plate | Self::Dot => Some(0.),
            Self::Annulus { inner } => Some(inner),
            Self::Glass | Self::Open { .. } => None,
        }
    }
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub formation: String,
    pub rate: Option<f32>,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finial {
    pub sprite: String,
    pub angle: f32,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Band {
    pub seat: String,
    pub tracks: [String; 4],
    pub scale: f32,
    pub angle: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Power {
    Always,
    Lace([bool; 4]),
    Crest(Phase),
}

/// Legacy camera trim, or two physical sockets in local radius units.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Rim {
    Trim(bool),
    Sockets([f32; 2]),
}

impl Default for Rim {
    fn default() -> Self {
        Self::Trim(false)
    }
}

/// A pair of rails joining two rim intervals. Each interval is in the
/// unspun local frame, so spinning the engraving leaves its supports fixed.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rib {
    pub from_deg: [f32; 2],
    pub to_deg: [f32; 2],
    /// Sag along the first rim's outward radius, in fractions of the span.
    pub bow: f32,
}

#[derive(Debug, Default, PartialEq, Deserialize)]
#[serde(
    deny_unknown_fields,
    rename_all = "snake_case",
    bound(deserialize = "T: Deserialize<'de>")
)]
pub enum Route<T> {
    #[default]
    Tangent,
    Rib(Rib),
    Beam {
        #[serde(default)]
        gauge: f32,
        #[serde(default)]
        rim: Rim,
        #[serde(default)]
        branches: Vec<Branch<T>>,
    },
    Arc {
        via: T,
        width: f32,
    },
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Branch<T> {
    pub at: f32,
    pub to: T,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub from: String,
    pub to: String,
    pub(super) power: Power,
    #[serde(default)]
    pub route: Route<String>,
    #[serde(default)]
    pub bend: f32,
    #[serde(default)]
    pub shell_add: f32,
}

impl Connection {
    fn waypoints(&self) -> impl Iterator<Item = &String> {
        let (via, branches) = match &self.route {
            Route::Arc { via, .. } => (Some(via), &[][..]),
            Route::Beam { branches, .. } => (None, branches.as_slice()),
            _ => (None, &[][..]),
        };
        via.into_iter().chain(branches.iter().map(|b| &b.to))
    }

    /// All mounts needed before this connection can be resolved.
    pub fn anchors(&self) -> impl Iterator<Item = &str> {
        [&self.from, &self.to]
            .into_iter()
            .chain(self.waypoints())
            .map(String::as_str)
    }
}

fn register(mounts: &mut BTreeMap<String, Mount>, name: &str, mount: Mount) -> Result<()> {
    ensure!(
        !name.is_empty() && mounts.insert(name.into(), mount).is_none(),
        "empty or duplicate mount {name}"
    );
    Ok(())
}

impl TryFrom<Layout> for Formation {
    type Error = anyhow::Error;

    fn try_from(data: Layout) -> Result<Self> {
        Ok(Self::resolve(data, &[])?.expect("no optional mounts"))
    }
}

impl Formation {
    /// Unnamed slots retain the original four-phase score's identities.
    pub const RING_IDS: [&'static str; 6] = ["base", "meridian", "crown", "weave", "nest", "bezel"];

    /// A missing optional link anchor rules out this layout. Malformed links
    /// and references outside the declared set remain errors.
    pub fn candidate(layout: &serde_json::Value, optional: &[String]) -> Result<Option<Self>> {
        Self::resolve(Layout::deserialize(layout)?, optional)
    }

    fn resolve(mut data: Layout, optional: &[String]) -> Result<Option<Self>> {
        let satellites = ["tip", "eye", "west", "island", "glass"];
        ensure!(!data.rings.is_empty(), "missing lunar ring");
        ensure!(
            data.yaw_deg
                .is_none_or(|yaw| data.playback == Playback::Static && yaw.is_finite()),
            "expected a finite static yaw"
        );
        ensure!(
            data.satellites.len() <= satellites.len()
                && data.bands.len() <= 4
                && data.orbits.len() <= 2
                && data.signets.len() <= 2,
            "too many score ornaments"
        );
        let mounts = &mut data.mounts;
        for (i, ring) in data.rings.iter().enumerate() {
            if let Motif::Drawing(drawing) = &ring.motif {
                drawing.validate()?;
            }
            let name = ring
                .id
                .as_deref()
                .or_else(|| Self::RING_IDS.get(i).copied())
                .ok_or_else(|| anyhow::anyhow!("missing ring id at {i}"))?;
            register(mounts, name, Mount::Ring(i))?;
        }
        for (i, name) in satellites.iter().take(data.satellites.len()).enumerate() {
            register(mounts, name, Mount::Satellite(i))?;
            match *name {
                "eye" => register(mounts, "iris", Mount::Iris)?,
                "glass" => register(mounts, "bowl", Mount::Bowl)?,
                _ => {}
            }
        }
        // Earlier parents only: one forward pass, no cycles or recursive traversal.
        for (i, child) in data.children.iter().enumerate() {
            ensure!(
                mounts.contains_key(&child.parent),
                "unknown parent {}",
                child.parent
            );
            ensure!(child.scale > 0., "invalid scale for {}", child.id);
            ensure!(
                (0.0..=1.0).contains(&child.focus),
                "invalid focus for {}",
                child.id
            );
            if let Face::Annulus { inner } = child.face {
                ensure!(inner > 0. && inner < 1., "invalid bore on {}", child.id);
            }
            if let Face::Open { gap_deg } = child.face {
                ensure!(
                    gap_deg > 0. && gap_deg < 360.,
                    "invalid opening on {}",
                    child.id
                );
            }
            if !child.etch.is_empty() {
                ensure!(
                    child.face == Face::Plate
                        && child.instance.is_none()
                        && child.seal.is_none()
                        && child.etch.iter().all(|p| matches!(
                            p.shape,
                            Shape::Fold(_) | Shape::Star { .. }
                        ) && p.weave.is_none()
                            && !p.engrave
                            && p.seal.is_none()),
                    "expected plain strokes on a free plate at {}",
                    child.id
                );
                Drawing::validate_paths(&child.etch, 0)?;
            }
            if let Some(instance) = &child.instance {
                ensure!(
                    data.formations.contains_key(&instance.formation),
                    "unknown formation {} on {}",
                    instance.formation,
                    child.id
                );
            }
            register(
                mounts,
                &child.id,
                Mount::Satellite(data.satellites.len() + i),
            )?;
        }
        for ring in &data.rings {
            if let Motif::Drawing(drawing) = &ring.motif {
                for (id, &scale) in &drawing.sockets {
                    ensure!(
                        matches!(mounts.get(id), Some(Mount::Satellite(_))) && scale > 1.,
                        "invalid socket for {id}"
                    );
                }
            }
        }
        let radii = data
            .rings
            .iter()
            .map(|r| r.radius)
            .chain(data.satellites.iter().map(|s| s.radius))
            .chain(data.signets.iter().map(|s| s.radius));
        ensure!(
            radii.flatten().all(|r| r > 0.)
                && data.signets.iter().all(|s| s.size > 0.)
                && data
                    .orbits
                    .iter()
                    .all(|o| o.radius.iter().all(|&r| r > MAX_ORBIT_PULL)),
            "invalid disc or contracting orbit radius"
        );
        for band in &data.bands {
            ensure!(
                band.scale > 0.
                    && mounts.contains_key(&band.seat)
                    && band.tracks.iter().all(|id| mounts.contains_key(id)),
                "invalid band mount or length"
            );
        }
        let mut missing = false;
        for link in &data.links {
            let valid = match &link.route {
                Route::Tangent => [link.bend, link.bend + link.shell_add]
                    .iter()
                    .all(|b| (0.0..=FRAC_PI_2).contains(b)),
                Route::Beam {
                    gauge,
                    branches,
                    rim,
                } => {
                    *gauge >= 0.
                        && match rim {
                            Rim::Trim(trim) => !trim || branches.is_empty(),
                            Rim::Sockets(r) => {
                                branches.is_empty() && r.iter().all(|&x| x > 0. && x <= 1.)
                            }
                        }
                        && branches.iter().all(|b| b.at > 0. && b.at < 1.)
                }
                Route::Rib(r) => [r.from_deg, r.to_deg].iter().all(|[a, b]| {
                    let span = (b - a).abs();
                    span > 0. && span < 180.
                }),
                Route::Arc { via, width } => *width > 0. && via != &link.from && via != &link.to,
            };
            ensure!(
                link.from != link.to
                    && valid
                    && (matches!(link.route, Route::Tangent)
                        || (link.bend == 0. && link.shell_add == 0.)),
                "invalid bridge endpoints or sweep"
            );
            for id in link.anchors().filter(|id| !mounts.contains_key(*id)) {
                ensure!(
                    optional.iter().any(|name| name == id),
                    "invalid bridge endpoints or sweep"
                );
                missing = true;
            }
        }
        Ok((!missing).then(|| Self(Arc::new(data))))
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        Ok(serde_json::from_slice(bytes)?)
    }

    pub fn style(&self) -> Option<Style> {
        self.0.style
    }

    pub fn playback(&self) -> Playback {
        self.0.playback
    }

    /// The root score selects the initial assembly for the entire scene.
    pub fn assembled(&self) -> bool {
        self.0.assembled
    }

    pub fn definitions(&self) -> impl Iterator<Item = &Formation> {
        self.0.formations.values()
    }

    pub fn motifs(&self) -> impl Iterator<Item = &Motif> {
        self.0.rings.iter().map(|r| &r.motif)
    }

    pub fn relations(&self) -> &[Relation] {
        &self.0.relations
    }

    pub fn ring_index(&self, id: &str) -> Option<usize> {
        match self.0.mounts.get(id)? {
            Mount::Ring(i) => Some(*i),
            _ => None,
        }
    }

    pub fn seat_index(&self, id: &str) -> Option<usize> {
        match self.0.mounts.get(id)? {
            Mount::Satellite(i) => Some(*i),
            _ => None,
        }
    }

    /// Direct-seat endpoints, in the order returned by Pose::routes.
    pub fn link_seats(&self) -> impl Iterator<Item = [Option<usize>; 2]> {
        self.0
            .links
            .iter()
            .map(|link| [self.seat_index(&link.from), self.seat_index(&link.to)])
    }

    /// Endpoints and additional anchors (arc guide or branch targets) in route order.
    pub fn link_anchors(
        &self,
    ) -> impl Iterator<Item = ([Option<usize>; 2], impl Iterator<Item = Option<usize>>)> {
        self.link_seats().zip(
            self.0
                .links
                .iter()
                .map(|link| link.waypoints().map(|id| self.seat_index(id))),
        )
    }

    pub fn children(&self) -> &[Child] {
        &self.0.children
    }

    pub fn chains(&self) -> impl Iterator<Item = Chain> {
        self.0.satellites.iter().map(|s| s.chain)
    }
}

impl Default for Formation {
    fn default() -> Self {
        Self::parse(DEFAULT_FORMATION).expect("bundled formation")
    }
}
