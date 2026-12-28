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
#[derive(Clone, Copy, PartialEq)]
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
    topology: Track,
    light: Track,
    crests: Track,
    beat: Beat,
}

impl Sample {
    fn still(id: Phase) -> Self {
        let track = Track::at(id.weights());
        Self {
            layout: track,
            topology: track,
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
    close: f64,
    from: Sample,
}

impl Rig {
    pub fn new(id: Phase) -> Self {
        Self {
            target: id,
            start: 0.,
            close: 0.,
            from: Sample::still(id),
        }
    }

    pub fn select(&mut self, id: Phase, now: f64) {
        if id == self.target {
            return;
        }
        let mut sample = self.sample(now);
        // Keep the original flattening deadline when changing course.
        // A return to the mounted seals can unfold immediately.
        (self.close, sample.beat) = if sample.topology == Track::at(id.weights()) {
            (0., Beat::Open)
        } else if sample.crests.position == Vec4::ZERO {
            (0., Beat::Arrange)
        } else if sample.beat == Beat::Close {
            (self.close - (now - self.start), Beat::Close)
        } else {
            (CLOSE, Beat::Close)
        };
        self.from = sample;
        self.target = id;
        self.start = now;
    }

    fn sample(&self, now: f64) -> Sample {
        let mut s = self.from;
        let t = now - self.start;
        // A reversal uses the closing time scale: carrying a late, downward
        // velocity across the longer opening would overshoot the plane.
        let (open, duration) = if s.beat == Beat::Open {
            (0., CLOSE)
        } else {
            (self.close + ARRANGE, OPEN)
        };
        if s.beat == Beat::Still || t >= open + duration {
            return Sample::still(self.target);
        }

        // Mounts travel in one stroke. Only the lace and the incident
        // branches wait for the common plane to change their weights.
        let target = self.target.weights();
        s.layout = s.layout.towards(target, t, open + duration);
        if t < self.close {
            s.crests = s.crests.towards(Vec4::ZERO, t, self.close);
            s.light = s.light.towards(s.light.position, t, self.close);
            return s;
        }
        if self.close > 0. {
            s.crests = Track::at(Vec4::ZERO);
            s.light = Track::at(s.light.position);
        }
        if t < open {
            s.beat = Beat::Arrange;
            s.topology = s.topology.towards(target, t - self.close, ARRANGE);
        } else {
            s.beat = Beat::Open;
            s.topology = Track::at(target);
            s.light = s.light.towards(target, t - open, duration);
            s.crests = s.crests.towards(target, t - open, duration);
        }
        s
    }

    pub fn pose(&self, now: f64) -> Pose {
        let sample = self.sample(now);
        let crests = sample.crests.position.clamp(Vec4::ZERO, Vec4::ONE);
        let extrude = crests.element_sum();
        let layout = sample.layout.position;
        let mix = |a, b, c, d| layout.dot(Vec4::new(a, b, c, d));
        // On a two-pose path this is 4u(1-u). Ease the peak so a third
        // destination can't throw the mounts out of frame. Both the
        // excursion and its derivative follow the inherited layout track.
        let spread = 2. * (1. - layout.length_squared());
        let sweep = spread * (1.6 - 0.6 * spread);
        let light = sample.light.position;
        let time = now as f32;
        let mut rings = std::array::from_fn(|i| {
            let (radius, depth, fold, speed, offset) = RINGS[i];
            let (shell_radius, axis, shell_fold, shell_z) = SHELL[i];
            let (full_radius, level, full_fold) = FURNACE[i];
            let meridian = Vec2::from_angle(axis.to_radians()).extend(0.);
            let turn = Vec3::X * mix(0., fold, 0., full_fold).to_radians()
                + meridian * (shell_fold.to_radians() * layout.z);
            // Leave the two discs interleaved until their tilts make room
            // for vertical separation in the fixed poster projection.
            let height = level * layout.w * (0.24 + 0.76 * extrude);
            let twist = [1.36, -1.9, -1.08, 1.65, -1.22, 0.][i] * sweep;
            Disc {
                center: Vec3::new(offset * layout.y + twist * 0.14, height, 0.)
                    + Vec3::Z * mix(depth, depth * 0.24, shell_z, -level * 0.36) * extrude,
                rotation: Quat::from_scaled_axis(turn * extrude),
                // Keep the bezel outside the fixed lunar disc in every layout.
                radius: mix(
                    radius,
                    if i == 5 { radius } else { radius * 0.88 },
                    shell_radius,
                    full_radius,
                ),
                spin: time * speed + i as f32 * 0.34 + twist,
                opacity: 1.,
            }
        });
        let aperture = (0.5 + 0.5 * (time * 2.4).sin()) * crests.y;
        let mut satellites = std::array::from_fn(|i| {
            let (azimuth, step_orbit, radius) = STEPS[i];
            let (wing, orbit, z, angle, wing_radius) = WINGS[i];
            let (longitude, polar, globe_radius) = GLOBE[i];
            let (sin, cos) = polar.to_radians().sin_cos();
            let (bearing, distance, full_z, full_radius) = OUTRIGGERS[i];
            let a = mix(azimuth, wing, longitude.to_radians(), bearing.to_radians())
                + [0.82, 0.68, 0.69, -0.51, 0.88][i] * sweep;
            let radial = Vec2::from_angle(a);
            // Unwrap the polar caps toward the equator as the shell closes.
            // Their XY projection alone would bury the watch in the moon.
            let flat = SHELL_RADIUS - 0.4 * globe_radius;
            let shell_orbit = flat + (SHELL_RADIUS * sin - flat) * extrude;
            // Pull both glass seats inward together to clear the seal at full yaw.
            let xy = radial
                * (mix(step_orbit, orbit, shell_orbit, distance)
                    - [0.18, 0., 0.08, 0.26, 0.06][i] * sweep);
            let depth = mix(0.43, z, SHELL_RADIUS * cos, full_z);
            let fold = mix(0., angle, polar, 18.);
            Disc {
                center: xy.extend(depth * extrude),
                rotation: Quat::from_axis_angle(
                    radial.perp().extend(0.),
                    fold.to_radians() * extrude,
                ),
                radius: mix(radius, wing_radius, globe_radius, full_radius)
                    + if i == 1 { 0.043 * aperture } else { 0. },
                spin: a - time * (0.12 + i as f32 * 0.02),
                opacity: mix(1., 1., 1., 0.95).clamp(0., 1.),
            }
        });
        // Carry the upper bowl around the outside of the lunar disc. Unwrap
        // the two wing bearings through the bottom on the way to the crown.
        let glass = satellites[4];
        let split = (layout.y + layout.w).clamp(0., 1.);
        let angle = mix(0., -1.54, 0., 1.08);
        let swing = Quat::from_rotation_z(angle);
        // Slide on the engraved face until the halves clear each other.
        // Tilting earlier would put one half behind the other's mask.
        let offset =
            swing * glass.center * Vec3::new(1. + 0.43 * sweep * split, 1., 1.) - glass.center;
        let u = (offset.length() / glass.radius - 1.5).clamp(0., 1.);
        let lift = u * u * (3. - 2. * u);
        let turn = Quat::from_rotation_z(angle * lift);
        let mut bowl = Disc {
            center: glass.center + (glass.rotation * offset).lerp(offset, lift),
            rotation: turn * glass.rotation * turn.inverse(),
            spin: glass.spin + split * 0.86,
            ..glass
        };
        // Tip the globe as a unit around the upright moon. The inscribed
        // meridian grazes its lower half, the other two frame the crest.
        let shell = crests.z;
        let orbit = Quat::from_rotation_z(8_f32.to_radians() * shell)
            * Quat::from_rotation_x(-9_f32.to_radians() * shell)
            * Quat::from_rotation_y(-55_f32.to_radians() * shell);
        for disc in rings[..5]
            .iter_mut()
            .chain(&mut satellites)
            .chain([&mut bowl])
        {
            disc.center = orbit * disc.center;
            disc.rotation = orbit * disc.rotation;
        }
        let eye = satellites[1];
        let eccentricity = -0.18 * (layout.y + layout.z).clamp(0., 1.);
        let iris = Disc {
            center: eye.point(Vec2::from_angle(eye.spin) * (eye.radius * eccentricity)),
            radius: eye.radius * (0.69 - 0.16 * aperture),
            ..eye
        };
        let silver = (Vec3::new(174., 184., 204.) * light.x
            + Vec3::new(196., 212., 236.) * light.y
            + Vec3::new(210., 222., 240.) * light.z
            + Vec3::new(240., 242., 248.) * light.w)
            / 255.;
        Pose {
            target: self.target,
            beat: sample.beat,
            extrude,
            layout,
            sweep,
            light_turn: (now / ARRANGE).fract() as f32,
            rings,
            satellites,
            bowl,
            iris,
            split,
            seconds: time,
            tilt: mix(24., 19., 17., 22.).to_radians(),
            yaw: 0.14 * (time * 0.31).sin(),
            arc: mix(0.82, 0.59, 0.72, 0.93) * TAU,
            moon: light.dot(Vec4::new(0., 0.5, 0.75, 1.)).clamp(0., 1.),
            crests: crests.to_array(),
            lace: sample
                .topology
                .position
                .clamp(Vec4::ZERO, Vec4::ONE)
                .to_array(),
            silver,
            accent: silver.lerp(Vec3::new(214., 182., 118.) / 255., crests.w),
            noise: time * 0.25,
            mask: 0.8,
        }
    }
}

// Stable mounting order from the rear dial to the lunar bezel.
// Radius, axial offset, quarter fold (degrees), spin (rad/s), quarter offset.
const RINGS: [(f32, f32, f32, f32, f32); 6] = [
    (1., -0.46, 8., 0.042, -0.085),
    (0.92, -0.29, -9., -0.056, -0.085),
    (0.80, -0.12, 6., 0.065, 0.12),
    (0.69, 0.08, -7., -0.092, 0.12),
    (0.53, 0.23, 8., 0.115, 0.),
    (0.36, 0.38, 0., -0.12, 0.),
];
// Azimuth (rad), orbit, radius. The eye cuts into the rear steps,
// leaving the dark central axis open in front.
const STEPS: [(f32, f32, f32); 5] = [
    (0.54, 1.02, 0.185),
    (1.81, 0.83, 0.122),
    (3.02, 0.94, 0.229),
    (4.76, 0.84, 0.085),
    (5.75, 0.86, 0.122),
];
// Azimuth (rad), orbit, axial offset, fold (degrees), radius.
const WINGS: [(f32, f32, f32, f32, f32); 5] = [
    (0.29, 1.26, 0.19, 25., 0.176),
    (2.20, 0.76, 0.24, 19., 0.384),
    (3.38, 1.08, 0.18, 24., 0.235),
    (4.32, 1.12, 0.16, 15., 0.111),
    (5.57, 0.99, 0.31, 15., 0.174),
];

// Radius, axis azimuth, fold (degrees), depth. Three great circles
// intersect the equator. The last mount always carries the moon.
const SHELL_RADIUS: f32 = 0.96;
const SHELL: [(f32, f32, f32, f32); 6] = [
    (SHELL_RADIUS, 0., 0., 0.),
    (SHELL_RADIUS, 0., 90., 0.),
    (SHELL_RADIUS, 60., 90., 0.),
    (SHELL_RADIUS, 120., 90., 0.),
    (0.768, 0., 0., -0.576),
    (0.37, 0., 0., 0.),
];
// Longitude, polar angle (degrees), seal radius. The iris and glass
// share the near hemisphere, leaving the meridian free between them.
const GLOBE: [(f32, f32, f32); 5] = [
    (25., 96., 0.246),
    (75., 50., 0.421),
    (186., 4., 0.232),
    (299., 38., 0.103),
    (336., 76., 0.35),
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
// Bearing (degrees), distance, depth, radius. Hang the eye and
// hourglass on opposite shoulders of the inverted crown and base.
const OUTRIGGERS: [(f32, f32, f32, f32); 5] = [
    (7., 1.28, 0.09, 0.193),
    (133., 0.94, 0.102, 0.157),
    (177., 1.13, 0.156, 0.181),
    (216., 1.23, 0.13, 0.11),
    (329., 1.087, 0.43, 0.208),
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
    pub bowl: Disc,
    pub iris: Disc,
    pub split: f32,
    pub seconds: f32,
    pub tilt: f32,
    pub yaw: f32,
    pub arc: f32,
    pub extrude: f32,
    pub moon: f32,
    pub crests: [f32; 4],
    pub lace: [f32; 4],
    /// Continuous mount weights in phase order, independent of lace replacement.
    pub layout: Vec4,
    /// In-plane excursion of the mounts, zero in every settled pose.
    pub sweep: f32,
    /// Phase of the travelling light, one turn per arrangement beat.
    pub light_turn: f32,
    pub silver: Vec3,
    pub accent: Vec3,
    pub mask: f32,
    pub noise: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Link {
    pub start: Disc,
    pub end: Disc,
    /// Half the sweep of the flat arc in radians. Zero gives a straight tangent.
    pub bend: f32,
    pub weight: f32,
}

impl Pose {
    // Skew the outbound and return arcs in opposite directions. The
    // offset depends on the moving mounts, never on a discrete target.
    fn swing(&self, amplitude: f32) -> f32 {
        let skew = self.layout.dot(Vec4::new(-0.46, -0.25, 0.46, 0.25));
        self.sweep * (amplitude + skew)
    }

    /// Eccentric script circles and their seals share the bezel plane.
    /// Each seal slides along its own outer arc as the circle turns.
    pub fn orbits(&self) -> [(Disc, Disc); 2] {
        let bezel = self.rings[5];
        let mix = |a, b, c, d| self.layout.dot(Vec4::new(a, b, c, d));
        [
            (
                mix(3.53, 2.69, 2.52, 3.27),
                mix(0.74, 0.89, 0.94, 0.88),
                0.84,
                -1.85,
            ),
            (
                mix(5.25, 5.42, 5.73, 6.13),
                mix(0.693, 0.82, 0.87, 0.84),
                0.33,
                1.95,
            ),
        ]
        .map(|(axis, radius, angle, travel)| {
            let turn = self.swing(travel);
            let a = axis + 0.10 * bezel.spin.sin() + turn * 0.72;
            let track = Disc {
                center: bezel.point(Vec2::from_angle(a) * 0.31),
                radius: radius - 0.13 * self.sweep,
                spin: a,
                ..bezel
            };
            let tip = Disc {
                center: track
                    .point(Vec2::from_angle(a + angle + turn * 0.38) * (0.96 * track.radius)),
                radius: track.radius * 0.147,
                spin: bezel.spin + turn,
                ..bezel
            };
            (track, tip)
        })
    }

    /// The roots follow part of the sweep, stretching the tangent bridges
    /// as the gate and eclipse counter-rotate around the moon.
    pub fn signets(&self) -> [(f32, Disc, Disc); 2] {
        let bezel = self.rings[5];
        let mix = |a, b, c, d| self.layout.dot(Vec4::new(a, b, c, d));
        let reach = 0.94 + (mix(0.098, 0.26, 0.24, 0.29) - 0.32 * self.sweep) * self.extrude;
        [
            (
                mix(0.34, 1.20, 1.25, 0.55),
                mix(0.212, 0.243, 0.268, 0.275),
                mix(0.18, 0.63, 0.19, 0.74),
                0.214,
                -1.31,
            ),
            (
                mix(3.38, 4.32, 4.26, 3.62),
                mix(0.246, 0.27, 0.30, 0.247),
                mix(3.61, 3.79, 3.60, 3.45),
                0.175,
                1.00,
            ),
        ]
        .map(|(bearing, radius, azimuth, size, travel)| {
            let turn = self.swing(travel);
            let a = bearing + 0.09 * bezel.spin.sin() + turn * 0.32;
            let rim = Disc {
                center: bezel.point(Vec2::from_angle(a) * (bezel.radius + radius * 0.78)),
                radius,
                spin: -bezel.spin,
                ..bezel
            };
            let b = azimuth + 0.12 * bezel.spin.cos() + turn;
            let outer = Disc {
                center: bezel.point(Vec2::from_angle(b) * reach),
                radius: size,
                spin: b,
                ..bezel
            };
            (a, rim, outer)
        })
    }

    /// The two halves of each engraved rim can seat independently. Keep
    /// the same letters and shorten the span as they join a larger orbit.
    pub fn bands(&self) -> [(Disc, f32); 4] {
        let [base, meridian, crown, weave, nest, _] = self.rings;
        let [_, eye, _, _, glass] = self.satellites;
        let band = |seat: Disc, tracks: [Disc; 4], scale: f32, angle: f32| {
            let mut center = Vec3::ZERO;
            let mut fold = Vec3::ZERO;
            let mut radius = 0.;
            let mut span = 0.;
            for (weight, track) in self.layout.to_array().into_iter().zip(tracks) {
                center += track.center * weight;
                fold += track.rotation.to_scaled_axis() * weight;
                radius += track.radius * weight;
                span += weight * (scale / track.radius).min(3.08);
            }
            (
                Disc {
                    center,
                    rotation: Quat::from_scaled_axis(fold),
                    radius,
                    spin: seat.spin + angle,
                    opacity: seat.opacity,
                },
                span,
            )
        };
        [
            band(eye, [crown, eye, meridian, crown], 1.35, 0.),
            band(eye, [base, eye, nest, base], 1.35, TAU * 0.5),
            band(self.bowl, [weave, self.bowl, base, self.bowl], 0.94, 0.),
            band(glass, [meridian, glass, weave, glass], 0.94, TAU * 0.5),
        ]
    }

    /// The chord persists. Arc and spurs reconnect in the flat beat.
    /// Only the uprights and glass conduit wait for the crown to lift.
    pub fn links(&self) -> [Link; 8] {
        let [base, _, crown, _, _, bezel] = self.rings;
        let [tip, iris, west, _, glass] = self.satellites;
        let [new, quarter, gibbous, full] = self.lace;
        let power = self.crests[Phase::Full as usize];
        let link = |start: Disc, end: Disc, bend, strength: f32| Link {
            start,
            end,
            bend,
            weight: strength.min(1.) * start.opacity.min(end.opacity),
        };
        [
            link(west, tip, 0., 1.),
            // Bow around the moon even when the globe flattens.
            link(glass, iris, 0.88 + 0.60 * gibbous, quarter + gibbous),
            link(tip, glass, 0., quarter + full),
            link(bezel, west, 0., new + full),
            link(tip, bezel, 0., quarter + gibbous + full),
            link(base, crown, 0., power),
            link(crown, base, 0., power),
            link(glass, self.bowl, 0., power),
        ]
    }
}
