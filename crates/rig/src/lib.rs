mod formation;

use bevy::prelude::*;
pub use formation::{
    Branch, Chain, Child, Circle, Connection, DEFAULT_FORMATION, DEFINITION, Drawing, Face, Finial,
    Formation, Instance, Motif, Path, Phase, Playback, Region, Relation, Rib, Rim, Route, Shape,
    Style, Weave,
};
use formation::{Mount, Power};
use std::f32::consts::TAU;

pub const SCORE: &[u8] = include_bytes!("lib.rs");

impl Phase {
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

pub const YAW: f32 = 0.14;
pub const STATIC_TIME: f64 = 2.75;
pub const CLOSE: f64 = 0.95;
const ARRANGE: f64 = 1.3;
const OPEN: f64 = 1.35;
const INSTANCE_PLANES: usize = 48;

/// Per-seat interpretation of the same Hermite channels throughout a flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Joint {
    Offset,
    Tangent {
        axis: Vec2,
    },
    Arc {
        hub: Vec2,
        sweep: f32,
        origin: f32,
    },
    Cell {
        path: usize,
        vertex: usize,
        axis: Vec2,
        tip: Vec2,
    },
}

/// Incircle of the triangle with a diameter from -X to X as its base.
/// Work before rotation so mirrored chambers retain exactly equal radii.
pub fn incircle(point: Vec2) -> (Vec2, f32) {
    let x = Vec2::X.distance(point);
    let y = Vec2::NEG_X.distance(point);
    let perimeter = x + y + 2.;
    let center = (Vec2::X * (y - x) + point * 2.) / perimeter;
    (center, 2. * point.y.abs() / perimeter)
}

fn sample_radius(layout: Vec4, radii: [f32; 4], pull: f32) -> f32 {
    let radii = Vec4::from_array(radii);
    positive_radius(layout.dot(radii) - pull, radii.min_element() - pull)
}

// Inherited velocity can give a departing phase negative weight. Keep the
// original path down to half the smallest radius, then approach zero with
// a reciprocal curve matching both value and slope at the join.
fn positive_radius(radius: f32, minimum: f32) -> f32 {
    let join = (0.5 * minimum).max(f32::MIN_POSITIVE);
    if radius >= join {
        radius.min(f32::MAX)
    } else {
        (join / (2. - radius / join)).max(f32::MIN_POSITIVE)
    }
}

// Blend directly between destinations, even when skipping phases.
// A redirect inherits the current weights and their Hermite derivatives.
#[derive(Clone, Copy, PartialEq)]
pub struct Track {
    pub position: Vec4,
    velocity: Vec4,
}

impl Track {
    pub fn at(position: Vec4) -> Self {
        Self {
            position,
            velocity: Vec4::ZERO,
        }
    }

    pub fn towards(self, end: Vec4, t: f64, duration: f64) -> Self {
        let u = (t / duration) as f32;
        let v = 1. - u;
        let delta = end - self.position;
        let tangent = self.velocity * duration as f32;
        let position = self.position + delta * (u * u * (3. - 2. * u)) + tangent * (u * v * v);
        let velocity = (delta * (6. * u * v) + tangent * (v * (1. - 3. * u))) / duration as f32;
        Self { position, velocity }
    }

    /// The derivative of one channel is (1-u) * (v + (6*delta - 3*v)*u).
    /// A redirect can therefore have at most one interior extremum per channel.
    pub fn turning_point(self, end: Vec4, duration: f64, channel: usize) -> Option<Vec4> {
        let v = self.velocity[channel] * duration as f32;
        if v == 0. {
            return None;
        }
        let delta = end[channel] - self.position[channel];
        let u = v / (3. * v - 6. * delta);
        (u > 0. && u < 1.).then(|| {
            self.towards(end, duration * f64::from(u), duration)
                .position
        })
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
    formation: Formation,
    target: Phase,
    start: f64,
    close: f64,
    from: Sample,
}

impl Rig {
    pub fn new(id: Phase) -> Self {
        Self::with_formation(id, Formation::default())
    }

    pub fn with_formation(id: Phase, formation: Formation) -> Self {
        let id = match formation.playback() {
            Playback::Static => Phase::New,
            Playback::Lunar => id,
        };
        Self {
            formation,
            target: id,
            start: 0.,
            close: 0.,
            from: Sample::still(id),
        }
    }

    pub fn select(&mut self, id: Phase, now: f64) {
        if id == self.target || self.formation.playback() == Playback::Static {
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
        self.pose_with_offsets(now, &[])
    }

    /// Parent-local XYZ and extra hinge angle in degrees, in child order.
    pub fn pose_with_offsets(&self, now: f64, offsets: &[Vec4]) -> Pose {
        self.pose_with_joints(now, offsets, &[])
    }

    pub fn pose_with_joints(&self, now: f64, offsets: &[Vec4], joints: &[Option<Joint>]) -> Pose {
        let now = match self.formation.playback() {
            Playback::Static => STATIC_TIME,
            Playback::Lunar => now,
        };
        // Bound fan-out by the additional sorting planes, including repeated
        // references. A collapsed seat still participates in the parent's links.
        let mut remaining = INSTANCE_PLANES;
        self.formation.evaluate(
            now,
            self.target,
            self.sample(now),
            &mut remaining,
            offsets,
            joints,
        )
    }
}

impl Formation {
    /// The common reference frame for fitting, screening and dressing a layout.
    pub fn initial_pose(&self) -> Pose {
        Rig::with_formation(Phase::New, self.clone()).pose(STATIC_TIME)
    }

    fn evaluate(
        &self,
        now: f64,
        target: Phase,
        sample: Sample,
        remaining: &mut usize,
        offsets: &[Vec4],
        joints: &[Option<Joint>],
    ) -> Pose {
        let crests = sample.crests.position.clamp(Vec4::ZERO, Vec4::ONE);
        let extrude = crests.element_sum();
        let layout = sample.layout.position;
        let data = &self.0;
        let mix = |values| layout.dot(Vec4::from_array(values));
        // On a two-pose path this is 4u(1-u). Ease the peak so a third
        // destination can't throw the mounts out of frame. Both the
        // excursion and its derivative follow the inherited layout track.
        let spread = 2. * (1. - layout.length_squared());
        let sweep = spread * (1.6 - 0.6 * spread);
        let light = sample.light.position;
        let time = now as f32;
        let mut rings: Vec<_> = data
            .rings
            .iter()
            .enumerate()
            .map(|(i, ring)| {
                let [new, quarter, shell, full] = ring.fold_deg;
                let meridian = Vec2::from_angle(ring.axis_deg.to_radians()).extend(0.);
                let turn = Vec3::X * mix([new, quarter, 0., full]).to_radians()
                    + meridian * (shell.to_radians() * layout.z);
                // Leave the two discs interleaved until their tilts make room
                // for vertical separation in the fixed poster projection.
                let height = ring.height * layout.w * (0.24 + 0.76 * extrude);
                let twist = ring.twist * sweep;
                Disc {
                    center: Vec3::new(ring.offset * layout.y + twist * 0.14, height, 0.)
                        + Vec3::Z * mix(ring.depth) * extrude,
                    rotation: Quat::from_scaled_axis(turn * extrude),
                    radius: sample_radius(layout, ring.radius, 0.),
                    spin: time * ring.speed + i as f32 * 0.34 + twist,
                    opacity: 1.,
                }
            })
            .collect();
        let aperture = (0.5 + 0.5 * (time * 2.4).sin()) * crests.y;
        let mut satellites: Vec<_> = data
            .satellites
            .iter()
            .enumerate()
            .map(|(i, satellite)| {
                let shell = Phase::Gibbous as usize;
                let equator = data.rings[0].radius[shell];
                let (sin, cos) = satellite.fold_deg[shell].to_radians().sin_cos();
                let a = mix(satellite.bearing) + satellite.swing * sweep;
                let radial = Vec2::from_angle(a);
                // Unwrap the polar caps toward the equator as the shell closes.
                // Their XY projection alone would bury the watch in the moon.
                let flat = equator - 0.4 * satellite.radius[shell];
                let shell_orbit = flat + (equator * sin - flat) * extrude;
                let [step, wing, full] = satellite.orbit;
                let xy = radial * (mix([step, wing, shell_orbit, full]) - satellite.pull * sweep);
                let [step, wing, full] = satellite.depth;
                let depth = mix([step, wing, equator * cos, full]);
                let fold = mix(satellite.fold_deg);
                Disc {
                    center: xy.extend(depth * extrude),
                    rotation: Quat::from_axis_angle(
                        radial.perp().extend(0.),
                        fold.to_radians() * extrude,
                    ),
                    radius: sample_radius(layout, satellite.radius, 0.)
                        + if i == 1 { 0.043 * aperture } else { 0. },
                    spin: a - time * (0.12 + i as f32 * 0.02),
                    opacity: mix([1., 1., 1., 0.95]).clamp(0., 1.),
                }
            })
            .collect();
        let split = (layout.y + layout.w).clamp(0., 1.);
        let mut bowl = satellites.get(4).map(|&glass| {
            // Carry the upper bowl around the outside of the lunar disc. Unwrap
            // the two wing bearings through the bottom on the way to the crown.
            let angle = mix(data.bowl_turn);
            let swing = Quat::from_rotation_z(angle);
            // Slide on the engraved face until the halves clear each other.
            // Tilting earlier would put one half behind the other's mask.
            let offset =
                swing * glass.center * Vec3::new(1. + 0.43 * sweep * split, 1., 1.) - glass.center;
            let u = (offset.length() / glass.radius - 1.5).clamp(0., 1.);
            let lift = u * u * (3. - 2. * u);
            let turn = Quat::from_rotation_z(angle * lift);
            Disc {
                center: glass.center + (glass.rotation * offset).lerp(offset, lift),
                rotation: turn * glass.rotation * turn.inverse(),
                spin: glass.spin + split * 0.86,
                ..glass
            }
        });
        // Tip the globe as a unit around the upright moon. The inscribed
        // meridian grazes its lower half, the other two frame the crest.
        let shell = crests.z;
        let [x, y, z] = data.shell_xyz_deg.map(f32::to_radians);
        let orbit = Quat::from_rotation_z(z * shell)
            * Quat::from_rotation_x(x * shell)
            * Quat::from_rotation_y(y * shell);
        let core = rings.len() - 1;
        for disc in rings[..core]
            .iter_mut()
            .chain(&mut satellites)
            .chain(&mut bowl)
        {
            disc.center = orbit * disc.center;
            disc.rotation = orbit * disc.rotation;
        }
        let iris = satellites.get(1).map(|&eye| {
            let eccentricity = -0.18 * (layout.y + layout.z).clamp(0., 1.);
            Disc {
                center: eye.point(Vec2::from_angle(eye.spin) * (eye.radius * eccentricity)),
                radius: eye.radius * (0.69 - 0.16 * aperture),
                ..eye
            }
        });
        let silver = (Vec3::new(174., 184., 204.) * light.x
            + Vec3::new(196., 212., 236.) * light.y
            + Vec3::new(210., 222., 240.) * light.z
            + Vec3::new(240., 242., 248.) * light.w)
            / 255.;
        let mut pose = Pose {
            formation: self.clone(),
            target,
            instances: Vec::new(),
            beat: sample.beat,
            extrude,
            layout,
            sweep,
            light_turn: (now / ARRANGE).fract() as f32,
            rings,
            satellites,
            hinges: Vec::new(),
            boundary: None,
            bowl,
            iris,
            split,
            seconds: time,
            tilt: mix(data.tilt_deg).to_radians(),
            yaw: data
                .yaw_deg
                .map_or_else(|| YAW * (time * 0.31).sin(), f32::to_radians),
            arc: mix(data.arc_turns) * TAU,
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
        };
        pose.satellites.reserve(data.children.len());
        for (i, child) in data.children.iter().enumerate() {
            let parent = pose.mount(&child.parent);
            // Orbit carries the hinge, not the engraving or the flat bridge frame.
            let bearing = parent.spin + time * child.orbit_speed;
            let mut axis = Vec2::from_angle(bearing + child.axis_deg.to_radians());
            let [x, y, z] = child.offset;
            let xy = Vec2::new(x, y)
                + Vec2::new(
                    mix(child.shift.map(|v| v[0])),
                    mix(child.shift.map(|v| v[1])),
                );
            // Planar shifts persist through arrangement. Only the mounted
            // phase contributes lift and fold, including on a mid-open reversal.
            let mut local = xy.extend(z * extrude);
            for (delta, weight) in child.unfold.iter().zip(pose.crests) {
                local += Vec3::from_array(*delta) * weight;
            }
            let extra = offsets.get(i).copied().unwrap_or_default();
            let mut scale = child.scale;
            let joint = joints.get(i).copied().flatten().unwrap_or(Joint::Offset);
            match joint {
                Joint::Offset => local += extra.truncate(),
                Joint::Tangent { axis: tangent } => {
                    axis = Vec2::from_angle(bearing).rotate(tangent)
                }
                Joint::Arc { hub, sweep, .. } => {
                    let radial = Vec2::from_angle((extra.x * sweep).to_radians())
                        .rotate(local.truncate() - hub);
                    if extra.x != 0. {
                        local = (hub + radial).extend(local.z);
                    }
                    axis = Vec2::from_angle(bearing).rotate(radial.normalize().perp());
                }
                Joint::Cell {
                    path,
                    vertex,
                    axis: chord,
                    tip,
                } => {
                    axis = Vec2::from_angle(bearing).rotate(chord);
                    if extra.xy() != Vec2::ZERO {
                        let point = tip + extra.xy();
                        let (center, radius) = incircle(point);
                        local = chord.rotate(center).extend(local.z);
                        scale = radius;
                        let motif = pose
                            .boundary
                            .get_or_insert_with(|| Box::new(data.rings[0].motif.clone()));
                        if let Motif::Drawing(d) = motif.as_mut()
                            && let Shape::Fold(v) = &mut d.paths[path].shape
                        {
                            // The stored endpoint is the chord axis before the path's scale and turn.
                            v[vertex] = Vec2::from(v[vertex + 1]).rotate(point).into();
                        }
                    }
                }
            }
            if joint != Joint::Offset && extra.w != 0. {
                pose.hinges.push(pose.satellites.len());
            }
            let offset = Vec2::from_angle(bearing)
                .rotate(local.truncate())
                .extend(local.z);
            let fold = child.fold_deg.to_radians() * extrude
                + crests.dot(child.fold_delta_deg.into()).to_radians()
                + extra.w.to_radians();
            pose.satellites.push(Disc {
                center: parent.center + parent.rotation * (offset * parent.radius),
                rotation: parent.rotation * Quat::from_axis_angle(axis.extend(0.), fold),
                radius: parent.radius * scale,
                spin: parent.spin + time * child.speed,
                opacity: parent.opacity,
            });
            let Some(instance) = &child.instance else {
                continue;
            };
            let local = &data.formations[&instance.formation];
            let layout = &local.0;
            let cost = layout.rings.len()
                + layout.satellites.len()
                + layout.children.len()
                + usize::from(layout.mounts.get("bowl") == Some(&Mount::Bowl));
            if cost <= *remaining {
                *remaining -= cost;
                let time = now * f64::from(instance.rate.unwrap_or(1.));
                pose.instances.push((
                    pose.satellites.len() - 1,
                    local.evaluate(time, target, sample, remaining, &[], &[]),
                ));
            }
        }
        pose
    }
}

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
    pub formation: Formation,
    pub target: Phase,
    pub beat: Beat,
    pub rings: Vec<Disc>,
    pub satellites: Vec<Disc>,
    /// Satellite indices of seats folding about their center on the first ring.
    pub hinges: Vec<usize>,
    /// First-ring geometry when a wall moves. The saved score stays immutable.
    pub boundary: Option<Box<Motif>>,
    /// Satellite index and pose in that spinning seat's unit frame.
    pub instances: Vec<(usize, Pose)>,
    pub bowl: Option<Disc>,
    pub iris: Option<Disc>,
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
    pub fn motifs(&self) -> impl Iterator<Item = &Motif> {
        self.formation.motifs().enumerate().map(|(i, motif)| {
            if i == 0 {
                self.boundary.as_deref().unwrap_or(motif)
            } else {
                motif
            }
        })
    }

    pub fn radius(&self, values: [f32; 4]) -> f32 {
        sample_radius(self.layout, values, 0.)
    }

    pub fn core(&self) -> Disc {
        *self.rings.last().unwrap()
    }

    // Skew the outbound and return arcs in opposite directions. The
    // offset depends on the moving mounts, never on a discrete target.
    fn swing(&self, amplitude: f32) -> f32 {
        let skew = self.layout.dot(Vec4::new(-0.46, -0.25, 0.46, 0.25));
        self.sweep * (amplitude + skew)
    }

    /// Eccentric script circles and their seals share the bezel plane.
    /// Each seal slides along its own outer arc as the circle turns.
    pub fn orbits(&self) -> impl ExactSizeIterator<Item = (Disc, Disc)> {
        let bezel = self.core();
        self.formation.0.orbits.iter().map(move |orbit| {
            let axis = self.layout.dot(orbit.axis.into());
            let pull = formation::ORBIT_PULL * self.sweep;
            let turn = self.swing(orbit.travel);
            let a = axis + 0.10 * bezel.spin.sin() + turn * 0.72;
            let track = Disc {
                center: bezel.point(Vec2::from_angle(a) * 0.31),
                radius: sample_radius(self.layout, orbit.radius, pull),
                spin: a,
                ..bezel
            };
            let tip = Disc {
                center: track
                    .point(Vec2::from_angle(a + orbit.angle + turn * 0.38) * (0.96 * track.radius)),
                radius: track.radius * 0.147,
                spin: bezel.spin + turn,
                ..bezel
            };
            (track, tip)
        })
    }

    /// The roots follow part of the sweep, stretching the tangent bridges
    /// as the gate and eclipse counter-rotate around the moon.
    pub fn signets(&self) -> impl ExactSizeIterator<Item = (f32, Disc, Disc)> {
        let bezel = self.core();
        let mix = |values| self.layout.dot(Vec4::from_array(values));
        let reach = 0.94 + (mix(self.formation.0.reach) - 0.32 * self.sweep) * self.extrude;
        self.formation.0.signets.iter().map(move |signet| {
            let bearing = mix(signet.bearing);
            let radius = sample_radius(self.layout, signet.radius, 0.);
            let azimuth = mix(signet.azimuth);
            let turn = self.swing(signet.travel);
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
                radius: signet.size,
                spin: b,
                ..bezel
            };
            (a, rim, outer)
        })
    }

    /// The two halves of each engraved rim can seat independently. Keep
    /// the same letters and shorten the span as they join a larger orbit.
    pub fn bands(&self) -> impl ExactSizeIterator<Item = (Disc, f32)> {
        self.formation.0.bands.iter().map(|band| {
            let seat = self.mount(&band.seat);
            let tracks = band.tracks.each_ref().map(|m| self.mount(m));
            let mut center = Vec3::ZERO;
            let mut fold = Vec3::ZERO;
            let mut radius = 0.;
            let mut minimum = f32::MAX;
            let mut span = 0.;
            for (weight, track) in self.layout.to_array().into_iter().zip(tracks) {
                center += track.center * weight;
                fold += track.rotation.to_scaled_axis() * weight;
                radius += track.radius * weight;
                minimum = minimum.min(track.radius);
                span += weight * (band.scale / track.radius).min(3.08);
            }
            (
                Disc {
                    center,
                    rotation: Quat::from_scaled_axis(fold),
                    radius: positive_radius(radius, minimum),
                    spin: seat.spin + band.angle,
                    opacity: seat.opacity,
                },
                span,
            )
        })
    }

    /// Cut into the host plane, independent of the viewing angle and spin.
    pub fn sockets<'a>(
        &'a self,
        host: Disc,
        drawing: &'a Drawing,
    ) -> impl Iterator<Item = Disc> + 'a {
        let normal = host.rotation * Vec3::Z;
        drawing.sockets.iter().map(move |(id, scale)| {
            let seat = self.mount(id);
            Disc {
                center: seat.center - normal * normal.dot(seat.center - host.center),
                radius: seat.radius * scale,
                ..host
            }
        })
    }

    fn mount(&self, id: &str) -> Disc {
        match self.formation.0.mounts[id] {
            Mount::Ring(i) => self.rings[i],
            Mount::Satellite(i) => self.satellites[i],
            Mount::Bowl => self.bowl.unwrap(),
            Mount::Iris => self.iris.unwrap(),
        }
    }

    /// Resolve all anchors against this instance and this frame only.
    pub fn routes(&self) -> impl ExactSizeIterator<Item = (Link, Route<Disc>)> {
        self.links().zip(self.formation.0.links.iter().map(|link| {
            match &link.route {
                Route::Tangent => Route::Tangent,
                Route::Rib(r) => Route::Rib(*r),
                Route::Beam {
                    gauge,
                    branches,
                    rim,
                } => Route::Beam {
                    gauge: *gauge,
                    rim: *rim,
                    branches: branches
                        .iter()
                        .map(|b| Branch {
                            at: b.at,
                            to: self.mount(&b.to),
                        })
                        .collect(),
                },
                Route::Arc { via, width } => Route::Arc {
                    via: self.mount(via),
                    width: *width,
                },
            }
        }))
    }

    pub fn links(&self) -> impl ExactSizeIterator<Item = Link> {
        self.formation.0.links.iter().map(|link| {
            let start = self.mount(&link.from);
            let end = self.mount(&link.to);
            let strength = match link.power {
                Power::Always => 1.,
                Power::Lace(active) => active
                    .into_iter()
                    .zip(self.lace)
                    .filter_map(|(on, weight)| on.then_some(weight))
                    .sum(),
                Power::Crest(id) => self.crests[id as usize],
            };
            Link {
                start,
                end,
                bend: link.bend + link.shell_add * self.lace[Phase::Gibbous as usize],
                weight: strength.min(1.) * start.opacity.min(end.opacity),
            }
        })
    }
}
