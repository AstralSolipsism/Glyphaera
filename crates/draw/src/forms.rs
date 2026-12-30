use crate::{Frame, Playback, Pose, Rotation, Scene, rotation::check};
use anyhow::{Context, Result, ensure};
use bevy::math::Vec4;
use rig::{Rig, Track};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Redirect {
    Target,
    Settled,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Form {
    #[serde(default)]
    offsets: BTreeMap<String, [f32; 4]>,
    #[serde(default)]
    to: Vec<String>,
}

/// Each named form overrides only the seats that differ from the static frame.
#[derive(Deserialize)]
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
                .with_context(|| format!("unknown seat {id}"))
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
            for (seat, delta) in &form.offsets {
                let i = seat_index(seat).with_context(|| format!("form {name}"))?;
                offsets[i] = Vec4::from_array(*delta);
            }
            pending.extend(form.to.iter().cloned());
            nodes.insert(
                name,
                Node {
                    offsets,
                    to: form.to.clone(),
                },
            );
        }
        Ok(Self {
            nodes,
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
        let end = &self.nodes[&f.target].offsets;
        if t >= self.duration {
            return end.iter().copied().map(Track::at).collect();
        }
        f.from
            .iter()
            .zip(end)
            .map(|(track, &to)| track.towards(to, t, self.duration))
            .collect()
    }

    fn pose_at(&self, rig: &Rig, f: &Flight, t: f64) -> Pose {
        if t >= self.duration {
            return rig.pose_with_offsets(rig::STATIC_TIME, &self.nodes[&f.target].offsets);
        }
        let offsets = self
            .sample(f, t)
            .into_iter()
            .map(|v| v.position)
            .collect::<Vec<_>>();
        rig.pose_with_offsets(rig::STATIC_TIME, &offsets)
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
            let pose = rig.pose_with_offsets(rig::STATIC_TIME, &node.offsets);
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

impl Forms {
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
                let pose = rig.pose_with_offsets(rig::STATIC_TIME, &node.offsets);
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
        let player = Player::bind(&asset, self.pose())?;
        player.validate(self.0.world().resource::<Rig>(), self.frame().rotation)?;
        self.0.world_mut().resource_mut::<Frame>().forms = Some(player);
        self.0.update();
        Ok(())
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
