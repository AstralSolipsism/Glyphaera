//! Opt-in reuse of local drawings. The root, global material stream, and
//! collision checks always see the complete candidate before installation.
use super::{Composition, Reservation, Scope, Slot, decisions::child_path};
use crate::{Formation, Sample, Scene, Source, generate::Build};
use anyhow::{Context, Result};
use bevy::prelude::Resource;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Resource)]
pub struct Editor {
    seed: u64,
    index: usize,
    cache: Cache,
    sample: Sample,
}

impl Editor {
    pub fn sample(&self) -> &Sample {
        &self.sample
    }

    /// Actual local builds for the last committed edit, including fitting retries.
    pub fn visits(&self) -> &[String] {
        &self.cache.visits
    }
}

impl Scene {
    /// Keep construction data only in worlds opened for live editing.
    pub fn editable(seed: u64, index: usize, plan: &Composition) -> Result<Self> {
        let mut cache = Cache::default();
        let sample = Source::Plan(plan, None).exact(seed, index, Build::Edit(&mut cache), None)?;
        let mut scene = Scene::from_formation(&Formation::parse(&sample.config)?);
        scene.0.insert_resource(Editor {
            seed,
            index,
            cache,
            sample,
        });
        Ok(scene)
    }

    pub fn editor(&self) -> Option<&Editor> {
        self.0.world().get_resource()
    }

    /// Commit construction and motion together. Failed edits retain the current
    /// cache, pose, active flight and rotation clocks.
    pub fn edit(&mut self, plan: &Composition) -> Result<()> {
        let old = self.editor().context("scene is not editable")?;
        let (seed, index) = (old.seed, old.index);
        let mut cache = Cache {
            nodes: old.cache.nodes.clone(),
            ..Cache::default()
        };
        let sample = Source::Plan(plan, None).exact(seed, index, Build::Edit(&mut cache), None)?;
        self.install(Formation::parse(&sample.config)?)?;
        self.0.insert_resource(Editor {
            seed,
            index,
            cache,
            sample,
        });
        Ok(())
    }
}

#[derive(PartialEq)]
pub(super) struct Input {
    scope: Scope,
    slot: Slot,
    pixels: f32,
    plan: Option<Box<Composition>>,
    links: Vec<Value>,
}

impl Cache {
    pub(super) fn input(
        &mut self,
        path: &str,
        scope: Scope,
        slot: Slot,
        pixels: f32,
        plan: Option<Box<Composition>>,
    ) -> Input {
        // Only inherited walls and engravings read the opposite vertex.
        let scope = match (scope, plan.as_deref()) {
            (Scope::Cell(_), Some(Composition::Inherit { .. } | Composition::Etch { .. })) => scope,
            (Scope::Cell(_), _) => Scope::Disc,
            _ => scope,
        };
        Input {
            scope,
            slot,
            pixels,
            plan,
            links: self.links.remove(path).unwrap_or_default(),
        }
    }
}

struct Node {
    input: Input,
    seat: Value,
    drawing: Option<Value>,
    reservations: Vec<Reservation>,
}

#[derive(Default)]
pub(in crate::generate) struct Cache {
    nodes: BTreeMap<String, Arc<Node>>,
    links: BTreeMap<String, Vec<Value>>,
    pub(super) visits: Vec<String>,
}

impl Cache {
    // Route guides and fork targets are dependencies just like the two ends.
    pub(super) fn dependencies(&mut self, path: &str, plan: &Composition) -> Result<()> {
        use Composition::*;
        if path.is_empty() {
            self.visits.push("root".into());
            self.links.clear();
        }
        let links = match plan {
            Group { links, .. } | Rail { links, .. } | Split { links, .. } => links,
            _ => return Ok(()),
        };
        for link in links {
            let route = rig::Connection::deserialize(link)?;
            let mut data = vec![link.clone()];
            for id in route.anchors() {
                data.push(match plan {
                    Split {
                        tip,
                        bottom,
                        north,
                        south,
                        ..
                    } => match id {
                        "north" => json!([tip, north]),
                        "south" => json!([bottom, south]),
                        _ => continue,
                    },
                    Group { seats, mounts, .. } => {
                        let Some(i) = id
                            .strip_prefix("node")
                            .and_then(|n| n.parse::<usize>().ok())
                        else {
                            continue;
                        };
                        json!([seats.get(i), mounts.get(i)])
                    }
                    Rail {
                        start, relay, end, ..
                    } => match id {
                        "start" => json!(start),
                        "relay" => json!(relay),
                        "end" => json!(end),
                        _ => continue,
                    },
                    _ => unreachable!(),
                });
            }
            for id in route.anchors() {
                self.links
                    .entry(child_path(path, id))
                    .or_default()
                    .extend_from_slice(&data);
            }
        }
        Ok(())
    }

    pub(super) fn restore(
        &mut self,
        path: &str,
        input: &Input,
        layout: &mut Value,
        reservations: &mut Vec<Reservation>,
    ) -> bool {
        let Some(node) = self.nodes.get(path).filter(|n| &n.input == input) else {
            return false;
        };
        layout["children"]
            .as_array_mut()
            .unwrap()
            .push(node.seat.clone());
        if let Some(child) = &node.drawing {
            layout["formations"][node.seat["id"].as_str().unwrap()] = child.clone();
        }
        reservations.extend_from_slice(&node.reservations);
        true
    }

    pub(super) fn save(
        &mut self,
        path: &str,
        input: Input,
        seat: Value,
        drawing: Option<Value>,
        reservations: &[Reservation],
    ) {
        self.nodes.insert(
            path.into(),
            Arc::new(Node {
                input,
                seat,
                drawing,
                reservations: reservations.to_vec(),
            }),
        );
    }
}
