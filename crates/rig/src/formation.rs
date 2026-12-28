use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{f32::consts::FRAC_PI_2, sync::Arc};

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
    pub bowl_turn: [f32; 4],
    pub rings: [Ring; 6],
    pub satellites: [Satellite; 5],
    pub orbits: [Orbit; 2],
    pub reach: [f32; 4],
    pub signets: [Signet; 2],
    pub bands: [Band; 4],
    pub links: [Connection; 8],
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motif {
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

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mount {
    Base,
    Meridian,
    Crown,
    Weave,
    Nest,
    Bezel,
    Tip,
    Eye,
    West,
    Island,
    Glass,
    Bowl,
    Iris,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Band {
    pub seat: Mount,
    pub tracks: [Mount; 4],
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

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Connection {
    pub from: Mount,
    pub to: Mount,
    pub power: Power,
    #[serde(default)]
    pub bend: f32,
    #[serde(default)]
    pub shell_add: f32,
}

impl Formation {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let data: Layout = serde_json::from_slice(bytes)?;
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
        ensure!(
            data.bands.iter().all(|b| b.scale > 0.),
            "invalid band length"
        );
        for link in data.links {
            ensure!(
                link.from != link.to
                    && [link.bend, link.bend + link.shell_add]
                        .iter()
                        .all(|b| (0.0..=FRAC_PI_2).contains(b)),
                "invalid bridge endpoints or sweep"
            );
        }
        Ok(Self(Arc::new(data)))
    }

    pub fn motifs(&self) -> impl Iterator<Item = Motif> {
        self.0.rings.iter().map(|r| r.motif)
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
