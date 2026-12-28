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

/// Stable slots, each with four destinations in Phase::ALL order.
#[derive(Clone, Debug, PartialEq)]
pub struct Formation(pub(super) Arc<Layout>);

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layout {
    pub tilt_deg: [f32; 4],
    pub arc_turns: [f32; 4],
    pub shell_xyz_deg: [f32; 3],
    #[serde(default)]
    pub bowl_turn: [f32; 4],
    pub rings: Vec<Ring>,
    #[serde(default)]
    pub satellites: Vec<Satellite>,
    #[serde(default)]
    pub children: Vec<Child>,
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
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ring {
    pub id: Option<String>,
    pub motif: Motif,
    pub radius: [f32; 4],
    pub depth: [f32; 4],
    pub offset: f32,
    pub height: f32,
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

/// A local disc uses the parent radius as its unit of length.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Child {
    pub id: String,
    pub parent: String,
    pub offset: [f32; 3],
    pub scale: f32,
    #[serde(default)]
    pub fold_deg: f32,
    #[serde(default)]
    pub speed: f32,
    pub seal: Option<String>,
    pub tile: Option<String>,
    pub finial: Option<Finial>,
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

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Connection {
    pub from: String,
    pub to: String,
    pub power: Power,
    #[serde(default)]
    pub bend: f32,
    #[serde(default)]
    pub shell_add: f32,
}

fn register(mounts: &mut BTreeMap<String, Mount>, name: &str, mount: Mount) -> Result<()> {
    ensure!(
        !name.is_empty() && mounts.insert(name.into(), mount).is_none(),
        "empty or duplicate mount {name}"
    );
    Ok(())
}

impl Formation {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut data: Layout = serde_json::from_slice(bytes)?;
        // Unnamed slots retain the original four-phase score's identities.
        let rings = ["base", "meridian", "crown", "weave", "nest", "bezel"];
        let satellites = ["tip", "eye", "west", "island", "glass"];
        ensure!(!data.rings.is_empty(), "missing lunar ring");
        ensure!(
            data.satellites.len() <= satellites.len()
                && data.bands.len() <= 4
                && data.orbits.len() <= 2
                && data.signets.len() <= 2,
            "too many score ornaments"
        );
        let mounts = &mut data.mounts;
        for (i, ring) in data.rings.iter().enumerate() {
            let name = ring
                .id
                .as_deref()
                .or_else(|| rings.get(i).copied())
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
            register(
                mounts,
                &child.id,
                Mount::Satellite(data.satellites.len() + i),
            )?;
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
        for link in &data.links {
            ensure!(
                mounts.contains_key(&link.from)
                    && mounts.contains_key(&link.to)
                    && link.from != link.to
                    && [link.bend, link.bend + link.shell_add]
                        .iter()
                        .all(|b| (0.0..=FRAC_PI_2).contains(b)),
                "invalid bridge endpoints or sweep"
            );
        }
        Ok(Self(Arc::new(data)))
    }

    pub fn motifs(&self) -> impl Iterator<Item = &Motif> {
        self.0.rings.iter().map(|r| &r.motif)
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
