use crate::{Frame, Playback, Pose, Rotation, Scene, generate::relations, rotation::check};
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

pub(super) struct Player {
    nodes: BTreeMap<String, Node>,
    redirect: Redirect,
    duration: f64,
    flight: Flight,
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

impl Player {
    fn bind(asset: &Forms, base: &Pose) -> Result<Self> {
        ensure!(
            base.formation.playback() == Playback::Static,
            "forms require a static composition"
        );
        let duration = asset.seconds;
        ensure!(
            (duration as f32).is_normal() && duration > 0.,
            "invalid transition duration"
        );
        let children = base.formation.children();
        let seat_index = |id: &str| {
            children
                .iter()
                .position(|c| c.id == id)
                .with_context(|| format!("unknown seat {id} ({} direct seats)", children.len()))
        };
        let mut layers = Vec::new();
        let first = base.formation.chains().count();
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
            let mut offsets = vec![Vec4::ZERO; children.len()];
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
            let mut durations = vec![duration; children.len()];
            for (seat, &seconds) in &form.arrive {
                ensure!(
                    (seconds as f32).is_normal() && seconds > 0. && seconds <= duration,
                    "form {name}: invalid arrival time for {seat}"
                );
                durations[seat_index(seat)?] = seconds;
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
            joints,
            layers,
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

    fn evaluate(&self, rig: &Rig, offsets: &[Vec4]) -> Pose {
        rig.pose_with_joints(rig::STATIC_TIME, offsets, &self.joints)
    }

    fn pose_at(&self, rig: &Rig, f: &Flight, t: f64) -> Pose {
        if t >= self.duration {
            return self.evaluate(rig, &self.nodes[&f.target].offsets);
        }
        let offsets = self
            .sample(f, t)
            .into_iter()
            .map(|v| v.position)
            .collect::<Vec<_>>();
        self.evaluate(rig, &offsets)
    }

    pub(super) fn pose(&self, rig: &Rig) -> Pose {
        self.pose_at(rig, &self.flight, self.flight.elapsed)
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

    fn check(&self, pose: &Pose) -> Result<()> {
        for &[a, b] in &self.layers {
            crate::Camera::new(pose, crate::POSTER_SIZE)
                .check_layer(pose.satellites[a], pose.satellites[b])
                .map_err(anyhow::Error::msg)
                .with_context(|| format!("plate {a} over {b}"))?;
        }
        check(pose)
    }

    fn check_path(&self, rig: &Rig, f: &Flight, rotation: Option<(Rotation, f64)>) -> Result<()> {
        // A redirect inherits velocity. Screen that exact curve before committing.
        let node = &self.nodes[&f.target];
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
        let remaining = self.duration - f.elapsed;
        let steps = rotation.map_or(24, |(r, _)| {
            // Bound the per-input screen to one cycle worth of rotation samples.
            (remaining / r.period * r.steps() as f64)
                .ceil()
                .clamp(24., r.steps().max(24) as f64) as usize
        });
        for step in 0..=steps {
            let dt = remaining * step as f64 / steps as f64;
            let mut pose = self.pose_at(rig, f, f.elapsed + dt);
            if let Some((r, elapsed)) = rotation {
                r.apply(&mut pose, (elapsed + dt) % r.period / r.period);
            }
            self.check(&pose)
                .with_context(|| format!("{} -> {} at {step}/{steps}", f.settled, f.target))?;
        }
        Ok(())
    }

    pub(super) fn validate(&self, rig: &Rig, rotation: Option<(Rotation, f64)>) -> Result<()> {
        for (name, node) in &self.nodes {
            let pose = self.evaluate(rig, &node.offsets);
            self.check(&pose).with_context(|| format!("form {name}"))?;
            if let Some((r, _)) = rotation {
                r.validate(&pose)
                    .with_context(|| format!("rotation in {name}"))?;
            }
            for target in &node.to {
                let f = Flight {
                    settled: name.clone(),
                    target: target.clone(),
                    from: node.offsets.iter().copied().map(Track::at).collect(),
                    elapsed: 0.,
                };
                self.check_path(rig, &f, rotation)?;
            }
        }
        if self.transitioning() {
            self.check_path(rig, &self.flight, rotation)?;
        }
        Ok(())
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

impl Forms {
    /// Build editable targets for the charge / release / return cues.
    /// Derive from the resolved asset so archives and live draws use the same pins.
    pub fn cast(formation: &crate::Formation) -> Result<Self> {
        ensure!(
            formation.playback() == Playback::Static,
            "cast requires static playback"
        );
        let mut pose = formation.initial_pose();
        pose.yaw = 38_f32.to_radians();
        let next = |name: &str| Form {
            to: vec![name.into()],
            ..Form::default()
        };
        let mut rise = next("fan");
        let mut fan = next("lean");
        let first = formation.chains().count();
        let seats = &pose.satellites[first..];
        let base = pose.rings[0];
        let camera = crate::Camera::new(&pose, crate::POSTER_SIZE);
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
            let mut angle = if child.instance.is_some() {
                let px = camera
                    .swept_mount(disc)
                    .pixel_radius(Vec2::from(crate::POSTER_SIZE.map(|n| n as f32)));
                (px - crate::mesh::MIN_INSTANCE_RADIUS_PX).clamp(1., 22.)
            } else {
                34.
            };
            if let Ok(Joint::Arc { origin, .. }) = relations::arc(&pose, id) {
                beat = origin;
                let travel = if child.face == rig::Face::Dot {
                    0.12 * origin.min(1. - origin)
                } else {
                    0.
                };
                rise.along_arc.insert(id.clone(), [travel, angle]);
                fan.along_arc.insert(id.clone(), [-travel, -angle]);
            } else if let Ok((_, tip)) = relations::cell(&pose, id) {
                // Pull the two walls toward the perpendicular bisector, then open.
                let target = tip.lerp(Vec2::Y, 0.3);
                rise.cell_tip
                    .insert(id.clone(), [target.x, target.y, angle]);
                fan.cell_tip.insert(id.clone(), [tip.x, tip.y, -angle]);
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
                if relations::tangent(&pose, id).is_ok() {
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
                    rise.tangent_fold.insert(id.clone(), angle);
                    fan.tangent_fold.insert(id.clone(), -angle);
                } else if relay || feeds > 0 {
                    let lift = child.scale * 0.35;
                    rise.offsets.insert(id.clone(), [0., 0., lift, angle]);
                    fan.offsets.insert(id.clone(), [0., 0., -lift, -angle]);
                } else {
                    continue;
                }
            }
            rise.arrive.insert(id.clone(), 0.8 + 0.7 * f64::from(beat));
            fan.arrive.insert(id.clone(), 1.5 - 0.7 * f64::from(beat));
        }
        ensure!(!rise.arrive.is_empty(), "no compatible cast mounts");
        Ok(Self {
            initial: "rest".into(),
            redirect: Redirect::Target,
            seconds: 1.5,
            forms: BTreeMap::from([
                ("rest".into(), next("rise")),
                ("rise".into(), rise),
                ("fan".into(), fan),
                ("lean".into(), Form::default()),
            ]),
            front_of: vec![],
        })
    }

    /// Screen the static stream for this graph and spin, or check one exact variant.
    pub fn select(
        &self,
        seed: u64,
        spin: Option<Rotation>,
        variant: Option<usize>,
    ) -> Result<crate::Selection<()>> {
        crate::generate::choose(seed, Playback::Static, variant, None, |formation| {
            self.screen(formation, spin).map(drop)
        })
    }

    /// Also measure the checked front views after selection.
    pub fn compare(&self, seed: u64, spin: Option<Rotation>) -> Result<crate::Selection> {
        let selected = crate::generate::choose(seed, Playback::Static, None, None, |formation| {
            self.screen(formation, spin)
        })?;
        Ok(selected.diagnose(|(first, others)| crate::Rating::measure(&first, others)))
    }

    fn screen(
        &self,
        formation: crate::Formation,
        spin: Option<Rotation>,
    ) -> Result<(Pose, Vec<Pose>)> {
        let player = Player::bind(self, &formation.initial_pose())?;
        let rig = Rig::with_formation(crate::Phase::New, formation);
        player.validate(&rig, None)?;
        if let Some(r) = spin {
            player.validate(&rig, Some((r, 0.)))?;
        }
        // Mount validation uses the scene camera. The front views are
        // required even if the caller never measures their ink.
        let front = |name: &str, mut pose: Pose| -> Result<Pose> {
            pose.yaw = 0.;
            player
                .check(&pose)
                .with_context(|| format!("front {name}"))?;
            Ok(pose)
        };
        let first = front(&self.initial, player.pose(&rig))?;
        let mut others = Vec::with_capacity(player.nodes.len());
        for (name, node) in &player.nodes {
            if name != &self.initial {
                let pose = player.evaluate(&rig, &node.offsets);
                others.push(front(name, pose)?);
            }
        }
        if let Some(r) = spin {
            let mut pose = first.clone();
            r.apply(&mut pose, 0.25);
            others.push(front("quarter turn", pose)?);
        }
        Ok((first, others))
    }
}

impl Scene {
    pub fn set_forms(&mut self, asset: Forms) -> Result<()> {
        let player = Player::bind(&asset, &self.pose().formation.initial_pose())?;
        player.validate(self.0.world().resource::<Rig>(), self.frame().rotation)?;
        self.0.world_mut().resource_mut::<Frame>().forms = Some(player);
        self.0.update();
        Ok(())
    }

    /// Detach the graph immediately. Independent rotation keeps its own clock.
    pub fn clear_forms(&mut self) {
        self.0.world_mut().resource_mut::<Frame>().forms = None;
        self.0.update();
    }

    pub fn form_target(&self) -> Option<&str> {
        Some(&self.frame().forms.as_ref()?.flight.target)
    }

    pub fn select_form(&mut self, name: &str) -> Result<()> {
        let frame = self.frame();
        let p = frame.forms.as_ref().context("no forms mounted")?;
        let f = &p.flight;
        if name == f.target {
            return Ok(());
        }
        let source = match p.redirect {
            Redirect::Target => &f.target,
            Redirect::Settled if name == f.settled => &f.target,
            Redirect::Settled => &f.settled,
        };
        ensure!(
            p.nodes[source].to.iter().any(|n| n == name),
            "no edge {source} -> {name}"
        );
        let next = Flight {
            settled: f.settled.clone(),
            target: name.into(),
            from: p.sample(f, f.elapsed),
            elapsed: 0.,
        };
        p.check_path(self.0.world().resource::<Rig>(), &next, frame.rotation)?;
        self.0
            .world_mut()
            .resource_mut::<Frame>()
            .forms
            .as_mut()
            .unwrap()
            .flight = next;
        self.0.update();
        Ok(())
    }

    /// Reachable names in stable lexical order for host controls.
    pub fn form_names(&self) -> impl Iterator<Item = &str> {
        self.frame()
            .forms
            .iter()
            .flat_map(|p| p.nodes.keys().map(String::as_str))
    }
}
