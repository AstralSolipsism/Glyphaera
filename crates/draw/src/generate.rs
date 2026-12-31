mod composition;
mod decisions;
mod diagnostics;
mod intent;
mod layers;
mod outline;
pub(crate) mod planar;
pub(crate) mod quality;
pub(crate) mod relations;
use composition::{
    chain, circle, dial, dress_from, knot, mount, offset_circle, path, plane, polygon, score,
};
pub use composition::{dress, motions, studies, wireframes};
pub use decisions::DecisionLog;
pub use diagnostics::{Rating, compare};
pub use intent::{Exploration, Intent, Structure, explore, explore_with_log};
pub use layers::{Composition, Editor, Inversion, Ornament, Region, Sector, Spatial, Spine};
pub use quality::inspect;

use crate::{Camera, Formation, POSTER_SIZE, Phase, Playback, Style, geometry::spiral, mesh};
use anyhow::Result;
use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Game and batch callers use the same selection, independent of batch history.
pub fn generate(seed: u64) -> Result<Vec<u8>> {
    Ok(sample(seed)?.config)
}

pub struct Sample {
    /// Zero-based position in the seed stream, including rejected candidates.
    pub index: usize,
    pub config: Vec<u8>,
    pub wire: Formation,
    pub first_rejected: Option<Formation>,
    pub distribution: &'static str,
    /// Editable layer choices, including those derived from the seed.
    pub composition: Option<Composition>,
    /// Local space requests made while retaining this variant.
    pub adjustments: Vec<String>,
    /// Initial mount decisions and the strokes grown on the fitted plates.
    pub regions: Vec<Region>,
    pub rejected: Vec<&'static str>,
    pub skeleton: quality::Skeleton,
}

pub fn sample(seed: u64) -> Result<Sample> {
    sample_for(seed, Playback::Lunar)
}

pub fn sample_for(seed: u64, playback: Playback) -> Result<Sample> {
    Ok(select(seed, playback, None)?.winner)
}

const BUDGET: usize = 128;
const POOL_SIZE: usize = 3;

/// Resolve a seed or replay one exact raw index, without visual diagnostics.
/// A rejected index is an error, never a request to find a replacement.
pub fn select(seed: u64, playback: Playback, variant: Option<usize>) -> Result<Selection<()>> {
    Source::Free(playback).select(seed, variant, None)
}

impl Composition {
    /// Generate a static asset using the same candidate stream as automatic selection.
    pub fn select(&self, seed: u64, variant: Option<usize>) -> Result<Selection<()>> {
        self.select_with(seed, variant, None)
    }

    /// Override the seed's emphasis without changing the construction stream.
    pub fn select_with(
        &self,
        seed: u64,
        variant: Option<usize>,
        emphasis: Option<Emphasis>,
    ) -> Result<Selection<()>> {
        Source::Plan(self, emphasis).select(seed, variant, None)
    }
}

/// The same source can be selected with or without a decision log.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source<'a> {
    Free(Playback),
    /// A static frame grown in space for a requested camera interval.
    Spatial(Spatial),
    Plan(&'a Composition, Option<Emphasis>),
    /// Query the unchanged free stream after fitting.
    Intent(Intent),
    /// Reserve structure before distributing space, then check the actual result.
    DirectV1(Intent),
}

enum Build<'a> {
    Still,
    Cast,
    Edit(&'a mut layers::Cache),
}

impl Source<'_> {
    /// Keep the static pick. Only its own unlocked geometry may satisfy the cast.
    pub fn cast(
        self,
        seed: u64,
        variant: Option<usize>,
        log: Option<&mut DecisionLog>,
    ) -> Result<Sample> {
        Ok(self.select_cast(seed, variant, log)?.winner)
    }

    /// Keep the original selection history when refitting its winner for motion.
    pub fn select_cast(
        self,
        seed: u64,
        variant: Option<usize>,
        mut log: Option<&mut DecisionLog>,
    ) -> Result<Selection<()>> {
        let unsupported = match self {
            Self::Free(Playback::Lunar) => Some("cast requires static playback"),
            Self::Spatial(_) => {
                Some("mount a spatial cast with Spatial::scene and Scene::set_cast after selection")
            }
            _ => None,
        };
        if let Some(reason) = unsupported {
            if let Some(log) = log {
                log.reset(seed, self);
            }
            anyhow::bail!(reason);
        }
        if let Some(index) = variant {
            return self.exact(seed, index, Build::Cast, log);
        }
        let mut pick = self.select(seed, None, log.as_deref_mut())?;
        let mut replay = log.as_ref().map(|_| DecisionLog::default());
        let cast = self.exact(seed, pick.winner.index, Build::Cast, replay.as_mut());
        if let Some((log, replay)) = log.zip(replay) {
            log.refit(replay);
        }
        pick.winner = Sample {
            rejected: pick.winner.rejected,
            first_rejected: pick.winner.first_rejected,
            ..cast?.winner
        };
        Ok(pick)
    }

    fn exact(
        self,
        seed: u64,
        index: usize,
        build: Build,
        log: Option<&mut DecisionLog>,
    ) -> Result<Selection<()>> {
        choose_with(seed, self, Some(index), build, log, |_| Ok(()))
    }

    pub fn select(
        self,
        seed: u64,
        variant: Option<usize>,
        log: Option<&mut DecisionLog>,
    ) -> Result<Selection<()>> {
        choose(seed, self, variant, log, |_| Ok(()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Emphasis {
    /// Follow the boundary in positive ink and close the arc with a cut seal.
    Trace,
    /// Pair the impressions across a chord or an open sector.
    Echo,
}

pub struct Selection<T = Rating, W = Sample> {
    pub winner: W,
    /// One result per attempt, in stream order. Only explicit comparisons carry ratings.
    pub trials: Vec<Result<T, String>>,
}

// The payload of a successful check is opaque to the selector.
pub(crate) fn choose<T>(
    seed: u64,
    source: Source,
    variant: Option<usize>,
    log: Option<&mut DecisionLog>,
    admit: impl Fn(Formation) -> Result<T>,
) -> Result<Selection<T>> {
    choose_with(seed, source, variant, Build::Still, log, admit)
}

fn choose_with<T>(
    seed: u64,
    source: Source,
    variant: Option<usize>,
    build: Build,
    mut log: Option<&mut DecisionLog>,
    admit: impl Fn(Formation) -> Result<T>,
) -> Result<Selection<T>> {
    if let Some(log) = &mut log {
        log.reset(seed, source);
    }
    let indices = variants(variant)?;
    if let Source::Spatial(request) = source {
        request.validate()?;
    }
    let mut trials = Vec::new();
    let mut pool = Vec::new();
    let mut next = search(seed, indices, source, build);
    let mut tail = Vec::new();
    let mut mismatches = 0;
    while let Some(sample) = next(&mut tail, log.as_deref_mut())? {
        trials.extend(
            sample
                .rejected
                .iter()
                .map(|reason| Err((*reason).to_owned())),
        );
        if let Source::Intent(intent) | Source::DirectV1(intent) = source
            && let Some(reason) = intent.mismatch(sample.structure())
        {
            if let Some(log) = &mut log {
                log.last().mismatch = Some(reason);
            }
            mismatches += 1;
            trials.push(Err(reason.to_owned()));
            continue;
        }
        let result = admit(Formation::parse(&sample.config)?);
        if result.is_ok() {
            pool.push(sample);
        }
        trials.push(result.map_err(|error| format!("{error:#}")));
        if pool.len() == POOL_SIZE {
            break;
        }
    }
    trials.extend(tail.into_iter().map(|reason| Err(reason.to_owned())));
    if pool.is_empty() {
        let first = trials[0].as_ref().err().unwrap();
        if let Some(index) = variant {
            anyhow::bail!("seed {seed} variant {index} rejected: {first}")
        }
        if mismatches > 0 {
            anyhow::bail!(
                "seed {seed} exhausted {BUDGET} variants: {mismatches} intent mismatches, {} engineering rejections",
                trials.len() - mismatches
            )
        }
        anyhow::bail!(
            "seed {seed} has no compatible candidate in {} attempts, first failure: {first}",
            trials.len()
        )
    }

    let winner = pool.swap_remove(default_slot(seed, pool.len()));
    if let Some(log) = log {
        log.winner = Some(winner.index);
    }
    Ok(Selection { winner, trials })
}

fn variants(variant: Option<usize>) -> Result<std::ops::Range<usize>> {
    Ok(match variant {
        Some(index) => {
            anyhow::ensure!(index < BUDGET, "variant {index} out of range 0..{BUDGET}");
            index..index + 1
        }
        None => 0..BUDGET,
    })
}

// Both drawing surfaces address the same 32 bytes by original variant number.
fn keys(seed: u64, indices: std::ops::Range<usize>) -> impl Iterator<Item = (usize, [u8; 32])> {
    let mut stream = blake3::Hasher::new()
        .update(&seed.to_le_bytes())
        .finalize_xof();
    stream.set_position(indices.start as u64 * 32);
    indices.map(move |index| {
        let mut key = [0; 32];
        stream.fill(&mut key);
        (index, key)
    })
}

// A separate seed draw leaves the layout and decoration bytes untouched.
fn default_slot(seed: u64, count: usize) -> usize {
    let key = blake3::Hasher::new()
        .update(b"variant")
        .update(&seed.to_le_bytes())
        .finalize();
    u32::from_le_bytes(key.as_bytes()[..4].try_into().unwrap()) as usize % count
}

/// Yield admitted, assembled candidates in stream order. Each carries the
/// rejection history since the previous success. A caller can stop at any time.
pub fn candidates(seed: u64, playback: Playback) -> impl Iterator<Item = Result<Sample>> {
    let mut next = search(seed, 0..BUDGET, Source::Free(playback), Build::Still);
    std::iter::from_fn(move || next(&mut Vec::new(), None).transpose())
}

// Keep the final run of failures available to the caller even when
// fewer than three compatible candidates exist in the entire budget.
fn search(
    seed: u64,
    indices: std::ops::Range<usize>,
    source: Source,
    mut build: Build,
) -> impl FnMut(&mut Vec<&'static str>, Option<&mut DecisionLog>) -> Result<Option<Sample>> {
    let (playback, requested, emphasis, theme, spatial) = match source {
        Source::Spatial(request) => (Playback::Static, None, None, None, Some(request)),
        Source::Plan(plan, emphasis) => (Playback::Static, Some(plan), emphasis, None, None),
        Source::Intent(intent) | Source::DirectV1(intent) => {
            (Playback::Static, None, None, intent.theme, None)
        }
        Source::Free(playback) => (playback, None, None, None, None),
    };
    let exact = indices.len() == 1;
    let automatic = playback == Playback::Static && requested.is_none() && spatial.is_none();
    let mut keys = keys(seed, indices);
    // A cluster can use two unnamed rings and one child per seat in the key.
    // Resolve against the actual mounts both before and after fitting the outline.
    let optional = match requested {
        Some(Composition::Cluster { .. }) => Formation::RING_IDS[..2]
            .iter()
            .map(|&id| id.to_owned())
            .chain((0..(32 - SEAT_OFFSET) / 3).map(node_id))
            .collect(),
        _ => Vec::new(),
    };
    move |rejected, mut log| {
        let mut first_rejected = None;
        for (index, key) in keys.by_ref() {
            // A raw variant owns its entire construction, including the root.
            let mut trace = layers::Trace::default();
            let mut composition = if automatic {
                let mut root = Composition::root(&key, &mut trace.adjustments);
                if let Source::DirectV1(intent) = source {
                    trace.direct(&key, &mut root, intent);
                }
                root
            } else {
                requested.cloned()
            };
            let mut record = log
                .as_deref_mut()
                .map(|l| l.begin(index, key[0], composition.as_ref()));
            let mut reservations = Vec::new();
            let layered = composition
                .as_mut()
                .filter(|plan| !matches!(plan, Composition::Cluster { .. }));
            let structured = layered.is_some();
            let mut cluster = matches!(layered, Some(Composition::Group { .. }));
            let (distribution, mut layout, wire, shortage) = if let Some(request) = spatial {
                let (name, layout) = request.construct(
                    &key,
                    &mut trace,
                    &mut reservations,
                    record.as_deref_mut(),
                )?;
                let wire = Formation::deserialize(&layout)?;
                (name, layout, wire, None)
            } else if let Some(plan) = layered {
                if let Composition::Group { seats, .. } = plan
                    && seats.len() != cluster_count(&key)
                {
                    const MISMATCH: &str = "group seat count mismatch";
                    if let Some(r) = &mut record {
                        r.conflict = Some(
                            json!({"path":"", "expected":cluster_count(&key),"actual":seats.len()}),
                        );
                        r.rejection = Some(MISMATCH.into());
                    }
                    rejected.push(MISMATCH);
                    continue;
                }
                layers::fit(
                    &key,
                    automatic,
                    plan,
                    &mut trace,
                    &mut reservations,
                    record.as_deref_mut(),
                    match &mut build {
                        Build::Edit(cache) => Some(cache),
                        _ => None,
                    },
                )
                .inspect_err(|error| {
                    if let Some(r) = &mut record {
                        r.observe(&trace.adjustments, &trace.regions);
                        r.rejection = Some(format!("{error:#}"));
                    }
                })?
            } else if automatic
                && let Some((name, mut layout)) =
                    composition::structure(key[0] >> 4, &key, matches!(build, Build::Cast))
            {
                if let Some(r) = &mut record {
                    r.origin = "structure";
                }
                if matches!(build, Build::Cast) {
                    trace
                        .adjustments
                        .push(format!("cast: reserve hinge on {name}"));
                }
                layout["playback"] = json!(playback);
                let wire = Formation::deserialize(&layout)?;
                (name, layout, wire, None)
            } else {
                cluster = true;
                let (name, mut layout) = compose(&key, playback, composition.is_some(), None)?;
                if let Build::Edit(cache) = &mut build {
                    cache.legacy_cluster(&layout);
                }
                if let Some(Composition::Cluster { links }) = &composition {
                    layout["links"] = json!(links);
                }
                if let Some(r) = &mut record {
                    r.origin = "legacy";
                    r.distribution = Some(name);
                }
                let Some(wire) =
                    outline::apply(&mut layout, key[6], &optional).inspect_err(|error| {
                        if let Some(r) = &mut record {
                            r.cluster_failure(&layout, format!("{error:#}"));
                        }
                    })?
                else {
                    const MISSING: &str = "missing cluster mount";
                    if let Some(r) = &mut record {
                        r.cluster_failure(&layout, MISSING.into());
                    }
                    rejected.push(MISSING);
                    continue;
                };
                (name, layout, wire, None)
            };
            if automatic {
                trace.regions.insert(0, Region::root(distribution));
            }
            if let Some(r) = &mut record {
                r.distribution = Some(distribution);
                if !structured {
                    r.initial = Some(decisions::snapshot(
                        &wire.initial_pose(),
                        composition.as_ref(),
                    ));
                }
            }
            let inspection = if let Some(reason) = shortage {
                const FAILURE: &str =
                    "composition below detail threshold: no room for requested layer";
                if exact {
                    if let Some(r) = &mut record {
                        r.observe(&trace.adjustments, &trace.regions);
                        r.rejection = Some(format!("{FAILURE} at {reason}"));
                    }
                    anyhow::bail!("seed {seed} variant {index} rejected: {FAILURE} at {reason}");
                }
                Err(FAILURE)
            } else {
                quality::inspect_with(&wire, spatial, |hit, pose| {
                    if let Some(r) = &mut record {
                        r.conflict = Some(hit.describe(&layout, pose));
                    }
                })
            };
            let mut skeleton = match inspection {
                Err(reason) => {
                    if let Some(r) = &mut record {
                        r.observe(&trace.adjustments, &trace.regions);
                        r.rejection = Some(reason.into());
                    }
                    first_rejected.get_or_insert(wire);
                    rejected.push(reason);
                    continue;
                }
                Ok(skeleton) => skeleton,
            };
            let style = theme.unwrap_or(if key[0] & 1 == 0 {
                Style::Amber
            } else {
                Style::Frost
            });
            // Structured layers must survive export. Only optional detail may be pruned.
            let mut wire = if structured || spatial.is_some() {
                wire
            } else {
                simplify(&mut layout, wire, record.as_deref_mut())?
            };
            if matches!(build, Build::Cast) && cluster {
                let mut fit_cast = || -> Result<_> {
                    if automatic && let Some(plan) = &mut composition {
                        layers::reserve_detail(
                            &key,
                            plan,
                            &mut wire,
                            &mut layout,
                            &mut reservations,
                            &mut trace.adjustments,
                        )?;
                    }
                    let locks = match requested {
                        Some(Composition::Group { mounts, .. }) => mounts.as_slice(),
                        _ => &[],
                    };
                    if let Some(mounts) =
                        layers::reserve_cast(&wire, &layout, locks, &mut trace.adjustments)?
                    {
                        for (child, [x, y, r]) in layout["children"]
                            .as_array_mut()
                            .unwrap()
                            .iter_mut()
                            .zip(&mounts)
                        {
                            child["offset"][0] = json!(x);
                            child["offset"][1] = json!(y);
                            child["scale"] = json!(r);
                        }
                        if let Some(Composition::Group { mounts: stored, .. }) = &mut composition {
                            *stored = mounts.into_iter().map(Some).collect();
                        }
                        // Refit from the uncut plane. A previous contour can have removed the halo.
                        layout["rings"] = cluster_base(&key, playback).0["rings"].take();
                        wire = outline::apply(&mut layout, key[6], &optional)?
                            .ok_or_else(|| anyhow::anyhow!("missing cast mount"))?;
                    }
                    quality::inspect(&wire).map_err(anyhow::Error::msg)
                };
                skeleton = fit_cast().inspect_err(|error| {
                    if let Some(r) = &mut record {
                        r.observe(&trace.adjustments, &trace.regions);
                        r.rejection = Some(error.to_string());
                    }
                })?;
            }
            let pose = wire.initial_pose();
            let camera = Camera::new(&pose, POSTER_SIZE);
            let mut seals = dress_from(&mut layout, style, key[1], !structured).peekable();
            layout["assembled"] = true.into();
            let accent = (playback == Playback::Static).then(|| {
                let emphasis = emphasis.unwrap_or(if key[0] & 2 == 0 {
                    Emphasis::Trace
                } else {
                    Emphasis::Echo
                });
                // A cluster leaf can carry an imprint too. Borrow its seal
                // without advancing the existing stream for crescent seats.
                let seal = if structured {
                    seals.next().unwrap()
                } else {
                    *seals.peek().unwrap()
                };
                (emphasis, seal)
            });
            assemble(&mut layout, &pose, camera, None, style, &mut seals, accent);
            if let Some((_, seal)) = accent {
                for reservation in reservations {
                    match reservation {
                        layers::Reservation::Strip(strip) => {
                            strip.dress(&mut layout, seal, &mut trace.adjustments)
                        }
                        layers::Reservation::Etch(etch) => {
                            etch.dress(&mut layout, &pose, &mut trace)
                        }
                    }
                }
                single_pose(&mut layout);
            }
            if let Some(r) = &mut record {
                r.observe(&trace.adjustments, &trace.regions);
            }
            let sample = Sample {
                index,
                config: serde_json::to_vec_pretty(&layout)?,
                wire,
                first_rejected,
                distribution,
                composition,
                adjustments: trace.adjustments,
                regions: trace.regions,
                rejected: std::mem::take(rejected),
                skeleton,
            };
            if let Some(r) = record {
                r.finish(&sample, &pose);
            }
            return Ok(Some(sample));
        }
        if rejected.len() == BUDGET {
            anyhow::bail!("seed {seed} exhausted candidates: {rejected:?}")
        }
        Ok(None)
    }
}

// The shared drawing builders emit channels in preset order. Write only
// the selected values in a standalone file, keeping point lists intact.
fn single_pose(layout: &mut Value) {
    fn fix(item: &mut Value, fields: &[&str]) {
        for field in fields {
            if let Some(value) = item.get_mut(*field)
                && value.is_array()
            {
                *value = value[0].take();
            }
        }
    }
    fn fix_paths(paths: &mut [Value]) {
        for path in paths {
            fix(path, &["scale", "angle_deg"]);
            if let Some(knot) = path.pointer_mut("/shape/knot") {
                fix(knot, &["inner"]);
            }
        }
    }
    fix(layout, &["tilt_deg", "arc_turns"]);
    for ring in layout["rings"].as_array_mut().unwrap() {
        fix(ring, &["radius", "depth", "fold_deg"]);
        let drawing = &mut ring["motif"]["drawing"];
        if let Some(regions) = drawing.get_mut("regions").and_then(Value::as_array_mut) {
            for region in regions {
                fix(&mut region["outer"], &["x", "y", "radius"]);
                if let Some(cut) = region.get_mut("cut") {
                    fix(cut, &["x", "y", "radius"]);
                }
            }
        }
        if let Some(paths) = drawing.get_mut("paths").and_then(Value::as_array_mut) {
            fix_paths(paths);
        }
    }
    for child in layout["children"].as_array_mut().unwrap() {
        if let Some(paths) = child.get_mut("etch").and_then(Value::as_array_mut) {
            fix_paths(paths);
        }
    }
    if let Some(locals) = layout.get_mut("formations").and_then(Value::as_object_mut) {
        for local in locals.values_mut() {
            single_pose(local);
        }
    }
}

// A small insert can cross the renderer's detail threshold during a fold.
// Keep its plate and incident links for the whole motion, and let dress_from
// put one seal on it. Each generated definition belongs to just one seat.
fn simplify(
    layout: &mut Value,
    wire: Formation,
    mut record: Option<&mut decisions::Attempt>,
) -> serde_json::Result<Formation> {
    fn prune(
        layout: &mut Value,
        pose: &crate::Pose,
        camera: Camera,
        playback: Playback,
        spinning: bool,
        mut record: Option<&mut decisions::Attempt>,
        parent: &str,
    ) {
        let size = Vec2::from_array(POSTER_SIZE.map(|n| n as f32));
        let margin = if playback == Playback::Lunar { 2. } else { 0. };
        for (i, local) in &pose.instances {
            let mount = &pose.formation.children()[*i];
            let key = &mount.id;
            let locals = layout["formations"].as_object_mut().unwrap();
            let seat = pose.satellites[*i];
            let mounted = if playback == Playback::Lunar && spinning {
                camera.swept_mount(seat)
            } else {
                camera.mounted(seat)
            };
            let px = mounted.pixel_radius(size);
            let minimum = mesh::MIN_INSTANCE_RADIUS_PX + margin;
            if px < minimum {
                let removed = locals.remove(key);
                if let Some(r) = &mut record
                    && removed.is_some()
                {
                    r.pruned.push(json!({
                        "path": decisions::child_path(parent, key), "px": px, "minimum_px": minimum,
                        "yaw": pose.yaw, "seconds": pose.seconds, "swept": playback == Playback::Lunar && spinning
                    }));
                }
                layout["children"][*i]
                    .as_object_mut()
                    .unwrap()
                    .remove("instance");
            } else if let Some(child) = locals.get_mut(key) {
                let path = record
                    .as_ref()
                    .map(|_| decisions::child_path(parent, key))
                    .unwrap_or_default();
                prune(
                    child,
                    local,
                    mounted,
                    playback,
                    spinning || mount.speed != 0.,
                    record.as_deref_mut(),
                    &path,
                );
            }
        }
    }
    let mut project = |pose: &crate::Pose| {
        prune(
            layout,
            pose,
            Camera::new(pose, POSTER_SIZE),
            wire.playback(),
            false,
            record.as_deref_mut(),
            "",
        )
    };
    if wire.playback() == Playback::Static {
        project(&wire.initial_pose());
    } else {
        for phase in Phase::ALL {
            let mut pose =
                rig::Rig::with_formation(phase, wire.clone()).pose(crate::still_time(phase));
            for yaw in [-rig::YAW, rig::YAW] {
                pose.yaw = yaw;
                project(&pose);
            }
        }
    }
    Formation::deserialize(&*layout)
}

impl Emphasis {
    // One impression travels with the structure. Leaving a seat empty in
    // one branch must never advance the material sequence in another.
    fn dress(self, layout: &mut Value, pose: &crate::Pose, camera: Camera, seal: &str) {
        use rig::{Motif, Relation, Shape};
        let Some(Motif::Drawing(frame)) = pose.motifs().next() else {
            return;
        };
        let rim = frame
            .paths
            .iter()
            .any(|p| p.engrave && matches!(p.shape, Shape::Fold(_)));
        let drawing = &mut layout["rings"][0]["motif"]["drawing"];
        if !rim
            && !pose
                .formation
                .relations()
                .iter()
                .any(|r| matches!(r, Relation::Cell { .. } | Relation::OnArc { .. }))
        {
            if frame.paths.iter().any(|p| p.engrave) {
                drawing["edging"] = seal.into();
            }
            return;
        }
        let size = Vec2::from(POSTER_SIZE.map(|n| n as f32));
        match self {
            Self::Trace => drawing["edging"] = seal.into(),
            Self::Echo => drawing["intensity"] = 0.46.into(),
        }
        for (i, seat) in pose.formation.children().iter().enumerate() {
            if seat.instance.is_some() || seat.face != rig::Face::Plate {
                continue;
            }
            // Only free plates can echo the rim. Beam joints stay bare.
            let free = rim
                && self == Self::Echo
                && !pose
                    .formation
                    .link_seats()
                    .any(|ends| ends.contains(&Some(i)));
            let marked = free
                || pose.formation.relations().iter().any(|rule| match rule {
                    Relation::Cell { seat: id, .. } => self == Self::Echo && id == &seat.id,
                    Relation::OnArc { seats, .. } => {
                        seats.last() == Some(&seat.id)
                            || (self == Self::Echo && seats.first() == Some(&seat.id))
                    }
                    _ => false,
                });
            if marked
                && camera.mounted(pose.satellites[i]).pixel_radius(size) * quality::INK
                    >= mesh::MIN_SEAL_PX
            {
                // Respect an explicit plate treatment, including a reserved blank.
                layout["children"][i]
                    .as_object_mut()
                    .unwrap()
                    .entry("seal")
                    .or_insert_with(|| seal.into());
            }
        }
    }
}

// Generated seats own their definition. Choose accents in the mounted frame,
// after screening, without changing paths or advancing the candidate stream.
fn assemble(
    layout: &mut Value,
    pose: &crate::Pose,
    camera: Camera,
    parent: Option<mesh::Parent>,
    style: Style,
    seals: &mut impl Iterator<Item = &'static str>,
    accent: Option<(Emphasis, &'static str)>,
) {
    if let Some((emphasis, seal)) = accent {
        emphasis.dress(layout, pose, camera, seal);
    }
    // Leave a crossing halo and partition tips clear. Only a single
    // difference of circles provides a continuous seat-bearing strip.
    if pose.rings.len() == 1
        && let Some(rig::Motif::Drawing(d)) = pose.formation.motifs().next()
        && let [region] = d.regions.as_slice()
        && region.cut.is_some()
    {
        let count = mesh::seal_count(pose, camera, region, parent);
        if count > 0 {
            let rim = &mut layout["rings"][0]["motif"]["drawing"]["regions"][0];
            rim["seals"] = seals.by_ref().take(count).collect::<Vec<_>>().into();
        }
        if region.reverse {
            layout["style"] = json!(match style {
                Style::Amber => Style::Frost,
                Style::Frost => Style::Amber,
            });
        }
    }
    for (index, local) in &pose.instances {
        let seat = &pose.formation.children()[*index];
        let child = &mut layout["formations"][&seat.id];
        assemble(
            child,
            local,
            camera.mounted(pose.satellites[*index]),
            Some((pose, camera, *index)),
            style,
            seals,
            accent,
        );
    }
}

fn local(kind: u8, n: u8, nested: bool) -> Value {
    let mut disc = match kind {
        0 => dial(n),
        1 => knot(n, 0.96, 0.13, 0.9, 0),
        2 => score(
            vec![circle(0.98)],
            vec![path(
                json!({"knot":{"lobes":n|1,"inner":[0.38,0.55,0.44,0.32],"gap":0.04}}),
                0.87,
                0.,
                4.,
            )],
        ),
        3 => score(
            vec![circle(0.99)],
            vec![
                path(
                    json!({"gears":{"driver":18,"follower":18+n,"speed":0.65}}),
                    0.74,
                    0.,
                    1.8,
                ),
                path(
                    json!({"ticks":{"count":n*10,"major":5,"inner":0.91}}),
                    0.97,
                    0.,
                    2.,
                ),
            ],
        ),
        4 => {
            let mut rim = circle(0.98);
            let offset = 0.18 + 0.025 * f32::from(n - 4);
            rim["cut"] = offset_circle(Vec2::X * offset, 0.96 - offset)["outer"].take();
            rim["reverse"] = true.into();
            score(vec![rim], vec![polygon(n, 0.86, 0.)])
        }
        _ => {
            let shape = match kind {
                5 => json!({"star":{"tips":n,"inner":0.47}}),
                6 => json!({"arches":{"lobes":n,"inner":0.56,"shoulder":0.85}}),
                _ => json!({"hypotrochoid":{"lobes":n,"reach":1.8}}),
            };
            score(
                vec![circle(0.96)],
                vec![path(shape, 0.91, 90., 3.), polygon(n, 0.61, 90.)],
            )
        }
    };
    let drawing = &mut disc["rings"][0]["motif"]["drawing"];
    if !matches!(kind, 3 | 4) {
        drawing["border"] = true.into();
        if nested {
            let core = score(
                vec![circle(0.95)],
                vec![polygon(n + 1, 0.73, 0.), polygon(n + 1, 0.73, 30.)],
            );
            mount(&mut disc, "core", Vec2::ZERO, 0.22, 0.06, Some(core))["speed"] = (-0.53).into();
        }
    }
    disc
}

fn subtree(primary: bool, radius: f32, [a, b, c]: [u8; 3]) -> Result<Value> {
    let n = 4 + c % 6;
    if primary && a & 1 == 1 {
        // A second, local trajectory inside the focal plate.
        let mut group = score(vec![circle(0.97), circle(0.9)], vec![]);
        let gauge = (a & 4 != 0).then_some(0.03);
        let focus = local(b % 8, n, true);
        let satellite = local((b % 8 + 3) % 8, n + 1, false);
        if a & 8 == 0 {
            chain(
                &mut group,
                [(0.48, Some(focus)), (0.29, Some(satellite)), (0.14, None)],
                spiral(Vec2::ZERO, f32::from(a), 246., [0.32, 0.72]),
                gauge,
            );
        } else {
            let axis = Vec2::from_angle(f32::from(a).to_radians());
            chain(
                &mut group,
                [(0.54, Some(focus)), (0.25, Some(satellite))],
                |t| axis * (0.95 * t - 0.31),
                gauge,
            );
        }
        outline::apply(&mut group, c, &[])?;
        Ok(group)
    } else {
        Ok(local(b % 8, n, primary || (radius > 0.3 && a & 1 == 1)))
    }
}

// The key reserves eleven bytes for material and layout, then three per seat.
const SEAT_OFFSET: usize = 11;

fn node_id(i: usize) -> String {
    format!("node{i}")
}

fn cluster_count(k: &[u8; 32]) -> usize {
    // Give sparse arrangements half weight since they pass screening more often.
    3 + usize::from((k[2] % 9).div_ceil(2))
}

fn cluster_base(k: &[u8; 32], playback: Playback) -> (Value, Vec2, Vec2) {
    let axis = Vec2::from_angle((f32::from(k[4]) / 255. - 0.5) * 1.25);
    let hub = axis * (f32::from(k[5]) / 255. - 0.5) * 0.68;
    let count = cluster_count(k);
    let mut base = match k[6] % 4 {
        0 => score(
            vec![],
            vec![path(
                json!({"polygon":{"sides":count,"opening":0.72}}),
                0.94,
                45.,
                2.,
            )],
        ),
        1 => {
            let mut rim = circle(1.);
            rim["cut"] = offset_circle(hub + axis * 0.32, 0.89)["outer"].take();
            rim["fill"] = 0.18.into();
            score(vec![rim], vec![])
        }
        2 => score(
            vec![offset_circle(hub, 0.81), circle(1.)],
            vec![polygon(3, 0.98, 90.)],
        ),
        _ => score(vec![offset_circle(hub, 0.5)], vec![]),
    };
    if k[7] & 1 != 0 {
        let mut halo = plane(
            json!({"regions":[circle(1.),circle(0.965)]}),
            0.,
            f32::from(k[4]),
        );
        halo["fold_deg"] = match playback {
            Playback::Static => 26.into(),
            Playback::Lunar => json!([26, 58, -63, 38]),
        };
        base["rings"].as_array_mut().unwrap().push(halo);
    }
    match playback {
        Playback::Static => base["playback"] = json!(playback),
        Playback::Lunar => base["rings"][0]["fold_deg"] = json!([0, 12, -18, 8]),
    }
    (base, axis, hub)
}

fn compose(
    k: &[u8; 32],
    playback: Playback,
    cluster: bool,
    mut group: Option<layers::Group<'_, '_>>,
) -> Result<(&'static str, Value)> {
    let count = cluster_count(k);
    let family = k[3] % 4;
    let (mut base, axis, hub) = cluster_base(k, playback);
    let curl = spiral(
        hub,
        f32::from(k[8]),
        140. + f32::from(k[9]) * 0.65,
        [0.63, 1.07],
    );
    let main = 0.39 + f32::from(k[10] % 28) * 0.01;
    let (seats, _) = k[SEAT_OFFSET..].as_chunks::<3>();
    for (i, &[a, b, c]) in seats.iter().take(count).enumerate() {
        let t = (i as f32 - 1.) / (count - 2) as f32;
        let reach = 0.62 + f32::from(b) * 0.0017;
        let side = if i % 2 == 0 { 1. } else { -1. };
        let at = if i == 0 {
            hub
        } else {
            match family {
                0 => curl(t),
                1 => {
                    // Keep the ends within reach and open up the turns beside
                    // the focal plate. Reuse the spiral's two trajectory bytes.
                    let along = 2. * t - 1.;
                    let span = 0.76 + f32::from(k[8]) / 255. * 0.31;
                    let flare = 0.18 + f32::from(k[9]) / 255. * 0.2;
                    let across = reach * (0.55 + flare * (1. - along.abs()));
                    axis * (along * span) + axis.perp() * (side * across)
                }
                2 => hub + axis.rotate(Vec2::from_angle(f32::from(a) * 0.025)) * reach,
                _ => axis * side * reach + axis.perp() * (t - 0.5) * 1.24,
            }
        };
        let radius = if i == 0 {
            main
        } else if i == count - 1 {
            0.12
        } else {
            0.16 + f32::from(c % 23) * 0.01
        };
        let seat = if let Some(group) = &mut group {
            group.place(&mut base, i, at, axis, radius)?;
            let seat = &mut base["children"][i];
            seat["offset"][2] = json!(0.06);
            seat
        } else {
            // Only an ordinary static leaf can trade its local star or knot
            // for an imprint. Keep the focal group and seats with a core.
            let child = if i == count - 1 {
                None
            } else if playback == Playback::Static && i > 0 && a & 1 == 0 && b % 4 == 1 {
                let key = blake3::keyed_hash(k, &[i as u8]);
                Some(composition::imprint(key.as_bytes(), axis, 3 + c % 6, None))
            } else {
                Some(subtree(i == 0, radius, [a, b, c])?)
            };
            mount(&mut base, &node_id(i), at, radius, 0.06, child)
        };
        let sign = if a & 2 == 0 { 1. } else { -1. };
        seat["speed"] = (sign * (0.08 + f32::from(c) * 0.001)).into();
        if playback == Playback::Lunar {
            seat["axis_deg"] = a.into();
            seat["fold_delta_deg"] = json!([0, sign * 25., -sign * 38., sign * 15.]);
            seat["unfold"] = json!([
                [0, 0, 0],
                [0, 0, sign * 0.12],
                [0, 0, -sign * 0.18],
                [0, 0, 0]
            ]);
        }
        if !cluster && i > 0 && a % 4 != 0 {
            let from = if a & 4 == 0 { 0 } else { i - 1 };
            let mut link = json!({"from":node_id(from),"to":node_id(i),"power":"always"});
            if playback == Playback::Lunar && a & 8 != 0 {
                link["power"] = json!({"lace":[true,false,true,false]});
            }
            if a & 16 != 0 {
                link["route"] = json!({"beam":{"gauge":0.035,"rim":true}});
            } else {
                link["bend"] = 0.12.into();
            }
            base["links"].as_array_mut().unwrap().push(link);
        }
    }
    Ok((
        ["spiral", "zigzag", "scatter", "flanks"][usize::from(family)],
        base,
    ))
}

#[cfg(test)]
pub(crate) fn first_candidate(seed: u64, playback: Playback) -> Result<Sample> {
    candidates(seed, playback).next().unwrap()
}

#[cfg(test)]
fn lunar_candidate(seed: u64, index: usize) -> Sample {
    candidates(seed, Playback::Lunar)
        .map(Result::unwrap)
        .find(|sample| sample.index == index)
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rig::{Drawing, Motif, Rig, Shape};

    fn drawing(pose: &crate::Pose) -> &Drawing {
        let Some(Motif::Drawing(d)) = pose.formation.motifs().next() else {
            panic!()
        };
        d
    }

    #[test]
    fn a_broken_cell_reports_its_relation_before_the_clipped_wall() -> Result<()> {
        let sample = select(2092403, Playback::Static, Some(4))?.winner;
        let mut layout: Value = serde_json::from_slice(&sample.config)?;
        layout["rings"][0]["motif"]["drawing"]["paths"][1]["scale"] = json!(2.);
        let conflict = |layout: &Value, reason| {
            let wire = Formation::deserialize(layout).unwrap();
            let mut hit = Value::Null;
            let result =
                quality::inspect_with(&wire, None, |c, pose| hit = c.describe(layout, pose));
            assert_eq!(result.err(), Some(reason));
            hit
        };
        let cell = conflict(&layout, "unscreened relation");
        assert_eq!(cell["relation"], layout["relations"][0]);
        assert!(cell.get("ring_path").is_none());
        layout["relations"] = json!([]);
        let wall = conflict(&layout, "clipped path");
        assert_eq!(wall["ring_path"], json!([0, 1]));
        assert!(wall.get("relation").is_none());
        Ok(())
    }

    #[test]
    fn spiral_leaves_share_an_imprint_without_a_layer_plan() -> Result<()> {
        let sample = select(2080004, Playback::Static, Some(0))?.winner;
        assert!(sample.composition.is_none());
        let pose = Formation::parse(&sample.config)?.initial_pose();
        let keys: Vec<_> = pose
            .instances
            .iter()
            .filter_map(|(_, leaf)| {
                let d = drawing(leaf);
                d.paths
                    .iter()
                    .any(|p| p.engrave)
                    .then(|| d.edging.as_deref().unwrap())
            })
            .collect();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0], keys[1]);
        Ok(())
    }

    fn static_cluster(seed: u64, index: usize) -> Result<Sample> {
        let (layout, _) = quality::cluster(seed, index as u64, Playback::Static);
        let plan = Composition::Cluster {
            links: serde_json::from_value(layout["links"].clone())?,
        };
        Ok(plan.select(seed, Some(index))?.winner)
    }

    #[test]
    fn same_candidate_keeps_detail_only_where_it_fits() -> Result<()> {
        // 49.20 px clears the renderer's threshold but not the motion margin.
        let first = first_candidate(0, Playback::Static)?.wire.initial_pose();
        assert!(
            first.instances[0].1.formation.children()[1]
                .instance
                .is_some()
        );
        for (seed, index) in [(30, 2), (6, 1)] {
            let still = static_cluster(seed, index)?;
            let lunar = first_candidate(seed, Playback::Lunar)?;
            let a = still.wire.initial_pose();
            let b = if seed == 6 {
                // This candidate now fails during the fold. Keep checking
                // the same geometry against the moving detail threshold.
                assert_eq!(lunar.rejected[index], "intersecting plates");
                let (mut layout, wire) = quality::cluster(seed, index as u64, Playback::Lunar);
                simplify(&mut layout, wire, None)?.initial_pose()
            } else {
                assert_eq!(lunar.index, index);
                lunar.wire.initial_pose()
            };
            assert_eq!(a.satellites, b.satellites);
            let group = &a.instances[0].1;
            assert_eq!(group.satellites, b.instances[0].1.satellites);
            assert_eq!(group.instances.len(), 2);
            assert_eq!(b.instances[0].1.instances.len(), 1);
            let config: Value = serde_json::from_slice(&still.config)?;
            assert!(config["rings"][0]["radius"].is_number());
            assert!(config["children"][0].get("unfold").is_none());
            assert!(config["formations"]["node0"]["formations"]["node1"].is_object());
            assert!(group.instances[0].1.instances.is_empty()); // undersized core
        }
        Ok(())
    }

    #[test]
    fn arc_and_chamber_can_exchange_layers_without_dressing_the_chord() -> Result<()> {
        for (seed, index) in [(22, 13), (28, 9)] {
            let sample = lunar_candidate(seed, index);
            let pose =
                Rig::with_formation(Phase::New, Formation::parse(&sample.config)?).pose(2.75);
            let wire = Rig::with_formation(Phase::New, sample.wire).pose(2.75);
            assert_eq!(pose.satellites, wire.satellites);
            let focus = &pose.instances[0].1;
            assert_eq!(focus.satellites, wire.instances[0].1.satellites);
            let (arc, chamber) = if seed == 22 {
                (drawing(&pose), drawing(focus))
            } else {
                (drawing(focus), drawing(&pose))
            };
            assert!(arc.regions[0].cut.is_some() && !arc.border);
            assert_eq!(arc.regions[0].seals.len(), if seed == 22 { 1 } else { 2 });
            assert!(chamber.regions.is_empty() && !chamber.border);
            assert!(matches!(chamber.paths[1].shape, Shape::Fold(_)));
        }
        Ok(())
    }

    #[test]
    fn mounted_width_and_siblings_limit_the_reverse_engraving() -> Result<()> {
        let rig = Rig::with_formation(
            Phase::New,
            Formation::parse(&lunar_candidate(20, 4).config)?,
        );
        let initial = rig.pose(0.);
        let start = Camera::new(&initial, POSTER_SIZE);
        let pose = rig.pose(rig::STATIC_TIME);
        let main = &pose.instances[0].1;
        let small = &pose.instances[1].1;
        let band = &drawing(main).regions[0];
        let camera = Camera::new(&pose, POSTER_SIZE);
        assert!(band.reverse && drawing(small).regions[0].reverse);
        assert_ne!(main.formation.style(), pose.formation.style());
        // Two fit at t=0, but one would already be hidden in the exported frame.
        assert_eq!(
            mesh::seal_count(
                &initial.instances[0].1,
                start.mounted(initial.satellites[0]),
                band,
                Some((&initial, start, 0))
            ),
            2
        );
        assert_eq!(band.seals.len(), 1);
        let still = Formation::parse(&static_cluster(20, 4)?.config)?.initial_pose();
        assert_eq!(drawing(&still.instances[0].1).regions[0].seals, band.seals);
        assert!(drawing(small).regions[0].seals.is_empty());
        // The same band in isolation has room for four. At the smaller
        // scale even the first impression must fit the projected ink.
        assert_eq!(
            mesh::seal_count(main, camera.mounted(pose.satellites[0]), band, None),
            4
        );
        assert_eq!(
            mesh::seal_count(main, camera.mounted(pose.satellites[3]), band, None),
            0
        );
        Ok(())
    }
}
