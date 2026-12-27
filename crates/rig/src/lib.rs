use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, TAU};

pub const SCORE: &[u8] = include_bytes!("lib.rs");

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Phase {
    #[serde(rename = "01")]
    New,
    #[serde(rename = "02")]
    Quarter,
}

impl Phase {
    fn value(self) -> f32 {
        match self {
            Self::New => 0.,
            Self::Quarter => 1.,
        }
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

// x = planar layout, y = extrusion, z = lunar progression. A redirect inherits
// the derivative of the interrupted segment, including a reversal mid-fold.
#[derive(Clone, Copy)]
struct Sample {
    position: Vec3,
    velocity: Vec3,
    beat: Beat,
}

impl Sample {
    fn at(position: Vec3, beat: Beat) -> Self {
        Self {
            position,
            velocity: Vec3::ZERO,
            beat,
        }
    }

    fn towards(self, end: Vec3, t: f64, duration: f64) -> Self {
        let u = (t / duration) as f32;
        let v = 1. - u;
        let delta = end - self.position;
        let tangent = self.velocity * duration as f32;
        let position = self.position + delta * (u * u * (3. - 2. * u)) + tangent * (u * v * v);
        let velocity = (delta * (6. * u * v) + tangent * (v * (1. - 3. * u))) / duration as f32;
        Self {
            position,
            velocity,
            ..self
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
            from: Sample::at(Vec3::new(id.value(), 1., id.value()), Beat::Still),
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
        sample.beat = if sample.position.y == 0. {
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
            let flat = s.position.with_y(0.);
            if t < CLOSE {
                return s.towards(flat, t, CLOSE);
            }
            s = Sample::at(flat, Beat::Arrange);
            t -= CLOSE;
        }
        let layout = s.position.with_x(self.target.value());
        if t < ARRANGE {
            return s.towards(layout, t, ARRANGE);
        }
        let end = Vec3::new(layout.x, 1., self.target.value());
        if t < ARRANGE + OPEN {
            return Sample::at(layout, Beat::Open).towards(end, t - ARRANGE, OPEN);
        }
        Sample::at(end, Beat::Still)
    }

    pub fn pose(&self, now: f64) -> Pose {
        let sample = self.sample(now);
        let [layout, extrude, phase] = sample.position.clamp(Vec3::ZERO, Vec3::ONE).to_array();
        let mix = |a: f32, b: f32| a + (b - a) * layout;
        let time = now as f32;
        let rings = std::array::from_fn(|i| {
            let (radius, depth, fold, speed) = RINGS[i];
            Disc {
                center: Vec3::Z * mix(depth, depth * 0.24) * extrude,
                rotation: Quat::from_rotation_x(mix(0., fold).to_radians() * extrude),
                radius: radius * mix(1., 0.88),
                spin: time * speed + i as f32 * 0.34,
                opacity: 1.,
            }
        });
        let satellites = std::array::from_fn(|i| {
            let (azimuth, orbit, z, angle, radius) = WINGS[i];
            let a = (azimuth + (1. - layout) * 0.28).rem_euclid(TAU);
            let xy = Vec2::from_angle(a) * mix(0.76, orbit);
            let tangent = Vec2::from_angle(a + FRAC_PI_2).extend(0.);
            Disc {
                center: xy.extend(mix(0.12, z) * extrude),
                rotation: Quat::from_axis_angle(tangent, angle.to_radians() * layout * extrude),
                radius: radius * mix(0.54, 1.),
                spin: a - time * (0.12 + i as f32 * 0.02),
                opacity: mix(if i == 2 { 0.9 } else { 0. }, 1.),
            }
        });
        Pose {
            target: self.target,
            beat: sample.beat,
            extrude,
            rings,
            satellites,
            tilt: mix(24., 19.).to_radians(),
            yaw: 0.14 * (time * 0.31).sin(),
            arc: mix(0.82, 0.59) * TAU,
            moon: phase * 0.5,
            crests: [(1. - layout) * extrude, layout * extrude],
            silver: Vec3::new(174., 184., 204.).lerp(Vec3::new(196., 212., 236.), phase) / 255.,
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
    pub crests: [f32; 2],
    pub silver: Vec3,
    pub mask: f32,
    pub noise: f32,
}
