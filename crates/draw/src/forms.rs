pub(crate) mod planar;

use crate::{
    Camera, Frame, POSTER_SIZE, Playback, Pose, Rotation, Scene, Spatial,
    generate::{quality, relations},
    rotation::{Spin, check},
};
use anyhow::{Context, Result, ensure};
use bevy::math::{Vec2, Vec4};
use rig::{Joint, Relation, Rig, Track};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Redirect {
    Target,
    Settled,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Form {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    regions: BTreeMap<String, [f32; 4]>,
    #[serde(default)]
    offsets: BTreeMap<String, [f32; 4]>,
    #[serde(default)]
    tangent_fold: BTreeMap<String, f32>,
    #[serde(default)]
    along_arc: BTreeMap<String, [f32; 2]>,
    #[serde(default)]
    cell_tip: BTreeMap<String, [f32; 3]>,
    #[serde(default)]
    arrive: BTreeMap<String, f64>,
    #[serde(default)]
    to: Vec<String>,
}

/// Each named form overrides only the seats that differ from the static frame.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Forms {
    initial: String,
    redirect: Redirect,
    seconds: f64,
    forms: BTreeMap<String, Form>,
    #[serde(default)]
    front_of: Vec<[String; 2]>,
}

struct Node {
    offsets: Vec<Vec4>,
    durations: Vec<f64>,
    to: Vec<String>,
}

struct Flight {
    settled: String,
    target: String,
    from: Vec<Track>,
    elapsed: f64,
}

struct Graph {
    nodes: BTreeMap<String, Node>,
    redirect: Redirect,
    duration: f64,
    flight: Flight,
}

pub(super) struct Player {
    graph: Graph,
    layers: Vec<[usize; 2]>,
    joints: Vec<Option<Joint>>,
}

// Screen the signed parameters before projection can hide a wrap through
// the missing sector or an inverted triangle on the far side of the chord.
fn check_joint(joint: Joint, value: Vec4) -> Result<()> {
    match joint {
        Joint::Arc { origin, sweep, .. } if sweep.abs() < 360. => {
            let epsilon = crate::geometry::COPLANAR;
            ensure!(
                (-epsilon..=1. + epsilon).contains(&(origin + value.x)),
                "off arc"
            );
        }
        Joint::Cell { tip, .. } => ensure!(tip.y + value.y > 0., "inverted cell"),
        _ => {}
    }
    Ok(())
}

// Forms share reachability, per-channel clocks and the entire Hermite flight.
// Each binding supplies its own coordinates and screens the resulting paths.
impl Graph {
    fn bind(
        asset: &Forms,
        count: usize,
        index: impl Fn(&str) -> Result<usize>,
        mut bind: impl FnMut(&str, &Form, &mut [Vec4]) -> Result<()>,
    ) -> Result<Self> {
        let duration = asset.seconds;
        ensure!(
            (duration as f32).is_normal() && duration > 0.,
            "invalid transition duration"
        );
        let mut nodes = BTreeMap::new();
        let mut pending = BTreeSet::from([asset.initial.clone()]);
        while let Some(name) = pending.pop_first() {
            if nodes.contains_key(&name) {
                continue;
            }
            let form = asset
                .forms
                .get(&name)
                .with_context(|| format!("unknown form {name}"))?;
            let mut offsets = vec![Vec4::ZERO; count];
            bind(&name, form, &mut offsets)?;
            let mut durations = vec![duration; count];
            for (seat, &seconds) in &form.arrive {
                ensure!(
                    (seconds as f32).is_normal() && seconds > 0. && seconds <= duration,
                    "form {name}: invalid arrival time for {seat}"
                );
                durations[index(seat)?] = seconds;
            }
            pending.extend(form.to.iter().cloned());
            nodes.insert(
                name,
                Node {
                    offsets,
                    durations,
                    to: form.to.clone(),
                },
            );
        }
        Ok(Self {
            nodes,
            redirect: asset.redirect,
            duration,
            flight: Flight {
                settled: asset.initial.clone(),
                target: asset.initial.clone(),
                from: vec![],
                elapsed: duration,
            },
        })
    }

    fn sample(&self, f: &Flight, t: f64) -> Vec<Track> {
        let node = &self.nodes[&f.target];
        if t >= self.duration {
            return node.offsets.iter().copied().map(Track::at).collect();
        }
        f.from
            .iter()
            .zip(&node.offsets)
            .zip(&node.durations)
            .map(|((track, &to), &duration)| {
                if t >= duration {
                    Track::at(to)
                } else {
                    track.towards(to, t, duration)
                }
            })
            .collect()
    }

    fn positions(&self, f: &Flight, t: f64) -> Vec<Vec4> {
        self.sample(f, t).into_iter().map(|v| v.position).collect()
    }

    pub(super) fn transitioning(&self) -> bool {
        self.flight.elapsed < self.duration
    }

    pub(super) fn advance(&mut self, delta: f64) {
        let f = &mut self.flight;
        f.elapsed = (f.elapsed + delta).min(self.duration);
        if f.elapsed >= self.duration && f.settled != f.target {
            f.settled.clone_from(&f.target)
        }
    }

    fn next(
        &self,
        name: &str,
        spin: Option<&Spin>,
        check: impl FnOnce(&Flight) -> Result<()>,
    ) -> Result<Option<Flight>> {
        let f = &self.flight;
        if name == f.target {
            return Ok(None);
        }
        let source = match self.redirect {
            Redirect::Target => &f.target,
            Redirect::Settled if name == f.settled => &f.target,
            Redirect::Settled => &f.settled,
        };
        ensure!(
            self.nodes[source].to.iter().any(|n| n == name),
            "no edge {source} -> {name}"
        );
        let next = Flight {
            settled: f.settled.clone(),
            target: name.into(),
            from: self.sample(f, f.elapsed),
            elapsed: 0.,
        };
        // A settled edge without spin was screened at bind time. Redirects
        // inherit velocity and a running spin can start at a different phase.
        if self.transitioning() || spin.is_some() {
            check(&next)?;
        }
        Ok(Some(next))
    }

    fn check_path(
        &self,
        f: &Flight,
        rotation: Option<&Spin>,
        check: impl Fn(f64) -> Result<()>,
    ) -> Result<()> {
        let remaining = self.duration - f.elapsed;
        let steps = rotation.map_or(24, |spin| {
            let r = spin.rotation;
            // Bound the per-input screen to one cycle worth of rotation samples.
            (remaining / r.period * r.steps() as f64)
                .ceil()
                .clamp(24., r.steps().max(24) as f64) as usize
        });
        for step in 0..=steps {
            let dt = remaining * step as f64 / steps as f64;
            check(dt)
                .with_context(|| format!("{} -> {} at {step}/{steps}", f.settled, f.target))?;
        }
        Ok(())
    }

    fn validate(
        &self,
        endpoint: impl Fn(&str, &[Vec4]) -> Result<()>,
        path: impl Fn(&Flight) -> Result<()>,
    ) -> Result<()> {
        for (name, node) in &self.nodes {
            endpoint(name, &node.offsets)?;
            for target in &node.to {
                let f = Flight {
                    settled: name.clone(),
                    target: target.clone(),
                    from: node.offsets.iter().copied().map(Track::at).collect(),
                    elapsed: 0.,
                };
                path(&f)?;
            }
        }
        if self.transitioning() {
            path(&self.flight)?;
        }
        Ok(())
    }
}

impl Player {
    fn bind(asset: &Forms, base: &Pose) -> Result<Self> {
        ensure!(
            base.formation.playback() == Playback::Static,
            "forms require a static composition"
        );
        let children = base.formation.children();
        let first = base.formation.chains().count();
        let seat_index = |id: &str| {
            base.formation
                .seat_index(id)
                .and_then(|i| i.checked_sub(first))
                .with_context(|| format!("unknown seat {id} ({} direct seats)", children.len()))
        };
        let mut layers = Vec::new();
        for [front, back] in &asset.front_of {
            ensure!(front != back, "same plate in layer pair");
            let pair = [seat_index(front)?, seat_index(back)?];
            ensure!(
                pair.iter().all(|&i| children[i].face == rig::Face::Plate),
                "front_of requires two plates"
            );
            layers.push(pair.map(|i| first + i));
        }
        let mut joints = vec![None; children.len()];
        let graph = Graph::bind(asset, children.len(), seat_index, |name, form, offsets| {
            ensure!(
                form.regions.is_empty(),
                "form {name}: planar regions require a print"
            );
            let mut bind = |seat: &str, joint: Joint, value: Vec4| -> Result<()> {
                let i = seat_index(seat).with_context(|| format!("form {name}"))?;
                if joint != Joint::Offset {
                    check_joint(joint, value).with_context(|| format!("form {name}: {seat}"))?;
                    let child = &children[i];
                    ensure!(
                        base.formation.ring_index(&child.parent) == Some(0)
                            && child.orbit_speed == 0.,
                        "form {name}: {seat} requires a direct drawing mount"
                    );
                }
                ensure!(
                    joints[i].is_none_or(|prior| prior == joint),
                    "form {name}: conflicting motion for {seat}"
                );
                joints[i] = Some(joint);
                offsets[i] = value;
                Ok(())
            };
            for (seat, delta) in &form.offsets {
                bind(seat, Joint::Offset, Vec4::from_array(*delta))?;
            }
            for (seat, &fold) in &form.tangent_fold {
                let joint = relations::tangent(base, seat)
                    .map_err(anyhow::Error::msg)
                    .with_context(|| format!("form {name}: {seat}"))?;
                bind(seat, joint, Vec4::new(0., 0., 0., fold))?;
            }
            for (seat, &[travel, fold]) in &form.along_arc {
                let joint = relations::arc(base, seat)
                    .map_err(anyhow::Error::msg)
                    .with_context(|| format!("form {name}: {seat}"))?;
                bind(seat, joint, Vec4::new(travel, 0., 0., fold))?;
            }
            for (seat, &[x, y, fold]) in &form.cell_tip {
                let (joint, tip) = relations::cell(base, seat)
                    .map_err(anyhow::Error::msg)
                    .with_context(|| format!("form {name}: {seat}"))?;
                let target = Vec2::new(x, y);
                ensure!(
                    target.length_squared() <= 1.,
                    "form {name}: {seat} tip outside upper half-disc"
                );
                bind(seat, joint, (target - tip).extend(0.).extend(fold))?;
            }
            Ok(())
        })?;
        Ok(Self {
            graph,
            joints,
            layers,
        })
    }

    // Keep the flight in joint coordinates. The new frame owns the axes,
    // while surviving IDs retain the original curves, velocities and timing.
    fn rebind(&self, base: &Pose, prior: &[Option<usize>]) -> Result<Self> {
        let mut joints = Vec::new();
        for (seat, old) in base.formation.children().iter().zip(prior) {
            let joint = match old.and_then(|i| self.joints[i]) {
                Some(Joint::Arc { .. }) => {
                    Some(relations::arc(base, &seat.id).map_err(anyhow::Error::msg)?)
                }
                Some(Joint::Cell { .. }) => Some(
                    relations::cell(base, &seat.id)
                        .map_err(anyhow::Error::msg)?
                        .0,
                ),
                Some(Joint::Tangent { .. }) => {
                    Some(relations::tangent(base, &seat.id).map_err(anyhow::Error::msg)?)
                }
                other => other,
            };
            joints.push(joint);
        }
        let mut nodes = BTreeMap::new();
        for (name, node) in &self.graph.nodes {
            let offsets: Vec<_> = prior
                .iter()
                .map(|old| old.map_or(Vec4::ZERO, |i| node.offsets[i]))
                .collect();
            for (&joint, &value) in joints.iter().zip(&offsets) {
                if let Some(joint) = joint {
                    check_joint(joint, value)?;
                    if let Joint::Cell { tip, .. } = joint {
                        ensure!(
                            (tip + value.truncate().truncate()).length_squared() <= 1.,
                            "edited tip outside cell"
                        );
                    }
                }
            }
            nodes.insert(
                name.clone(),
                Node {
                    offsets,
                    durations: prior
                        .iter()
                        .map(|old| old.map_or(self.graph.duration, |i| node.durations[i]))
                        .collect(),
                    to: node.to.clone(),
                },
            );
        }
        let index = |i| {
            prior
                .iter()
                .position(|old| *old == Some(i))
                .context("missing layer endpoint")
        };
        let layers = self
            .layers
            .iter()
            .map(|&[a, b]| Ok([index(a)?, index(b)?]))
            .collect::<Result<_>>()?;
        let f = &self.graph.flight;
        let from = prior
            .iter()
            .map(|old| {
                old.and_then(|i| f.from.get(i).copied())
                    .unwrap_or_else(|| Track::at(Vec4::ZERO))
            })
            .collect();
        Ok(Self {
            joints,
            layers,
            graph: Graph {
                nodes,
                duration: self.graph.duration,
                redirect: self.graph.redirect,
                flight: Flight {
                    settled: f.settled.clone(),
                    target: f.target.clone(),
                    from,
                    elapsed: f.elapsed,
                },
            },
        })
    }

    fn evaluate(&self, rig: &Rig, offsets: &[Vec4]) -> Pose {
        rig.pose_with_joints(rig::STATIC_TIME, offsets, &self.joints)
    }

    fn pose_at(&self, rig: &Rig, f: &Flight, t: f64) -> Pose {
        if t >= self.graph.duration {
            return self.evaluate(rig, &self.graph.nodes[&f.target].offsets);
        }
        let offsets = self.graph.positions(f, t);
        self.evaluate(rig, &offsets)
    }

    pub(super) fn pose(&self, rig: &Rig) -> Pose {
        self.pose_at(rig, &self.graph.flight, self.graph.flight.elapsed)
    }

    pub(super) fn transitioning(&self) -> bool {
        self.graph.transitioning()
    }
    pub(super) fn advance(&mut self, delta: f64) {
        self.graph.advance(delta);
    }

    fn check_path(
        &self,
        rig: &Rig,
        f: &Flight,
        rotation: Option<&Spin>,
        views: Option<Spatial>,
    ) -> Result<()> {
        // A redirect inherits velocity. Screen that exact curve before committing.
        let node = &self.graph.nodes[&f.target];
        for (i, (&joint, from)) in self.joints.iter().zip(&f.from).enumerate() {
            let Some(joint) = joint else { continue };
            let channel = match joint {
                Joint::Cell { .. } => 1,
                Joint::Arc { .. } => 0,
                _ => continue,
            };
            if let Some(point) = from.turning_point(node.offsets[i], node.durations[i], channel) {
                check_joint(joint, point)
                    .with_context(|| format!("{} -> {} at reversal", f.settled, f.target))?;
            }
        }
        self.graph.check_path(f, rotation, |dt| {
            let mut pose = self.pose_at(rig, f, f.elapsed + dt);
            if let Some(spin) = rotation {
                spin.apply(&mut pose, dt);
            }
            check(&mut pose, views, &self.layers)
        })
    }

    pub(super) fn validate(
        &self,
        rig: &Rig,
        rotation: Option<&Spin>,
        views: Option<Spatial>,
    ) -> Result<()> {
        self.graph.validate(
            |name, offsets| {
                let mut pose = self.evaluate(rig, offsets);
                check(&mut pose, views, &self.layers).with_context(|| format!("form {name}"))?;
                if let Some(r) = rotation {
                    r.validate(&pose, views)
                        .with_context(|| format!("rotation in {name}"))?;
                }
                Ok(())
            },
            |f| self.check_path(rig, f, rotation, views),
        )
    }
}

// Contact only changes the counter-fold. It never creates a bridge.
fn touches_outer(disc: rig::Disc, base: rig::Disc, seats: &[rig::Disc]) -> bool {
    let tolerance = crate::geometry::COPLANAR * base.radius;
    let distance = disc.center.distance(base.center);
    seats.iter().any(|outer| {
        outer.center.distance(base.center) > distance + tolerance
            && (disc.center.distance(outer.center) - disc.radius - outer.radius).abs() <= tolerance
    })
}

// After an early release the second Bezier control point is at
// h(t) + ratio * h'(t)/3 times the rise travel, h(t) = t²(3-2t).
// Keep it inside the diameter cell even at the maximizing charge time.
fn rise_limit(ratio: f32) -> f32 {
    let t = (3. - 2. * ratio + (9. + 4. * ratio * ratio).sqrt()) / 6.;
    (t * t * (3. - 2. * t) + 2. * ratio * t * (1. - t)).recip()
}

fn fit_branch(
    base: &Pose,
    index: usize,
    joint: Joint,
    targets: [Vec4; 2],
    ratio: f32,
) -> [Vec4; 2] {
    let seat = base.formation.chains().count() + index;
    let Some((_, local)) = base
        .instances
        .iter()
        .find(|(i, p)| *i == seat && !p.instances.is_empty())
    else {
        return targets;
    };
    let rig = Rig::with_formation(crate::Phase::New, base.formation.clone());
    let mut offsets = vec![Vec4::ZERO; index + 1];
    let mut joints = vec![None; index + 1];
    joints[index] = Some(joint);
    let rest = (
        local,
        Camera::new(base, POSTER_SIZE).mounted(base.satellites[seat]),
    );
    let mut clear = |offset: Vec4, reference| {
        offsets[index] = offset;
        let mut pose = rig.pose_with_joints(rig::STATIC_TIME, &offsets, &joints);
        let disc = pose.satellites[seat];
        for (yaw, floor) in [(pose.yaw, None), (0., None), (quality::SIDE_YAW, reference)] {
            pose.yaw = yaw;
            let carrier = Camera::new(&pose, POSTER_SIZE).mounted(disc);
            if quality::spinning(local, carrier, floor).is_err() || quality::check(&pose).is_err() {
                return false;
            }
        }
        true
    };
    // From rest Hermite interpolation traces the segment in joint space.
    // Test the middle as well: bridge clearance can close before arrival.
    let mut fits =
        |offset: Vec4, reference| clear(offset, reference) && clear(offset * 0.5, Some(rest));
    let mut solve = |mut target: Vec4, travel: f32| {
        if fits(target, None) {
            return target;
        }
        // Move the walls before sacrificing fold. A fixed archive may already
        // be short obliquely: protect each insert's own resting projection.
        if let Joint::Cell { tip, .. } = joint {
            target = ((Vec2::Y - tip) * travel).extend(0.).extend(target.w);
        }
        if fits(target, Some(rest)) {
            return target;
        }
        let mut good = target.with_w(0.);
        if !fits(good, Some(rest)) {
            return Vec4::ZERO;
        }
        while (target.w - good.w).abs() > 0.1 {
            let mid = good.midpoint(target);
            if fits(mid, Some(rest)) {
                good = mid;
            } else {
                target = mid;
            }
        }
        good
    };
    [solve(targets[0], rise_limit(ratio)), solve(targets[1], 1.)]
}

impl Form {
    fn mount(&mut self, id: &str, joint: Joint, value: Vec4) {
        match joint {
            Joint::Arc { .. } => {
                self.along_arc.insert(id.into(), [value.x, value.w]);
            }
            Joint::Cell { tip, .. } => {
                self.cell_tip
                    .insert(id.into(), [tip.x + value.x, tip.y + value.y, value.w]);
            }
            Joint::Tangent { .. } => {
                self.tangent_fold.insert(id.into(), value.w);
            }
            Joint::Offset => {
                self.offsets.insert(id.into(), value.into());
            }
        }
    }
}

#[derive(PartialEq)]
enum Cast {
    Extremes,
    Legacy,
    Spatial,
}

// Keep both strokes relative to rest until the editable graph is emitted.
// In particular a cell's stored tip is absolute, but its travel is not.
struct CastMount {
    id: String,
    joint: Option<Joint>, // None for a region on a print.
    offsets: [Vec4; 2],
    arrive: [f64; 2],
    halvings: u8,
}

impl Forms {
    /// Build editable targets for the charge / release / return cues.
    /// Derive from the resolved asset so archives and live draws use the same pins.
    pub fn cast(formation: &crate::Formation) -> Result<Self> {
        Self::sequence(&Self::derive(formation, Cast::Legacy)?)
    }

    // Before reducing individual strokes, let the parent see the intended lift
    // and counter-fold of every connected plate in the same pose.
    pub(crate) fn cast_extremes(base: &Pose) -> Result<[Pose; 2]> {
        let graph = Self::sequence(&Self::derive(&base.formation, Cast::Extremes)?)?;
        let player = Player::bind(&graph, base)?;
        let rig = Rig::with_formation(crate::Phase::New, base.formation.clone());
        Ok(["rise", "fan"].map(|name| player.evaluate(&rig, &player.graph.nodes[name].offsets)))
    }

    fn derive(formation: &crate::Formation, mode: Cast) -> Result<Vec<CastMount>> {
        ensure!(
            formation.playback() == Playback::Static,
            "cast requires static playback"
        );
        let mut pose = formation.initial_pose();
        if mode != Cast::Spatial {
            pose.yaw = quality::SIDE_YAW;
        }
        let mut mounts = Vec::new();
        let first = formation.chains().count();
        let seats = &pose.satellites[first..];
        let base = pose.rings[0];
        let camera = Camera::new(&pose, POSTER_SIZE);
        let mut links = vec![(0usize, false); pose.satellites.len()];
        for ([from, to], branches) in formation.link_anchors() {
            if let Some(src) = from {
                links[src].1 = true;
            }
            for dst in to.into_iter().chain(branches.flatten()) {
                links[dst].0 += 1;
            }
        }
        for (i, child) in formation.children().iter().enumerate() {
            let id = &child.id;
            if formation.ring_index(&child.parent) != Some(0)
                || child.orbit_speed != 0.
                || formation
                    .relations()
                    .iter()
                    .any(|r| matches!(r, Relation::Cover(pair) if pair.contains(id)))
            {
                continue;
            }
            let disc = seats[i];
            let distance = disc.center.distance(base.center);
            let mut beat = (distance / base.radius).min(1.);
            // Budget a degree per spare pixel at the far side of the oblique
            // view. Equal mounts at equal radii keep the same amplitude.
            let mut angle = if mode == Cast::Spatial {
                child.fold_deg.abs().clamp(12., 34.)
            } else if child.instance.is_some() {
                let px = camera
                    .swept_mount(disc)
                    .pixel_radius(Vec2::from(POSTER_SIZE.map(|n| n as f32)));
                (px - crate::mesh::MIN_INSTANCE_RADIUS_PX).clamp(1., 22.)
            } else {
                34.
            };
            let arc = relations::arc(&pose, id);
            let (joint, up, down) = if let Ok(joint @ Joint::Arc { origin, .. }) = arc {
                beat = origin;
                let travel = if child.face == rig::Face::Dot {
                    0.12 * origin.min(1. - origin)
                } else {
                    0.
                };
                let delta = Vec4::new(travel, 0., 0., angle);
                (joint, delta, -delta)
            } else if let Ok((joint, tip)) = relations::cell(&pose, id) {
                // Pull the two walls toward the perpendicular bisector, then open.
                let target = tip.lerp(Vec2::Y, 0.3);
                (
                    joint,
                    (target - tip).extend(0.).extend(angle),
                    Vec4::W * -angle,
                )
            } else {
                let (feeds, relay) = links[first + i];
                if relay {
                    beat *= 0.5;
                } else if feeds > 0 {
                    // A mirrored pair pulls together. A single arm counter-folds.
                    if feeds == 1 {
                        angle = -angle;
                    }
                    beat = 1. - (1. - beat) / feeds as f32;
                }
                if let Ok(joint) = relations::tangent(&pose, id) {
                    if formation
                        .relations()
                        .iter()
                        .any(|r| matches!(r, Relation::Cell {seat, ..} if seat == id))
                    {
                        // Fixed walls: close from outside in, without moving the incircle.
                        beat = 1. - beat;
                    } else if touches_outer(disc, base, seats) {
                        angle = -angle;
                    }
                    (joint, Vec4::W * angle, Vec4::W * -angle)
                } else if relay || feeds > 0 {
                    let lift = child.scale * 0.35;
                    let up = if mode == Cast::Spatial {
                        // Draw the rim inward while separating the axial layers.
                        // A relay and its terminal plate fold in opposite directions.
                        let [x, y, z] = child.offset;
                        Vec4::new(-x * 0.18, -y * 0.18, z * 0.32 + lift, angle)
                    } else {
                        Vec4::new(0., 0., lift, angle)
                    };
                    (Joint::Offset, up, -up)
                } else {
                    continue;
                }
            };
            let charge = 0.8 + 0.7 * f64::from(beat);
            let release = 1.5 - 0.7 * f64::from(beat);
            let [up, down] = if mode == Cast::Legacy {
                fit_branch(&pose, i, joint, [up, down], (release / charge) as f32)
            } else {
                [up, down]
            };
            if up == Vec4::ZERO && down == Vec4::ZERO {
                continue;
            }
            mounts.push(CastMount {
                id: id.clone(),
                joint: Some(joint),
                offsets: [up, down],
                arrive: [charge, release],
                halvings: 0,
            });
        }
        Ok(mounts)
    }

    fn sequence(mounts: &[CastMount]) -> Result<Self> {
        ensure!(!mounts.is_empty(), "no compatible cast mounts");
        let mut rise = Form::default();
        let mut fan = Form::default();
        for mount in mounts {
            for (i, form) in [&mut rise, &mut fan].into_iter().enumerate() {
                let offset = mount.offsets[i];
                if let Some(joint) = mount.joint {
                    form.mount(&mount.id, joint, offset);
                } else {
                    form.regions.insert(mount.id.clone(), offset.into());
                }
                form.arrive.insert(mount.id.clone(), mount.arrive[i]);
            }
        }
        rise.to.push("fan".into());
        fan.to.push("lean".into());
        Ok(Self {
            initial: "rest".into(),
            redirect: Redirect::Target,
            seconds: 1.5,
            forms: BTreeMap::from([
                (
                    "rest".into(),
                    Form {
                        to: vec!["rise".into()],
                        ..Form::default()
                    },
                ),
                ("rise".into(), rise),
                ("fan".into(), fan),
                ("lean".into(), Form::default()),
            ]),
            front_of: vec![],
        })
    }

    // A resolved asset keeps its anchors. Feed a failed sweep back into
    // the automatic travel budget only. Never shorten a hand-authored graph.
    fn fit(
        mut mounts: Vec<CastMount>,
        mut install: impl FnMut(&Forms) -> Result<()>,
    ) -> Result<Self> {
        loop {
            let graph = Self::sequence(&mounts)?;
            let Err(error) = install(&graph) else {
                return Ok(graph);
            };
            let Some(hit) = error.downcast_ref::<quality::Affected>() else {
                return Err(error);
            };
            let mut changed = false;
            mounts.retain_mut(|mount| {
                if !hit.0.contains(&mount.id) {
                    return true;
                }
                changed = true;
                if mount.halvings == 3 {
                    return false;
                }
                mount.offsets = mount.offsets.map(|delta| delta * 0.5);
                mount.halvings += 1;
                true
            });
            if !changed || mounts.is_empty() {
                return Err(error).context("no compatible cast travel");
            }
        }
    }

    /// Screen the static stream for this graph and spin, or check one exact variant.
    pub fn select(
        &self,
        seed: u64,
        spin: Option<Rotation>,
        variant: Option<usize>,
    ) -> Result<crate::Selection<()>> {
        crate::generate::choose(
            seed,
            crate::Source::Free(Playback::Static),
            variant,
            None,
            |formation| self.screen(formation, spin).map(drop),
        )
    }

    /// Also measure the checked front views after selection.
    pub fn compare(&self, seed: u64, spin: Option<Rotation>) -> Result<crate::Selection> {
        let selected = crate::generate::choose(
            seed,
            crate::Source::Free(Playback::Static),
            None,
            None,
            |formation| self.screen(formation, spin),
        )?;
        Ok(selected.diagnose(|(first, others)| crate::Rating::measure(&first, others)))
    }

    fn screen(
        &self,
        formation: crate::Formation,
        spin: Option<Rotation>,
    ) -> Result<(Pose, Vec<Pose>)> {
        let player = Player::bind(self, &formation.initial_pose())?;
        let rig = Rig::with_formation(crate::Phase::New, formation);
        player.validate(&rig, None, None)?;
        if let Some(r) = spin {
            player.validate(&rig, Some(&Spin::start(r, &player.pose(&rig))), None)?;
        }
        // Mount validation uses the scene camera. The front views are
        // required even if the caller never measures their ink.
        let front = |name: &str, mut pose: Pose| -> Result<Pose> {
            pose.yaw = 0.;
            check(&mut pose, None, &player.layers).with_context(|| format!("front {name}"))?;
            Ok(pose)
        };
        let first = front(&self.initial, player.pose(&rig))?;
        let mut others = Vec::with_capacity(player.graph.nodes.len());
        for (name, node) in &player.graph.nodes {
            if name != &self.initial {
                let pose = player.evaluate(&rig, &node.offsets);
                others.push(front(name, pose)?);
            }
        }
        if let Some(r) = spin {
            let mut pose = first.clone();
            Spin::start(r, &pose).apply(&mut pose, r.period * 0.25);
            others.push(front("quarter turn", pose)?);
        }
        Ok((first, others))
    }
}

impl Scene {
    pub(crate) fn install(&mut self, formation: crate::Formation) -> Result<()> {
        let base = formation.initial_pose();
        let old = &self.pose().formation;
        let prior: Vec<_> = formation
            .children()
            .iter()
            .map(|seat| old.seat_index(&seat.id))
            .collect();
        let rig = Rig::with_formation(crate::Phase::New, formation);
        let spin = self.frame().rotation.as_ref().map(|s| s.rebind(&prior));
        let player = self
            .frame()
            .forms
            .as_ref()
            .map(|p| p.rebind(&base, &prior))
            .transpose()?;
        if let Some(p) = &player {
            p.validate(&rig, spin.as_ref(), self.frame().spatial)?;
        } else if let Some(s) = &spin {
            s.validate(&base, self.frame().spatial)?;
        }
        let world = self.0.world_mut();
        world.insert_resource(rig);
        let mut frame = world.resource_mut::<Frame>();
        frame.rotation = spin;
        frame.forms = player;
        self.0.update();
        Ok(())
    }

    /// Derive and mount a spatial cast on this fixed layout. Return the
    /// fitted graph so offline playback needs no generation or refitting.
    pub fn set_cast(&mut self) -> Result<Forms> {
        ensure!(
            self.frame().spatial.is_some(),
            "use Spatial::scene for a spatial cast"
        );
        let mounts = Forms::derive(&self.pose().formation, Cast::Spatial)?;
        Forms::fit(mounts, |g| self.mount(g))
    }

    pub fn set_forms(&mut self, asset: Forms) -> Result<()> {
        self.mount(&asset)
    }

    fn mount(&mut self, asset: &Forms) -> Result<()> {
        let player = Player::bind(asset, &self.pose().formation.initial_pose())?;
        player.validate(
            self.0.world().resource::<Rig>(),
            self.frame().rotation.as_ref(),
            self.frame().spatial,
        )?;
        self.0.world_mut().resource_mut::<Frame>().forms = Some(player);
        self.0.update();
        Ok(())
    }

    /// Detach without restarting rotation. Keep the graph if the original
    /// layout cannot carry the remaining rotation through the selected views.
    pub fn clear_forms(&mut self) -> Result<()> {
        let frame = self.frame();
        if let (Some(_), Some(spin)) = (&frame.forms, &frame.rotation) {
            spin.validate(&frame.pose.formation.initial_pose(), frame.spatial)?;
        }
        self.0.world_mut().resource_mut::<Frame>().forms = None;
        self.0.update();
        Ok(())
    }

    pub fn form_target(&self) -> Option<&str> {
        Some(&self.frame().forms.as_ref()?.graph.flight.target)
    }

    pub fn select_form(&mut self, name: &str) -> Result<()> {
        let frame = self.frame();
        let p = frame.forms.as_ref().context("no forms mounted")?;
        let spin = frame.rotation.as_ref();
        let Some(next) = p.graph.next(name, spin, |f| {
            p.check_path(self.0.world().resource::<Rig>(), f, spin, frame.spatial)
        })?
        else {
            return Ok(());
        };
        self.0
            .world_mut()
            .resource_mut::<Frame>()
            .forms
            .as_mut()
            .unwrap()
            .graph
            .flight = next;
        self.0.update();
        Ok(())
    }

    /// Reachable names in stable lexical order for host controls.
    pub fn form_names(&self) -> impl Iterator<Item = &str> {
        self.frame()
            .forms
            .iter()
            .flat_map(|p| p.graph.nodes.keys().map(String::as_str))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Composition, mesh::MIN_INSTANCE_RADIUS_PX};
    use serde_json::json;

    fn cast_scene(score: &crate::Formation) -> Result<Scene> {
        let mut scene = Scene::from_formation(score);
        scene.set_forms(Forms::cast(score)?)?;
        scene.set_rotation(Some(Rotation {
            period: 6.,
            primary: 1,
            others: 0,
        }))?;
        Ok(scene)
    }

    #[test]
    fn inherited_cell_keeps_its_detail_and_stays_inside_the_wall_on_release() -> Result<()> {
        // Keep the original 2072057/1 geometry across stream revisions.
        let input: Composition = serde_json::from_value(json!({"split":{
            "tip":[0.22533335,0.9], "north":"local",
            "south":{"inherit":{"north":{"inherit":{}},"south":"blank"}}
        }}))?;
        let sample = input.select(2072057, Some(1))?.winner;
        let score = crate::Formation::parse(&sample.config)?;
        let mut scene = cast_scene(&score)?;
        let mut short = 0;
        let mut last = 0.;
        for frame in 0..144 {
            let now = frame as f64 / 24.;
            scene.advance(now - last);
            last = now;
            match frame {
                12 => scene.select_form("rise")?,
                30 => {
                    let before = scene.pose().clone();
                    scene.select_form("fan")?;
                    assert_eq!(scene.pose(), &before);
                }
                78 => scene.select_form("lean")?,
                _ => {}
            }
            let mut pose = scene.pose().clone();
            let south = pose.satellites[1];
            assert!(south.radius <= std::f32::consts::SQRT_2 - 1. + 1e-6);
            pose.yaw = quality::SIDE_YAW;
            let local = &pose.instances[1].1;
            let px = Camera::new(&pose, POSTER_SIZE)
                .mounted(south)
                .mounted(local.satellites[0])
                .pixel_radius(Vec2::from(POSTER_SIZE.map(|n| n as f32)));
            assert!(px >= 47.38);
            short += usize::from(px < MIN_INSTANCE_RADIUS_PX);
            if frame == 66 {
                assert!(
                    south
                        .rotation
                        .angle_between(bevy::math::Quat::IDENTITY)
                        .to_degrees()
                        > 21.
                );
            }
        }
        assert!(short <= 56, "{short} short frames");
        assert_eq!(
            scene.pose().satellites[1],
            score.initial_pose().satellites[1]
        );
        Ok(())
    }

    #[test]
    fn rail_reserves_space_only_at_unlocked_boundaries_and_casts_the_archive() -> Result<()> {
        let build = |tip, sweep| -> Result<crate::Sample> {
            let plan: Composition = serde_json::from_value(json!({"rail":{
                "sweep":sweep,"end":"insert",
                "start":{"split":{"tip":tip,"north":{"split":{}},"south":"blank"}}
            }}))?;
            Ok(plan.select(2072015, Some(0))?.winner)
        };
        let locked = build(json!([0, 0.87291884]), json!(261.24))?;
        assert!(
            locked
                .adjustments
                .iter()
                .any(|s| s.contains("start/north") && s.contains("keep static"))
        );
        let original = locked.wire.initial_pose();
        let mut rejected = json!(Forms::cast(&locked.wire)?);
        rejected["forms"]["rise"]["along_arc"]["start"][1] = json!(22.);
        let mut still = Scene::from_formation(&locked.wire);
        let error = still
            .set_forms(serde_json::from_value(rejected)?)
            .unwrap_err();
        assert!(error.root_cause().to_string().contains("start/north"));
        assert_eq!(still.pose(), &original);

        let mut scene = cast_scene(&locked.wire)?;
        scene.select_form("rise")?;
        scene.advance(0.75);
        scene.select_form("fan")?;
        scene.advance(1.5);
        assert_ne!(
            scene.pose().satellites[0].rotation,
            original.satellites[0].rotation
        );
        scene.clear_forms()?;
        scene.set_rotation(None)?;
        assert_eq!(scene.pose(), &original);

        let free = build(json!(null), json!(null))?;
        let fitted = free.wire.initial_pose();
        let inner = |p: &Pose| p.instances[0].1.satellites[0].radius;
        assert!(inner(&fitted) > inner(&original));
        assert_ne!(fitted.satellites[0].center, original.satellites[0].center);
        assert_eq!(original.instances[1], fitted.instances[1]);
        assert_eq!(
            free.composition
                .unwrap()
                .select(2072015, Some(0))?
                .winner
                .config,
            free.config
        );
        Ok(())
    }
}
