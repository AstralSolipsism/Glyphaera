use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

pub const SCORE: &[u8] = include_bytes!("lib.rs");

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

    fn weights(self) -> Vec4 {
        Vec4::AXES[self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Beat {
    Still,
    Close,
    Arrange,
    Open,
}

const CLOSE: f64 = 0.95;
const ARRANGE: f64 = 1.3;
const OPEN: f64 = 1.35;

// Blend directly between destinations, even when skipping phases.
// A redirect inherits the current weights and their Hermite derivatives.
#[derive(Clone, Copy)]
struct Track {
    position: Vec4,
    velocity: Vec4,
}

impl Track {
    fn at(position: Vec4) -> Self {
        Self {
            position,
            velocity: Vec4::ZERO,
        }
    }

    fn towards(self, end: Vec4, t: f64, duration: f64) -> Self {
        let u = (t / duration) as f32;
        let v = 1. - u;
        let delta = end - self.position;
        let tangent = self.velocity * duration as f32;
        let position = self.position + delta * (u * u * (3. - 2. * u)) + tangent * (u * v * v);
        let velocity = (delta * (6. * u * v) + tangent * (v * (1. - 3. * u))) / duration as f32;
        Self { position, velocity }
    }
}

#[derive(Clone, Copy)]
struct Sample {
    layout: Track,
    light: Track,
    crests: Track,
    beat: Beat,
}

impl Sample {
    fn still(id: Phase) -> Self {
        let track = Track::at(id.weights());
        Self {
            layout: track,
            light: track,
            crests: track,
            beat: Beat::Still,
        }
    }
}

#[derive(Resource)]
pub struct Rig {
    target: Phase,
    start: f64,
    from: Sample,
}

impl Rig {
    pub fn new(id: Phase) -> Self {
        Self {
            target: id,
            start: 0.,
            from: Sample::still(id),
        }
    }

    pub fn select(&mut self, id: Phase, now: f64) {
        if id == self.target {
            return;
        }
        let mut sample = self.sample(now);
        self.target = id;
        if sample.beat == Beat::Close {
            return;
        }
        sample.beat = if sample.crests.position == Vec4::ZERO {
            Beat::Arrange
        } else {
            Beat::Close
        };
        self.from = sample;
        self.start = now;
    }

    fn sample(&self, now: f64) -> Sample {
        let mut s = self.from;
        let mut t = now - self.start;
        if s.beat == Beat::Still {
            return s;
        }
        if s.beat == Beat::Close {
            let light = s.light.position;
            if t < CLOSE {
                s.crests = s.crests.towards(Vec4::ZERO, t, CLOSE);
                s.light = s.light.towards(light, t, CLOSE);
                return s;
            }
            s.crests = Track::at(Vec4::ZERO);
            s.light = Track::at(light);
            s.beat = Beat::Arrange;
            t -= CLOSE;
        }
        let target = self.target.weights();
        if t < ARRANGE {
            s.layout = s.layout.towards(target, t, ARRANGE);
            return s;
        }
        t -= ARRANGE;
        if t < OPEN {
            return Sample {
                layout: Track::at(target),
                light: s.light.towards(target, t, OPEN),
                crests: s.crests.towards(target, t, OPEN),
                beat: Beat::Open,
            };
        }
        Sample::still(self.target)
    }

    pub fn pose(&self, now: f64) -> Pose {
        let sample = self.sample(now);
        let crests = sample.crests.position.clamp(Vec4::ZERO, Vec4::ONE);
        let extrude = crests.element_sum();
        let layout = sample.layout.position;
        let mix = |a, b, c, d| layout.dot(Vec4::new(a, b, c, d));
        let light = sample.light.position;
        let time = now as f32;
        let rings = std::array::from_fn(|i| {
            let (radius, depth, fold, speed) = RINGS[i];
            let (shell_radius, axis, shell_fold, shell_z) = SHELL[i];
            let (full_radius, level, full_fold) = FURNACE[i];
            let meridian = Vec2::from_angle(axis.to_radians()).extend(0.);
            let turn = Vec3::X * mix(0., fold, 0., full_fold).to_radians()
                + meridian * (shell_fold.to_radians() * layout.z);
            // Leave the two discs interleaved until their tilts make room
            // for vertical separation in the fixed poster projection.
            let height = level * layout.w * (0.24 + 0.76 * extrude);
            Disc {
                center: Vec3::Y * height
                    + Vec3::Z * mix(depth, depth * 0.24, shell_z, -level * 0.36) * extrude,
                rotation: Quat::from_scaled_axis(turn * extrude),
                // Keep the bezel outside the fixed lunar disc in every layout.
                radius: mix(
                    radius,
                    if i == 5 { radius } else { radius * 0.88 },
                    shell_radius,
                    full_radius,
                ),
                spin: time * speed + i as f32 * 0.34,
                opacity: 1.,
            }
        });
        let satellites = std::array::from_fn(|i| {
            let (azimuth, orbit, z, angle, radius) = WINGS[i];
            let (longitude, polar) = GLOBE[i];
            let (sin, cos) = polar.to_radians().sin_cos();
            let (bearing, distance) = OUTRIGGERS[i];
            let a = mix(
                azimuth + 0.28,
                azimuth,
                longitude.to_radians(),
                bearing.to_radians(),
            );
            let radial = Vec2::from_angle(a);
            let xy = radial
                * mix(
                    0.92 + 0.11 * azimuth.cos(),
                    orbit,
                    SHELL_RADIUS * sin,
                    distance,
                );
            let depth = mix(0.12, z, SHELL_RADIUS * cos, z * 0.6);
            let fold = mix(0., angle, polar, 18.);
            Disc {
                center: xy.extend(depth * extrude),
                rotation: Quat::from_axis_angle(
                    radial.perp().extend(0.),
                    fold.to_radians() * extrude,
                ),
                radius: radius * mix(0.54, 1., 0.72, 0.76),
                spin: a - time * (0.12 + i as f32 * 0.02),
                opacity: mix([0.88, 0.65, 1., 0.82, 0.92][i], 1., 1., 0.95).clamp(0., 1.),
            }
        });
        let silver = (Vec3::new(174., 184., 204.) * light.x
            + Vec3::new(196., 212., 236.) * light.y
            + Vec3::new(210., 222., 240.) * light.z
            + Vec3::new(240., 242., 248.) * light.w)
            / 255.;
        Pose {
            target: self.target,
            beat: sample.beat,
            extrude,
            rings,
            satellites,
            tilt: mix(24., 19., 20., 22.).to_radians(),
            yaw: 0.14 * (time * 0.31).sin(),
            arc: mix(0.82, 0.59, 0.72, 0.93) * TAU,
            moon: light.dot(Vec4::new(0., 0.5, 0.75, 1.)).clamp(0., 1.),
            crests: crests.to_array(),
            lace: layout.clamp(Vec4::ZERO, Vec4::ONE).to_array(),
            silver,
            accent: silver.lerp(Vec3::new(214., 182., 118.) / 255., crests.w),
            noise: time * 0.25,
            mask: 0.8,
        }
    }
}

// Stable mounting order from the rear dial to the lunar bezel.
// Radius, axial offset, quarter fold (degrees), spin (rad/s).
const RINGS: [(f32, f32, f32, f32); 6] = [
    (1., -0.46, 8., 0.042),
    (0.92, -0.29, -9., -0.056),
    (0.80, -0.12, 6., 0.065),
    (0.69, 0.08, -7., -0.092),
    (0.53, 0.23, 8., 0.115),
    (0.36, 0.38, 0., -0.12),
];
// Azimuth (rad), orbit, axial offset, fold (degrees), radius.
const WINGS: [(f32, f32, f32, f32, f32); 5] = [
    (0.32, 1.04, 0.15, 35., 0.246),
    (1.62, 0.98, -0.19, 49., 0.208),
    (2.98, 1.11, 0.26, 25., 0.262),
    (4.12, 0.99, -0.13, 54., 0.165),
    (5.55, 1.07, 0.16, 40., 0.228),
];

// Radius, axis azimuth, fold (degrees), depth. Three great circles
// intersect the equator. The last mount always carries the moon.
const SHELL_RADIUS: f32 = 0.96;
const SHELL: [(f32, f32, f32, f32); 6] = [
    (SHELL_RADIUS, 0., 0., 0.),
    (SHELL_RADIUS, 0., 90., 0.),
    (SHELL_RADIUS, 60., 90., 0.),
    (SHELL_RADIUS, 120., 90., 0.),
    (0.768, 0., 0., 0.576),
    (0.37, 0., 0., 0.),
];
// Longitude and polar angle (degrees). Each satellite normal points
// along its radius on the same sphere as the great circles.
const GLOBE: [(f32, f32); 5] = [
    (30., 50.),
    (110., 75.),
    (190., 105.),
    (250., 60.),
    (320., 95.),
];
// Radius, height, fold (degrees). The top assembly faces the lower
// one across the moon, a half turn from the base in its local frame.
const FURNACE: [(f32, f32, f32); 6] = [
    (0.78, -0.63, 39.),
    (0.70, -0.63, 39.),
    (0.81, 0.64, -141.),
    (0.70, 0.64, -141.),
    (0.56, -0.63, 39.),
    (0.38, 0., 0.),
];
// Bearing (degrees), distance. Keep the lower seals clear of the glyphs.
const OUTRIGGERS: [(f32, f32); 5] = [
    (12., 1.12),
    (90., 1.03),
    (168., 1.12),
    (217., 1.23),
    (323., 1.23),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Disc {
    pub center: Vec3,
    pub rotation: Quat,
    pub radius: f32,
    pub spin: f32,
    pub opacity: f32,
}

impl Disc {
    pub fn point(self, local: Vec2) -> Vec3 {
        self.center + self.rotation * local.extend(0.)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub target: Phase,
    pub beat: Beat,
    pub rings: [Disc; 6],
    pub satellites: [Disc; 5],
    pub tilt: f32,
    pub yaw: f32,
    pub arc: f32,
    pub extrude: f32,
    pub moon: f32,
    pub crests: [f32; 4],
    pub lace: [f32; 4],
    pub silver: Vec3,
    pub accent: Vec3,
    pub mask: f32,
    pub noise: f32,
}

impl Pose {
    /// Five persistent links. The two external tangents between base and
    /// crown appear as the furnace opens and retire before planar rearrangement.
    pub fn connections(&self) -> impl Iterator<Item = (Disc, Disc, f32)> {
        let [base, _, crown, ..] = self.rings;
        let power = self.crests[Phase::Full as usize];
        self.satellites
            .iter()
            .enumerate()
            .map(|(i, &a)| {
                let b = self.satellites[(i + 1) % self.satellites.len()];
                (a, b, a.opacity.min(b.opacity))
            })
            .chain([(base, crown, power), (crown, base, power)])
    }
}
