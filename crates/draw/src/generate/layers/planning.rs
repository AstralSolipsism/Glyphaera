//! Reserve occupants in the seed's address space, then share unused margins
//! between neighbors. Only the accepted geometry is stored in Composition.
use super::{
    Attempt, Bounds, Camera, Composition, MIN_INSTANCE_RADIUS_PX, MIN_SEAL_PX, POSTER_SIZE, Pose,
    Reservation, Sector, Trace, Vec2, decisions, quality, static_layout,
};
use crate::{Formation, generate::Intent};
use anyhow::Result;
use serde_json::{Value, json};

impl Composition {
    pub(super) fn prepare(&mut self, key: &[u8; 32], automatic: bool) -> Option<Bounds> {
        match self {
            Self::Group { mounts, .. } if mounts.is_empty() => Some(if automatic {
                Bounds::Automatic
            } else {
                Bounds::Explicit
            }),
            Self::Radial {
                rim, sectors, hole, ..
            } if rim.is_empty() => {
                *rim = Self::mixed_rim(key, sectors.len());
                for r in rim {
                    *r += (1. - *r) * *hole;
                }
                Some(Bounds::SharedRim)
            }
            Self::Radial { .. } if automatic => Some(Bounds::Automatic),
            _ => None,
        }
    }

    pub(super) fn group(k: &[u8; 32]) -> Self {
        Self::Group {
            links: Vec::new(),
            seats: vec![None; crate::generate::cluster_count(k)],
            mounts: Vec::new(),
        }
    }
}

// Inversion exchanges the primary and secondary seats. In single-center
// mode the secondary must be bound before the free seat streams run.
fn primary(pair: &mut super::Pair, inverted: bool, single: bool) -> &mut Option<Box<Composition>> {
    if single {
        pair[usize::from(!inverted)] = Some(Box::new(Composition::Blank));
    }
    &mut pair[usize::from(inverted)]
}

impl Trace {
    // Reserve on the raw variant, before the independent seat streams and
    // their bridges are drawn. Blank is a binding, None is still a free draw.
    pub(in crate::generate) fn direct(
        &mut self,
        k: &[u8; 32],
        root: &mut Option<Composition>,
        intent: Intent,
    ) {
        use Composition::*;
        if intent.multi_center.is_none() && intent.intricate.is_none() && intent.eccentric.is_none()
        {
            return;
        }
        self.direction = Some(intent);
        let one = intent.multi_center == Some(false);
        let slots: Vec<_> = match root.get_or_insert_with(|| Composition::group(k)) {
            Group { seats, .. } => seats.iter_mut().collect(),
            Split {
                tip,
                bottom,
                north,
                south,
                ..
            } => {
                if let Some(off) = intent.eccentric {
                    let lead = Vec2::from(tip.unwrap_or_else(|| super::tips(k)[0].into()))
                        .normalize()
                        * 0.99;
                    *tip = Some(lead.into());
                    *bottom = Some((-lead * if off { 0.5 } else { 1. }).into());
                }
                vec![north, south]
            }
            Rail {
                start, relay, end, ..
            } => vec![start, end, relay],
            Radial { sectors, rim, .. } => {
                let mut active: Vec<_> = sectors
                    .iter_mut()
                    .enumerate()
                    .filter_map(|(i, s)| Some((i, s.as_mut()?)))
                    .collect();
                active.sort_by(|(a, _), (b, _)| {
                    let reach = |i: usize| rim[i].min(rim[(i + 1) % rim.len()]);
                    reach(*b).total_cmp(&reach(*a))
                });
                if intent.intricate == Some(true)
                    && let Some(focus) = active
                        .iter()
                        .position(|(_, s)| matches!(s, Sector::Pack(_) | Sector::Tile(_)))
                {
                    // Request one full arc instead of dividing it into two
                    // small seats. Keep every arm, ornament and opening.
                    active.swap(0, focus);
                    *active[0].1 = Sector::Frieze {
                        ornament: None,
                        seat: None,
                    };
                }
                if intent.eccentric == Some(true)
                    && let Some(&(i, _)) = active.first()
                {
                    let j = (i + 1) % rim.len();
                    rim[i] = 1.;
                    rim[j] = 1.;
                }
                active
                    .into_iter()
                    .map(|(_, s)| match s {
                        Sector::Pack(pair) | Sector::Tile(pair) => primary(pair, false, one),
                        Sector::Arm { seat, .. } | Sector::Frieze { seat, .. } => seat,
                    })
                    .collect()
            }
            Band {
                seats, inversion, ..
            } => seats
                .iter_mut()
                .flatten()
                .map(|pair| primary(pair, inversion.is_some(), one))
                .collect(),
            Orbit { seats, .. } => seats.iter_mut().filter(|s| s.is_some()).collect(),
            _ => unreachable!(),
        };
        for (i, seat) in slots.into_iter().enumerate() {
            let plan = if i > 0 && one {
                Blank
            } else if i == 0 && intent.intricate == Some(true) {
                Split {
                    chord_deg: None,
                    links: Vec::new(),
                    tip: None,
                    bottom: None,
                    north: Some(Box::new(Insert)),
                    south: None,
                }
            } else if i == 0
                || (i == 1 && intent.multi_center == Some(true))
                || (intent.intricate == Some(false)
                    && matches!(seat.as_deref(), Some(Inherit { .. })))
            {
                Insert
            } else {
                continue;
            };
            *seat = Some(Box::new(plan));
        }
    }
}

// Compute one footprint per root plate from the projected sizes of its
// descendants. Independent drawings share their carrier with surface marks.
// The strongest requirement sets the minimum, not the sum of nested areas.
fn loads(pose: &Pose, reservations: &[Reservation]) -> Vec<f32> {
    let mut marks = std::collections::BTreeMap::new();
    for item in reservations {
        let (path, px) = match item {
            Reservation::Etch(e) if e.budget > 0 => (&e.path, MIN_SEAL_PX),
            Reservation::Strip(s) if s.reason.is_none() && !s.path.is_empty() => {
                (&s.path, 2. * MIN_SEAL_PX / s.depth)
            }
            _ => continue,
        };
        let entry = marks.entry(path.as_str()).or_insert(0_f32);
        *entry = entry.max(px);
    }
    fn plate(
        pose: &Pose,
        i: usize,
        camera: Camera,
        path: &str,
        marks: &std::collections::BTreeMap<&str, f32>,
    ) -> f32 {
        let camera = camera.mounted(pose.satellites[i]);
        let px = camera.pixel_radius(Vec2::from(POSTER_SIZE.map(|n| n as f32)));
        let mark = marks.get(path).copied().unwrap_or_default() / px;
        // Only expanded instances have a projection. The engineering check
        // rejects an exhausted plane budget independently of this estimate.
        let Some((_, local)) = pose.instances.iter().find(|(j, _)| *j == i) else {
            return mark;
        };
        let mut need = mark.max((MIN_INSTANCE_RADIUS_PX + 1.) / px);
        for (j, s) in local.satellites.iter().enumerate() {
            let next = decisions::child_path(path, &local.formation.children()[j].id);
            need = need
                .max(s.center.truncate().length() + s.radius)
                .max(plate(local, j, camera, &next, marks));
        }
        need
    }
    let camera = Camera::new(pose, POSTER_SIZE);
    pose.formation
        .children()
        .iter()
        .enumerate()
        .map(|(i, s)| plate(pose, i, camera, &s.id, &marks))
        .collect()
}

// Keep the protected core of surplus space. Leave deficits to the actual
// projection fit, which can change the inner boundary before growing a carrier.
fn retain(load: f32) -> f32 {
    quality::INK + (1. - quality::INK) * load.min(1.)
}

impl Composition {
    fn allocate(&mut self, pose: &Pose, reservations: &[Reservation], eccentric: Option<bool>) {
        let mut needs = loads(pose, reservations);
        match self {
            Self::Group { mounts, .. } => {
                // A bare socket still has to support both rails of the beam.
                for ((_, route), ends) in pose.routes().zip(pose.formation.link_seats()) {
                    if let rig::Route::Beam { gauge, .. } = route {
                        for i in ends.into_iter().flatten() {
                            needs[i] = needs[i].max(0.5 * gauge / pose.satellites[i].radius);
                        }
                    }
                }
                let mut moment = Vec2::ZERO;
                let mut area = 0.;
                let mut positions = Vec::new();
                for (i, seat) in pose.satellites.iter().enumerate() {
                    let r = seat.radius * retain(needs[i]);
                    let p = seat.center.truncate();
                    positions.push(Some([p.x, p.y, r]));
                    if pose.formation.children()[i].instance.is_some() {
                        moment += p * r * r;
                        area += r * r;
                    }
                }
                if let Some(off) = eccentric
                    && area > 0.
                {
                    let center = moment / area;
                    let target = if off {
                        center.try_normalize().unwrap_or(Vec2::X) * 0.2
                    } else {
                        Vec2::ZERO
                    };
                    for [x, y, _] in positions.iter_mut().flatten() {
                        *x += target.x - center.x;
                        *y += target.y - center.y;
                    }
                }
                *mounts = positions;
            }
            Self::Radial {
                rim, hole, sectors, ..
            } => {
                let n = rim.len();
                let mut widths = vec![0_f32; n];
                let mut support = vec![0.; n];
                for (i, seat) in pose.formation.children().iter().enumerate() {
                    if let Ok(index) = seat.id.parse::<usize>() {
                        let w = &mut widths[index / 2];
                        *w = w.max(needs[i]);
                        if matches!(sectors[index / 2], Some(Sector::Arm { .. })) {
                            support[index / 2] = seat.scale;
                        }
                    }
                }
                let mut margin = vec![0.; n];
                for reservation in reservations {
                    if let Reservation::Strip(s) = reservation
                        && s.path.is_empty()
                        && s.reason.is_none()
                    {
                        margin[s.seat.parse::<usize>().unwrap() / 2] = s.depth;
                    }
                }
                for (i, v) in rim.iter_mut().enumerate() {
                    // Both sectors use this vertex, including at the seam. Keep
                    // the bridge corridor and put the strip outside the plate.
                    let outer = |j: usize| {
                        let inner = *hole + support[j];
                        inner + (*v - inner) * retain(widths[j]) + margin[j]
                    };
                    *v = outer(i).max(outer((i + n - 1) % n)).min(1.);
                }
            }
            _ => unreachable!(),
        }
    }

    fn reserve(&mut self, path: &str) {
        let mut node = self;
        let mut steps = path.split('/').peekable();
        while let Some(id) = steps.next() {
            let slot = node.child(id);
            if steps.peek().is_none() {
                *slot = Some(Box::new(Self::Insert));
                break;
            }
            node = slot.as_deref_mut().unwrap();
        }
    }
}

impl Trace {
    // An extra independent seat is optional. When it cannot fit, plan the
    // original occupants together before reverting to the original geometry.
    pub(super) fn plan(
        &mut self,
        key: &[u8; 32],
        bounds: Bounds,
        current: &mut Composition,
        pose: &Pose,
        reservations: &mut Vec<Reservation>,
        mut record: Option<&mut Attempt>,
    ) -> Option<(Value, Formation)> {
        let mut allocation = current.clone();
        allocation.allocate(pose, reservations, self.direction.and_then(|i| i.eccentric));
        let request = self.request.take().filter(|_| self.direction.is_none());
        let mut pending = Vec::new();
        for extra in request.as_ref().map(Some).into_iter().chain([None]) {
            let mut trial = allocation.clone();
            if let Some((path, _)) = extra {
                trial.reserve(path);
            }
            let assigned = record.as_ref().map(|_| json!(trial));
            let mut changes = Vec::new();
            let mut snapshot = None;
            let mut conflict = None;
            let candidate = settle(
                key,
                bounds,
                &mut trial,
                &mut pending,
                &mut changes,
                record.as_deref_mut(),
            )
            .map_err(|error| format!("{error:#}"))
            .and_then(|(layout, wire)| {
                let projected = wire.initial_pose();
                snapshot = record
                    .as_ref()
                    .map(|_| decisions::snapshot(&projected, Some(&trial)));
                quality::readable(&projected, Camera::new(&projected, POSTER_SIZE))
                    .map_err(|m| m.reason())?;
                quality::check_with(&projected, |hit, p| {
                    conflict = record.as_ref().map(|_| hit.describe(&layout, p));
                })?;
                Ok((layout, wire))
            });
            if let Some(r) = &mut record {
                let mut attempt = json!({
                    "request":extra.map(|(path,draw)|json!({"path":path,"draw_px":draw})),
                    "allocation":assigned, "changes":changes,"failure":candidate.as_ref().err(),
                    "conflict":conflict,"trial":snapshot
                });
                if candidate.is_err() {
                    attempt["placement"] = std::mem::take(&mut r.placement).into();
                } else {
                    r.fitted = snapshot;
                }
                r.planning.push(attempt);
            }
            if let Ok(accepted) = candidate {
                self.adjustments.extend(changes);
                if let Some((path, _)) = extra {
                    self.adjustments
                        .push(format!("{path}: recover independent insert"));
                }
                *current = trial;
                *reservations = pending;
                return Some(accepted);
            }
        }
        None
    }
}

// Solve inner demands first so a nested shortfall cannot force an oversized
// carrier into a crowded group. A failed proposal never spends a seat.
fn settle(
    key: &[u8; 32],
    bounds: Bounds,
    trial: &mut Composition,
    reservations: &mut Vec<Reservation>,
    changes: &mut Vec<String>,
    record: Option<&mut Attempt>,
) -> Result<(Value, Formation)> {
    let mut original = trial.clone();
    loop {
        let (_, layout, wire) = static_layout(key, trial, None, reservations, None, None)?;
        let pose = wire.initial_pose();
        if let Err(missing) = quality::readable(&pose, Camera::new(&pose, POSTER_SIZE)) {
            let growth = (MIN_INSTANCE_RADIUS_PX + 1.) / missing.pixels;
            if let Some(change) = trial.expand(&mut original, &missing.path, growth, bounds, None) {
                changes.push(format!("{}, try {change}", missing.reason()));
                continue;
            }
        }
        if let Composition::Group { mounts, .. } = trial
            && let Some(positions) = super::group::fit(&pose, &layout, &[], record)
        {
            *mounts = positions;
            let (_, layout, wire) = static_layout(key, trial, None, reservations, None, None)?;
            return Ok((layout, wire));
        }
        return Ok((layout, wire));
    }
}
