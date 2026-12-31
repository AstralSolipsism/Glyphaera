//! Optional observations from a single selection or exploration. Never read by
//! the generator. In particular a missing stage is not a zero-radius plate.
use super::{
    Composition, Region, Sample, Source,
    quality::{Conflict, Shortfall},
};
use crate::{Camera, POSTER_SIZE, Pose, mesh::MIN_INSTANCE_RADIUS_PX};
use bevy::math::{Vec2, Vec3};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// Serialize even after a failed selection to retain the rejected attempts.
#[derive(Default, Serialize)]
pub struct DecisionLog {
    seed: u64,
    source: Value,
    pub winner: Option<usize>,
    attempts: Vec<Attempt>,
}

#[derive(Default, Serialize)]
pub(super) struct Attempt {
    variant: usize,
    byte: u8,
    root_input: Value,
    pub origin: &'static str,
    pub distribution: Option<&'static str>,
    choices: Vec<Choice>,
    pub initial: Option<Snapshot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub planning: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub placement: Vec<Value>,
    adjustments: Vec<Adjustment>,
    pub fitted: Option<Snapshot>,
    pub conflict: Option<Value>,
    pub pruned: Vec<Value>,
    pub rejection: Option<String>,
    pub mismatch: Option<&'static str>,
    #[serde(rename = "final")]
    finished: Option<Value>,
    ink: Vec<Region>,
    changes: Vec<String>,
}

impl DecisionLog {
    pub(super) fn reset(&mut self, seed: u64, source: Source) {
        *self = Self {
            seed,
            source: json!(source),
            ..Self::default()
        };
    }

    pub(super) fn begin(
        &mut self,
        index: usize,
        byte: u8,
        plan: Option<&Composition>,
    ) -> &mut Attempt {
        self.attempts.push(Attempt {
            variant: index,
            byte,
            origin: "layered",
            root_input: json!(plan),
            ..Attempt::default()
        });
        self.last()
    }

    pub(super) fn last(&mut self) -> &mut Attempt {
        self.attempts.last_mut().unwrap()
    }

    // Replaying the static winner is a revision of that attempt, not a new draw.
    pub(super) fn refit(&mut self, mut replay: Self) {
        let index = self.winner.unwrap();
        self.attempts[index] = replay.attempts.pop().unwrap();
        self.winner = replay.winner;
    }
}

#[derive(Serialize)]
struct Choice {
    #[serde(flatten)]
    region: Region,
    source: &'static str,
    plate_px: f32,
    draw_px: Option<f32>,
    withdrawn_by: Option<String>,
}

impl Attempt {
    pub(super) fn choice(
        &mut self,
        region: &Region,
        automatic: bool,
        plate_px: f32,
        draw_px: Option<f32>,
    ) {
        let source = match draw_px {
            None if !automatic => "explicit",
            None => "reserved",
            Some(_) if region.budget_px < MIN_INSTANCE_RADIUS_PX => "below_minimum",
            Some(px) if px < MIN_INSTANCE_RADIUS_PX => "draw_stop",
            Some(_) => "draw_pass",
        };
        self.choices.push(Choice {
            region: region.clone(),
            source,
            plate_px,
            draw_px,
            withdrawn_by: None,
        });
    }

    pub(super) fn cluster_failure(&mut self, layout: &Value, reason: String) {
        let rings = layout["rings"].as_array().unwrap().len();
        let seats: Vec<_> = layout["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| &c["id"])
            .collect();
        self.conflict = Some(json!({
            "path": "", "links": layout["links"], "seats": seats,
            "rings": &crate::Formation::RING_IDS[..rings]
        }));
        self.rejection = Some(reason);
    }

    pub(super) fn fitted(&mut self) {
        self.fitted = self
            .adjustments
            .iter()
            .rev()
            .filter(|step| step.action != "keep_static")
            .find_map(|step| step.trial.as_ref())
            .or(self.fitted.as_ref())
            .or(self.initial.as_ref())
            .cloned();
    }

    pub(super) fn observe(&mut self, adjustments: &[String], regions: &[Region]) {
        adjustments.clone_into(&mut self.changes);
        self.ink.extend(
            regions
                .iter()
                .filter(|r| r.budget_strokes.is_some())
                .cloned(),
        );
        for step in self
            .adjustments
            .iter()
            .filter(|step| step.removed.is_some())
        {
            let prefix = format!("{}/", step.path);
            for choice in &mut self.choices {
                let path = &choice.region.path;
                if path == &step.path || path.starts_with(&prefix) {
                    choice.withdrawn_by.get_or_insert_with(|| step.path.clone());
                }
            }
        }
    }

    pub(super) fn finish(&mut self, sample: &Sample, pose: &Pose) {
        self.finished = Some(json!({
            "projection": projection(pose, false),
            "structure": sample.structure(),
            "config_blake3": blake3::hash(&sample.config).to_hex().as_str(),
        }));
    }
}

pub(super) fn child_path(parent: &str, id: &str) -> String {
    if parent.is_empty() {
        id.into()
    } else {
        format!("{parent}/{id}")
    }
}

pub(super) fn projection(pose: &Pose, swept: bool) -> Value {
    fn visit(pose: &Pose, camera: Camera, parent: &str, swept: bool, seats: &mut Vec<Value>) {
        for (i, seat) in pose.formation.children().iter().enumerate() {
            let index = i + pose.formation.chains().count();
            let disc = pose.satellites[index];
            let mounted = if swept && !parent.is_empty() {
                camera.swept_mount(disc)
            } else {
                camera.mounted(disc)
            };
            let path = child_path(parent, &seat.id);
            let size = Vec2::from(POSTER_SIZE.map(|n| n as f32));
            let q = mounted.clip(Vec3::ZERO);
            seats.push(json!({
                "path": path, "instance": seat.instance.is_some(), "scale": disc.radius,
                "px": mounted.pixel_radius(size),
                "center_px": [q.x * size.x / (2. * q.w), q.y * size.y / (2. * q.w)]
            }));
            if let Some((_, child)) = pose.instances.iter().find(|(j, _)| *j == index) {
                visit(child, mounted, &path, swept, seats);
            }
        }
    }
    let mut seats = Vec::new();
    visit(pose, Camera::new(pose, POSTER_SIZE), "", swept, &mut seats);
    json!({"yaw":pose.yaw,"seats":seats})
}

// The fitted stage shares the accepted plan and projection, even after failed trials.
#[derive(Clone)]
pub(super) struct Snapshot(Arc<Value>);

impl Serialize for Snapshot {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

pub(super) fn snapshot(pose: &Pose, plan: Option<&Composition>) -> Snapshot {
    Snapshot(Arc::new(
        json!({"plan": plan, "projection": projection(pose, false)}),
    ))
}

#[derive(Serialize)]
pub(super) struct Adjustment {
    path: String,
    view: &'static str,
    px: f32,
    minimum_px: f32,
    pub boundaries: Vec<Value>,
    pub action: &'static str,
    pub removed: Option<Box<Composition>>,
    pub trial: Option<Snapshot>,
    pub swept_trial: Option<Value>,
    pub conflict: Option<Value>,
    pub reason: Option<String>,
}

impl Attempt {
    pub(super) fn request(
        &mut self,
        missing: &Shortfall<'_>,
        view: &'static str,
    ) -> &mut Adjustment {
        self.adjustments.push(Adjustment {
            path: missing.path(),
            view,
            px: missing.pixels,
            minimum_px: MIN_INSTANCE_RADIUS_PX,
            boundaries: Vec::new(),
            action: "adjust",
            removed: None,
            trial: None,
            swept_trial: None,
            conflict: None,
            reason: None,
        });
        self.adjustments.last_mut().unwrap()
    }
}

impl Conflict {
    /// Resolve names against the exact layout under test, including discarded trials.
    pub(super) fn describe(&self, mut layout: &Value, pose: &Pose) -> Value {
        let id = |v: &Value, i: usize| v["children"][i]["id"].as_str().unwrap().to_owned();
        let mut path = String::new();
        for &i in self.parents.iter().rev() {
            let key = id(layout, i);
            path = child_path(&path, &key);
            layout = &layout["formations"][key];
        }
        let mut seats = Vec::new();
        for &(i, inner) in &self.seats {
            let key = id(layout, i);
            let mut name = child_path(&path, &key);
            if let Some(j) = inner {
                name = child_path(&name, &id(&layout["formations"][key], j));
            }
            seats.push(name);
        }
        let mut hit = json!({
            "path": path, "yaw": pose.yaw, "seconds": pose.seconds, "seats": seats
        });
        // Lunar screening can fail in a different phase or partway through closure.
        if pose.formation.playback() == crate::Playback::Lunar {
            hit["phase"] = format!("{:?}", pose.target).into();
            hit["projection"] = projection(pose, false);
        }
        if let Some(bridge) = &self.bridge {
            hit["link"] = layout["links"][bridge.index].clone();
            hit["link_index"] = bridge.index.into();
            hit["branch"] = bridge.branch.into();
        }
        if let Some(rule) = &self.relation {
            hit["relation"] = layout["relations"][rule.index].clone();
        }
        if let Some(stroke) = self.stroke {
            hit["ring_path"] = stroke.into();
        }
        if let Some(distance) = self.distance {
            hit["distance_in_radii"] = distance.into();
            hit["protected_fraction"] = super::quality::INK.into();
        }
        hit
    }
}
