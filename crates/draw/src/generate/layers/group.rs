//! Project a violated constraint back onto the movable root mounts. All group
//! seats share the base plane, including the physical sockets of their beams.
use super::{Attempt, Camera, POSTER_SIZE, Pose, Vec2, quality};
use crate::{
    geometry::{arc_points, frame_violation},
    mesh::MIN_INSTANCE_RADIUS_PX,
};
use serde_json::{Value, json};

type Mounts = [Option<[f32; 3]>];

// A child plate moves with its carrier, including the carrier's current spin.
fn disc(pose: &Pose, (i, child): (usize, Option<usize>)) -> (Vec2, f32) {
    let seat = pose.satellites[i];
    let mut center = seat.center.truncate();
    let mut radius = seat.radius;
    if let Some(j) = child {
        let (_, local) = pose.instances.iter().find(|(k, _)| *k == i).unwrap();
        let insert = local.satellites[j];
        center += Vec2::from_angle(seat.spin).rotate(insert.center.truncate()) * radius;
        radius *= insert.radius;
    }
    (center, radius)
}

fn locked(locks: &Mounts, i: usize) -> bool {
    locks.get(i).is_some_and(Option::is_some)
}

// Minimum squared displacement of the free mounts for a relative correction.
// A plate can be both an endpoint and the carrier of an obstructing insert.
fn shift(pose: &mut Pose, locks: &Mounts, terms: &[(usize, f32)], delta: Vec2) -> Option<()> {
    let mut weights = vec![0.; pose.satellites.len()];
    for &(i, w) in terms {
        if !locked(locks, i) {
            weights[i] += w;
        }
    }
    let sum = weights.iter().map(|w| w * w).sum::<f32>();
    if sum == 0. {
        return None;
    }
    for (seat, weight) in pose.satellites.iter_mut().zip(weights) {
        seat.center += (delta * (weight / sum)).extend(0.);
    }
    Some(())
}

fn inward(camera: Camera, seat: rig::Disc, margin: f32) -> Option<Vec2> {
    let (edge, excess) = frame_violation(camera.plate(seat), POSTER_SIZE)?;
    let normal = Vec2::from_angle(seat.spin).rotate(edge.try_normalize()?);
    Some(-normal * (seat.radius * excess / edge.length() + margin))
}

fn reroute(pose: &mut Pose, locks: &Mounts, hit: &quality::Conflict, margin: f32) -> Option<()> {
    let bridge = hit.bridge.as_ref()?;
    let (ends, via) = {
        let (ends, mut others) = pose.formation.link_anchors().nth(bridge.index)?;
        (ends, others.nth(bridge.branch.unwrap_or(0)).flatten())
    };
    let [Some(a), Some(b)] = ends else {
        return None;
    };
    let (link, route) = pose.routes().nth(bridge.index)?;
    if let rig::Route::Arc { via: point, .. } = route {
        // Translate the three anchors together. Screen the same chord samples
        // whether pushing away from an insert or back inside the frame.
        let anchors = [(a, 1. / 3.), (b, 1. / 3.), (via?, 1. / 3.)];
        let points = arc_points(link.start.center, point.center, link.end.center);
        if let Some(&blocker) = hit.seats.first() {
            let (center, radius) = disc(pose, blocker);
            let delta = points
                .map(|p| p.truncate() - center)
                .min_by(|x, y| x.length_squared().total_cmp(&y.length_squared()))?;
            let clearance = quality::INK * radius + margin;
            return shift(
                pose,
                locks,
                &[anchors[0], anchors[1], anchors[2], (blocker.0, -1.)],
                delta.try_normalize()? * (clearance - delta.length()),
            );
        }
        let camera = Camera::new(pose, POSTER_SIZE);
        let mut sample = rig::Disc {
            radius: margin,
            ..link.start
        };
        let delta = points
            .filter_map(|center| {
                sample.center = center;
                inward(camera, sample, margin)
            })
            .max_by(|x, y| x.length_squared().total_cmp(&y.length_squared()))?;
        return shift(pose, locks, &anchors, delta);
    }
    let (p, ra) = disc(pose, (a, None));
    let (q, rb) = disc(pose, (b, None));
    let Some(&blocker) = hit.seats.first() else {
        let rig::Route::Beam {
            rim: rig::Rim::Sockets([from, to]),
            ..
        } = route
        else {
            return None;
        };
        let gap = from * ra + to * rb + margin - p.distance(q);
        return shift(
            pose,
            locks,
            &[(a, -1.), (b, 1.)],
            (q - p).try_normalize()? * gap,
        );
    };
    let (center, radius) = disc(pose, blocker);
    let ink = quality::INK * radius + margin;
    let rig::Route::Beam {
        gauge, branches, ..
    } = route
    else {
        return None;
    };
    let (start, end, u, target) = if let Some(i) = bridge.branch {
        let branch = &branches[i];
        (
            p.lerp(q, branch.at),
            branch.to.center.truncate(),
            branch.at,
            via?,
        )
    } else {
        (p, q, 0., b)
    };
    let axis = (end - start).try_normalize()?;
    let t = ((center - start).dot(axis) / start.distance(end)).clamp(0., 1.);
    let normal = axis.perp();
    let distance = (start - center).dot(normal);
    // Midpoint visibility concerns the full plate. Rail samples protect its ink.
    let clearance = if hit.distance.is_some() {
        ink + gauge * 0.5
    } else {
        radius + margin
    };
    let delta = normal * (clearance.copysign(distance) - distance);
    shift(
        pose,
        locks,
        &[
            (a, (1. - u) * (1. - t)),
            (b, u * (1. - t)),
            (target, t),
            (blocker.0, -1.),
        ],
        delta,
    )
}

fn separate(pose: &mut Pose, locks: &Mounts, hit: &quality::Conflict, margin: f32) -> Option<()> {
    if !hit.parents.is_empty() {
        return None;
    }
    if hit.bridge.is_some() {
        return reroute(pose, locks, hit, margin);
    }
    match *hit.seats.as_slice() {
        [left, right] => {
            let (a, r) = disc(pose, left);
            let (b, s) = disc(pose, right);
            let axis = (b - a).try_normalize()?;
            let gap = quality::INK * (r + s) + margin - a.distance(b);
            shift(pose, locks, &[(left.0, -1.), (right.0, 1.)], axis * gap)
        }
        [(i, None)] => {
            let delta = inward(Camera::new(pose, POSTER_SIZE), pose.satellites[i], margin)?;
            shift(pose, locks, &[(i, 1.)], delta)
        }
        _ => None,
    }
}

// Only a complete, readable solution may replace the input. An impasse or a
// cycle leaves the normal local fitting and rejection path intact.
pub(super) fn fit(
    original: &Pose,
    layout: &Value,
    locks: &Mounts,
    mut record: Option<&mut Attempt>,
) -> Option<Vec<Option<[f32; 3]>>> {
    let result = place(original, layout, locks, record.as_deref_mut());
    if let Some(step) = record.and_then(|r| r.placement.last_mut()) {
        step["action"] = if result.is_some() { "accept" } else { "reset" }.into();
    }
    result
}

fn place(
    original: &Pose,
    layout: &Value,
    locks: &Mounts,
    mut record: Option<&mut Attempt>,
) -> Option<Vec<Option<[f32; 3]>>> {
    let mut pose = original.clone();
    let camera = Camera::new(&pose, POSTER_SIZE);
    let margin = 1. / camera.pixel_radius(Vec2::from(POSTER_SIZE.map(|n| n as f32)));
    // Four passes per plate and link, including rechecks of shared endpoints.
    let limit = 4 * (pose.satellites.len() + pose.links().len());
    for pass in 0..=limit {
        let mut hit = quality::Conflict::default();
        if let Err(request) = quality::readable(&pose, camera) {
            let i = request.path.last()?.index;
            if let Some(r) = &mut record {
                r.placement.push(json!({
                    "path": request.path(), "px": request.pixels,
                    "minimum_px": MIN_INSTANCE_RADIUS_PX
                }));
            }
            if pass == limit || locked(locks, i) {
                return None;
            }
            let radius = pose.satellites[i].radius * (MIN_INSTANCE_RADIUS_PX + 1.) / request.pixels;
            if radius > 1. {
                return None;
            }
            pose.satellites[i].radius = radius;
        } else if let Err(reason) = quality::check_pose(&pose, &mut hit) {
            if let Some(r) = &mut record {
                r.placement
                    .push(json!({"reason":reason, "conflict":hit.describe(layout, &pose)}));
            }
            if pass == limit {
                return None;
            }
            separate(&mut pose, locks, &hit, margin)?;
        } else {
            return (pass > 0).then(|| {
                pose.satellites
                    .iter()
                    .map(|s| Some([s.center.x, s.center.y, s.radius]))
                    .collect()
            });
        }
        if let Some(r) = &mut record {
            r.placement.last_mut().unwrap()["trial"] = super::decisions::projection(&pose, false);
        }
    }
    unreachable!()
}

// A lift along Z and a fold around the plate center stay inside the
// same XY disc, including the inherited velocity of an early reversal.
// The static ink test alone permits coplanar engraving to overlap.
pub(in crate::generate) fn reserve_cast(
    wire: &crate::Formation,
    layout: &Value,
    locks: &Mounts,
    log: &mut Vec<String>,
) -> anyhow::Result<Option<Vec<[f32; 3]>>> {
    let mut pose = wire.initial_pose();
    let original = pose.satellites.clone();
    let targets = crate::Forms::cast_extremes(&pose)?;
    let mut screens = targets.to_vec();
    for target in &targets {
        for &(i, ref local) in &pose.instances {
            if !local.instances.is_empty() && pose.satellites[i] != target.satellites[i] {
                let mut view = pose.clone();
                view.satellites[i] = target.satellites[i];
                screens.push(view);
            }
        }
        let mut side = target.clone();
        side.yaw = quality::SIDE_YAW;
        for m in super::demands(&side, None) {
            let i = m.path.last().unwrap().index;
            let needed = target.satellites[i].radius * (MIN_INSTANCE_RADIUS_PX + 2.) / m.pixels;
            if !locked(locks, i) && needed > pose.satellites[i].radius && needed <= 1. {
                log.push(format!("cast {}: grow carrier to {needed}", m.reason()));
                pose.satellites[i].radius = needed;
            }
        }
    }
    let moving: Vec<_> = pose
        .satellites
        .iter()
        .enumerate()
        .map(|(i, s)| targets.iter().any(|p| p.satellites[i] != *s))
        .collect();
    let margin = 1.
        / Camera::new(&pose, POSTER_SIZE).pixel_radius(Vec2::from(POSTER_SIZE.map(|n| n as f32)));
    let ids = wire.children();

    let mut accepted = None;
    let limit = 12 * (ids.len() + pose.links().len());
    for _ in 0..limit {
        let mut clear = true;
        for i in 0..ids.len() {
            for j in 0..i {
                if !moving[i] && !moving[j] {
                    continue;
                }
                let (a, r) = disc(&pose, (i, None));
                let (b, s) = disc(&pose, (j, None));
                let gap = r + s - a.distance(b);
                if gap <= 0. {
                    continue;
                }
                let pair = format!("{}/{}", ids[i].id, ids[j].id);
                let delta = (b - a).normalize_or(Vec2::X) * (gap + margin);
                anyhow::ensure!(
                    shift(&mut pose, locks, &[(i, -1.), (j, 1.)], delta).is_some(),
                    "cast {pair}: locked sweep overlap {gap}"
                );
                log.push(format!(
                    "cast {pair}: separate swept plates by {}",
                    gap + margin
                ));
                clear = false;
            }
        }
        if !clear {
            continue;
        }
        let mut hit = quality::Conflict::default();
        if let Err(reason) = quality::check_pose(&pose, &mut hit) {
            log.push(format!("cast {reason}: {}", hit.describe(layout, &pose)));
            if separate(&mut pose, locks, &hit, margin).is_none() {
                break;
            }
            continue;
        }
        if quality::readable(&pose, Camera::new(&pose, POSTER_SIZE)).is_ok() {
            accepted = Some((log.len(), pose.satellites.clone()));
        }
        // The projected beam can disappear behind another plate even when
        // both sockets are clear. Feed its actual blocker back to the same
        // placement solver. A trial never replaces the last usable layout.
        let mut moved = false;
        'views: for target in std::iter::once(&pose).chain(&screens) {
            let mut view = target.clone();
            for (disc, rest) in view.satellites.iter_mut().zip(&pose.satellites) {
                disc.center.z =
                    rest.center.z + (disc.center.z - rest.center.z) * rest.radius / disc.radius;
                disc.radius = rest.radius;
                disc.center.x = rest.center.x;
                disc.center.y = rest.center.y;
            }
            for yaw in [pose.yaw, 0., quality::SIDE_YAW] {
                view.yaw = yaw;
                let mut hit = quality::Conflict::default();
                if let Err(reason) = quality::check_pose(&view, &mut hit) {
                    log.push(format!("cast {reason}: {}", hit.describe(layout, &view)));
                    if clear_view(&mut view, locks, &hit, 4. * margin).is_some() {
                        for (a, b) in pose.satellites.iter_mut().zip(view.satellites) {
                            a.center.x = b.center.x;
                            a.center.y = b.center.y;
                        }
                        moved = true;
                    }
                    break 'views;
                }
            }
        }
        if !moved {
            break;
        }
    }
    let Some((end, seats)) = accepted else {
        log.push("cast: no clearance, keep original for preflight".into());
        return Ok(None);
    };
    log.truncate(end);
    Ok((seats != original).then(|| {
        seats
            .iter()
            .map(|s| [s.center.x, s.center.y, s.radius])
            .collect()
    }))
}

// Projected sockets need a visible gap. When a third plate hides a beam,
// move both ends together to keep its length and the socket directions.
fn clear_view(pose: &mut Pose, locks: &Mounts, hit: &quality::Conflict, step: f32) -> Option<()> {
    let endpoints = hit.bridge.as_ref().and_then(|b| {
        let (_, route) = pose.routes().nth(b.index)?;
        if b.branch.is_some() || !matches!(route, rig::Route::Beam { .. }) {
            return None;
        }
        pose.formation.link_seats().nth(b.index)
    });
    let Some([Some(i), Some(j)]) = endpoints else {
        return separate(pose, locks, hit, step);
    };
    let (a, r) = disc(pose, (i, None));
    let (b, s) = disc(pose, (j, None));
    let axis = (b - a).try_normalize()?;
    if hit.seats.is_empty() || hit.seats.iter().any(|s| s.0 == i || s.0 == j) {
        return shift(
            pose,
            locks,
            &[(i, -1.), (j, 1.)],
            axis * (0.1 * (r + s) + step),
        );
    }
    let (c, r) = disc(pose, hit.seats[0]);
    let normal = axis.perp();
    let dist = normal.dot(a - c);
    let delta = normal * (r - dist.abs()).max(step).copysign(dist);
    shift(pose, locks, &[(i, 0.5), (j, 0.5)], delta)
}
