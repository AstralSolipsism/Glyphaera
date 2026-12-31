use crate::{Bridge, Camera, Formation, POSTER_SIZE, Phase, Playback};
use bevy::math::{Mat3, Vec2, Vec3, Vec4Swizzles};
use rig::{Rig, Route};

/// Compare only the large-scale structure. Sorting removes node labels,
/// reflection and rotation. Links and decoration may differ on similar frames.
#[derive(Debug)]
pub struct Skeleton {
    radii: Vec<f32>,
    spans: Vec<f32>,
}

impl Skeleton {
    pub fn near(&self, other: &Self) -> bool {
        self.radii.len() == other.radii.len()
            && self
                .radii
                .iter()
                .zip(&other.radii)
                .all(|(a, b)| (a - b).abs() < 0.09)
            && self
                .spans
                .iter()
                .zip(&other.spans)
                .map(|(a, b)| (a - b).abs())
                .sum::<f32>()
                < 0.1 * self.spans.len() as f32
    }
}

/// Check the declared spatial requirements and sampled views for this use.
/// Loading an archive alone does not perform candidate selection.
pub fn inspect(score: &Formation) -> Result<Skeleton, &'static str> {
    inspect_with(score, None, |_, _| {})
}

pub(super) fn inspect_with(
    score: &Formation,
    spatial: Option<super::Spatial>,
    mut on_conflict: impl FnMut(&Conflict, &crate::Pose),
) -> Result<Skeleton, &'static str> {
    let mut pose = score.initial_pose();
    if let Some(request) = spatial {
        for yaw in request.angles() {
            pose.yaw = yaw;
            check_with(&pose, &mut on_conflict)?;
            if let Err(missing) = readable(&pose, Camera::new(&pose, POSTER_SIZE)) {
                let mut hit = Conflict::default();
                hit.seats.push((missing.path[0].index, None));
                hit.parents
                    .extend(missing.path[1..].iter().map(|m| m.index));
                on_conflict(&hit, &pose);
                return Err("composition below detail threshold");
            }
        }
    } else if score.playback() == Playback::Static {
        check_with(&pose, on_conflict)?;
    } else {
        lunar_views(score, |p| check_with(p, &mut on_conflict))?;
    }
    // The signature annotates an admitted composition. Use evaluated geometry
    // so parent transforms and depth survive independently of storage order.
    let mut radii = Vec::new();
    let mut spans = Vec::new();
    for (i, seat) in pose.satellites.iter().enumerate() {
        radii.push(seat.radius);
        for other in &pose.satellites[..i] {
            spans.push(seat.center.distance(other.center));
        }
    }
    radii.sort_by(f32::total_cmp);
    spans.sort_by(f32::total_cmp);
    Ok(Skeleton { radii, spans })
}

fn lunar_views(
    score: &Formation,
    mut check: impl FnMut(&crate::Pose) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    for id in Phase::ALL {
        let mut rig = Rig::with_formation(id, score.clone());
        check(&rig.pose(crate::still_time(id)))?;
        // Generated mounts have no orbital speed or planar shifts. During
        // closure the lift and fold travel together to the common flat pose.
        rig.select(
            if id == Phase::New {
                Phase::Full
            } else {
                Phase::New
            },
            0.,
        );
        // Perspective can peak between half and three-quarter closure,
        // where a reversal can also linger (seed 98).
        for step in 0..=8 {
            let t = rig::CLOSE * step as f64 / 8.;
            let mut pose = rig.pose(t);
            for yaw in [-rig::YAW, rig::YAW] {
                pose.yaw = yaw;
                check(&pose)?;
            }
        }
    }
    Ok(())
}

pub(super) const INK: f32 = 0.68;

pub(crate) struct Mount<'a> {
    pub parent: &'a Formation,
    pub index: usize,
    pub toward_camera: Vec2,
}

pub(crate) struct Shortfall<'a> {
    pub pixels: f32,
    // Innermost first, so the nearest adjustable boundary gets first choice.
    pub path: Vec<Mount<'a>>,
}

pub(crate) const SIDE_YAW: f32 = 38_f32.to_radians();

impl Mount<'_> {
    pub(super) fn seat(&self) -> &rig::Child {
        &self.parent.children()[self.index - self.parent.chains().count()]
    }
}

impl Shortfall<'_> {
    pub(super) fn path(&self) -> String {
        self.path
            .iter()
            .rev()
            .map(|m| m.seat().id.as_str())
            .collect::<Vec<_>>()
            .join("/")
    }

    pub(crate) fn reason(&self) -> String {
        let path = self.path();
        format!(
            "{path}: {} px < {} px",
            self.pixels,
            crate::mesh::MIN_INSTANCE_RADIUS_PX
        )
    }
}

// A carrier spins around its own center. In its projected frame the
// farthest point of an insert's orbit gives the smallest parallel disc.
// Compare each insert with its own resting projection on an old asset.
#[derive(Clone, Copy)]
enum View<'a> {
    Fixed,
    Swept(Option<(&'a crate::Pose, Camera)>),
}

pub(crate) fn readable(pose: &crate::Pose, camera: Camera) -> Result<(), Shortfall<'_>> {
    detail(pose, camera, View::Fixed)
}

pub(crate) fn spinning<'a>(
    pose: &'a crate::Pose,
    camera: Camera,
    rest: Option<(&crate::Pose, Camera)>,
) -> Result<(), Shortfall<'a>> {
    detail(pose, camera, View::Swept(rest))
}

fn detail<'a>(pose: &'a crate::Pose, camera: Camera, view: View<'_>) -> Result<(), Shortfall<'a>> {
    let size = Vec2::from(POSTER_SIZE.map(|n| n as f32));
    for (slot, &(index, ref local)) in pose.instances.iter().enumerate() {
        let disc = pose.satellites[index];
        let mut minimum = crate::mesh::MIN_INSTANCE_RADIUS_PX;
        let (mounted, next) = match view {
            View::Fixed => (camera.mounted(disc), view),
            View::Swept(rest) => {
                let reference = rest.map(|(base, cam)| {
                    let projected = cam.swept_mount(base.satellites[index]);
                    minimum = minimum.min(projected.pixel_radius(size));
                    (&base.instances[slot].1, projected)
                });
                (camera.swept_mount(disc), View::Swept(reference))
            }
        };
        let pixels = mounted.pixel_radius(size);
        let result = if pixels >= minimum {
            detail(local, mounted, next)
        } else {
            Err(Shortfall {
                pixels,
                path: Vec::new(),
            })
        };
        if let Err(mut missing) = result {
            missing.path.push(Mount {
                parent: &pose.formation,
                index,
                toward_camera: -camera.w_gradient(),
            });
            return Err(missing);
        }
    }
    Ok(())
}

/// Seats index the group's satellites, including any leading chains.
/// Parents accumulate from leaf to root.
#[derive(Default)]
pub(super) struct Conflict {
    pub parents: Vec<usize>,
    pub seats: Vec<(usize, Option<usize>)>,
    pub bridge: Option<BridgeFailure>,
    pub relation: Option<super::relations::Violation>,
    pub stroke: Option<[usize; 2]>,
    pub distance: Option<f32>,
}

pub(super) struct BridgeFailure {
    reason: &'static str,
    pub index: usize,
    pub branch: Option<usize>,
    blocker: Option<usize>,
}

pub(crate) fn check(pose: &crate::Pose) -> Result<(), &'static str> {
    check_with(pose, |_, _| {})
}

// Carry the actual joint names through the same errors returned to the
// host. Fitting never infers a cause from the human-readable reason.
#[derive(Debug)]
pub(crate) struct Affected(pub Vec<String>);

impl std::fmt::Display for Affected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "motion at {}", self.0.join(", "))
    }
}

pub(crate) fn motion(pose: &crate::Pose) -> anyhow::Result<()> {
    let mut hit = Conflict::default();
    if let Err(reason) = check_pose(pose, &mut hit) {
        let mut seats = Vec::new();
        if let Some(&carrier) = hit.parents.last() {
            seats.push(carrier);
        } else {
            seats.extend(hit.seats.iter().map(|s| s.0));
            if let Some(rule) = hit.relation {
                let ids = rule.seats(pose.formation.relations());
                seats.extend(ids.iter().filter_map(|id| pose.formation.seat_index(id)));
            }
            if let Some(beam) = hit.bridge {
                let (ends, via) = pose.formation.link_anchors().nth(beam.index).unwrap();
                seats.extend(ends.into_iter().chain(via).flatten());
            }
        }
        seats.sort_unstable();
        seats.dedup();
        let first = pose.formation.chains().count();
        let ids = seats
            .into_iter()
            .filter_map(|i| i.checked_sub(first))
            .map(|i| pose.formation.children()[i].id.clone())
            .collect();
        return Err(anyhow::Error::msg(reason).context(Affected(ids)));
    }
    if let Err(missing) = readable(pose, Camera::new(pose, POSTER_SIZE)) {
        let id = missing.path.last().unwrap().seat().id.clone();
        return Err(anyhow::Error::msg(missing.reason()).context(Affected(vec![id])));
    }
    Ok(())
}

pub(super) fn check_with(
    pose: &crate::Pose,
    on_conflict: impl FnOnce(&Conflict, &crate::Pose),
) -> Result<(), &'static str> {
    let mut hit = Conflict::default();
    check_pose(pose, &mut hit).inspect_err(|_| on_conflict(&hit, pose))
}

pub(super) fn check_pose(pose: &crate::Pose, hit: &mut Conflict) -> Result<(), &'static str> {
    check_group(
        pose,
        Camera::new(pose, POSTER_SIZE),
        pose.formation.playback(),
        hit,
    )
}

fn check_group(
    pose: &crate::Pose,
    cam: Camera,
    playback: Playback,
    hit: &mut Conflict,
) -> Result<(), &'static str> {
    let first = pose.formation.chains().count();
    // A declaration in an unexpanded instance has no evaluated geometry.
    if pose.instances.len()
        != pose
            .formation
            .children()
            .iter()
            .filter(|s| s.instance.is_some())
            .count()
    {
        for (i, child) in pose.formation.children().iter().enumerate() {
            if child.instance.is_some() && !pose.instances.iter().any(|(j, _)| *j == first + i) {
                hit.seats.push((first + i, None));
                break;
            }
        }
        return Err("unscreened instance");
    }
    let covers = super::relations::check(pose, cam, &mut hit.relation)?;
    screen(pose, cam, playback, &covers, hit)?;
    // Instances share the root clock, but each owns its links and cover pairs.
    for (i, local) in &pose.instances {
        check_group(local, cam.mounted(pose.satellites[*i]), playback, hit)
            .inspect_err(|_| hit.parents.push(*i))?;
    }
    // Coplanar plates may share engraving. A ring wall still excludes
    // any material in its radial interval, including on the same plane.
    let seats = &pose.satellites[first..];
    let children = pose.formation.children();
    for (i, child) in children.iter().enumerate() {
        let Some(a) = child.face.bore() else { continue };
        for (j, (other, &seat)) in children[..i].iter().zip(seats).enumerate() {
            let Some(b) = other.face.bore() else { continue };
            let ring = a > 0. || b > 0.;
            if (ring || (child.face == rig::Face::Plate && other.face == rig::Face::Plate))
                && crate::geometry::intersect(seats[i], seat, [a, b], ring)
            {
                hit.seats.extend([(first + i, None), (first + j, None)]);
                return Err(if ring {
                    "intersecting annulus"
                } else {
                    "intersecting plates"
                });
            }
        }
    }

    Ok(())
}

fn screen(
    pose: &crate::Pose,
    cam: Camera,
    playback: Playback,
    covers: &[[usize; 2]],
    hit: &mut Conflict,
) -> Result<(), &'static str> {
    let half = Vec2::from(POSTER_SIZE.map(|v| v as f32)) * 0.5;
    for (i, (motif, &ring)) in pose.motifs().zip(&pose.rings).enumerate() {
        if let rig::Motif::Drawing(drawing) = motif {
            let projection = cam.mounted(ring);
            let scale = if drawing.border {
                crate::mesh::BORDER_SCALE
            } else {
                1.
            };
            for (j, path) in drawing.paths.iter().enumerate() {
                for p in crate::mesh::edges(path, pose).into_iter().flatten() {
                    let q = projection.clip((p * scale).extend(0.));
                    if q.x.abs().max(q.y.abs()) >= q.w {
                        hit.stroke = Some([i, j]);
                        return Err("clipped path");
                    }
                }
            }
        }
    }
    // A static annulus must fit in frame but has no solid center to reserve.
    let hollow = |pose: &crate::Pose, i: usize| {
        let first = pose.formation.chains().count();
        i >= first
            && matches!(
                pose.formation.children()[i - first].face,
                rig::Face::Annulus { .. }
            )
    };
    // Covers name direct seats. Bridges connect to physical centers.
    let mut footprints = Vec::new();
    let mut centers = Vec::new();
    for (i, &disc) in pose.satellites.iter().enumerate() {
        // Siblings within an instance are checked in their own frame.
        let prior = footprints.len();
        let mut mark = |plate: Mat3, seat: Option<usize>, inner: Option<usize>| {
            let center = plate.z_axis.truncate() * half / plate.z_axis.z;
            for &(other, p, previous, address) in &footprints[..prior] {
                if let (Some(a), Some(b)) = (previous, seat)
                    && covers.contains(&[a, b])
                {
                    continue;
                }
                let axis: Vec2 = center - other;
                if axis == Vec2::ZERO || extent(p, axis * half) + extent(plate, -axis * half) > 0. {
                    hit.seats.extend([address, (i, inner)]);
                    return Err("occluded center");
                }
            }
            footprints.push((center, plate, seat, (i, inner)));
            Ok(())
        };
        let plate = cam.plate(disc);
        if !crate::geometry::in_frame(plate, POSTER_SIZE) {
            hit.seats.push((i, None));
            return Err("clipped seat");
        }
        if playback != Playback::Static || !hollow(pose, i) {
            mark(plate, Some(i), None)?;
            centers.push((plate.inverse(), Some(i), (i, None)));
        }
        let Some((_, local)) = pose.instances.iter().find(|(index, _)| *index == i) else {
            continue;
        };
        if playback == Playback::Static {
            let mounted = cam.mounted(disc);
            for (j, &insert) in local.satellites.iter().enumerate() {
                if hollow(local, j) {
                    continue;
                }
                let plate = mounted.plate(insert);
                mark(plate, None, Some(j))?;
                // A raised concentric ornament shares the center socket.
                let concentric = insert.center.truncate().length() <= crate::geometry::COPLANAR;
                centers.push((plate.inverse(), concentric.then_some(i), (i, Some(j))));
            }
        } else if let Some(reach) = local
            .satellites
            .iter()
            .map(|d| d.center.truncate().length() + INK * d.radius)
            .reduce(f32::max)
        {
            // The rotating inserts sweep concentric discs. Their union is
            // protected independently even inside the parent's own ink.
            mark(
                plate * Mat3::from_scale(Vec2::splat(reach / INK)),
                None,
                None,
            )?;
        }
    }

    visit_bridges(pose, cam, |point, sockets| {
        let q = cam.clip(point);
        if q.x.abs().max(q.y.abs()) >= q.w {
            return Err("clipped bridge");
        }
        for &(inverse, endpoint, address) in &centers {
            if endpoint.is_some() && sockets.contains(&endpoint) {
                continue;
            }
            let local = inverse * q.xyw();
            if local.truncate().length_squared() < (local.z * INK).powi(2) {
                hit.seats.push(address);
                hit.distance = Some(local.truncate().length() / local.z.abs());
                return Err("bridge through center");
            }
        }
        Ok(())
    })
    .map_err(|bridge| {
        if let Some(i) = bridge.blocker {
            hit.seats.push((i, None));
        }
        let reason = bridge.reason;
        hit.bridge = Some(bridge);
        reason
    })
}

pub(super) fn visit_bridges(
    pose: &crate::Pose,
    cam: Camera,
    mut visit: impl FnMut(Vec3, &[Option<usize>]) -> Result<(), &'static str>,
) -> Result<(), BridgeFailure> {
    for (index, ((link, route), (seats, mut waypoints))) in
        pose.routes().zip(pose.formation.link_anchors()).enumerate()
    {
        let failure = |reason| BridgeFailure {
            reason,
            index,
            branch: None,
            blocker: None,
        };
        let mut clear = |p, sockets: &[Option<usize>]| visit(p, sockets).map_err(failure);
        let required = matches!(
            route,
            Route::Beam {
                rim: rig::Rim::Sockets(_),
                ..
            }
        );
        if link.weight == 0. {
            if required {
                return Err(failure("missing socket beam"));
            }
            continue;
        }
        let steps = crate::geometry::rail_steps();
        match route {
            Route::Tangent => {
                let bridge = Bridge::arc(link.start, link.end, link.bend);
                for point in steps.flat_map(|t| bridge.rails(t)) {
                    clear(point, &[])?;
                }
            }
            Route::Rib(spec) => {
                for point in steps.flat_map(crate::geometry::rib(link, spec)) {
                    clear(point, &[])?;
                }
            }
            Route::Beam {
                rim,
                gauge,
                branches,
            } => {
                // Only the spur's own target is a socket. Its root must
                // clear both end plates, and the trunk must clear the target.
                for (i, (branch, target)) in branches.into_iter().zip(waypoints).enumerate() {
                    let root = link.start.center.lerp(link.end.center, branch.at);
                    for t in crate::geometry::rail_steps() {
                        clear(root.lerp(branch.to.center, t), &[target]).map_err(|err| {
                            BridgeFailure {
                                branch: Some(i),
                                ..err
                            }
                        })?;
                    }
                }
                // Center-to-center beams and physical sockets intentionally
                // enter the attached plates. Rim-trimmed beams stop outside.
                let sockets = if rim == rig::Rim::Trim(true) {
                    [None; 2]
                } else {
                    seats
                };
                if let Some([a, b]) = cam.beam_span(link.start, link.end, rim) {
                    if let rig::Rim::Sockets(radii) = rim {
                        // A physical socket must land on material, not in the bore.
                        let first = pose.formation.chains().count();
                        for (seat, radius) in sockets.into_iter().zip(radii) {
                            if let Some(i) = seat.and_then(|i| i.checked_sub(first))
                                && let Some(inner) = pose.formation.children()[i].face.bore()
                                && radius < inner
                            {
                                return Err(BridgeFailure {
                                    blocker: Some(first + i),
                                    ..failure("socket inside bore")
                                });
                            }
                        }
                        let screen = |p| {
                            let v = cam.clip(p);
                            v.xy() / v.w
                        };
                        let axis = screen(link.end.center) - screen(link.start.center);
                        if (screen(b) - screen(a)).dot(axis) <= 0. {
                            return Err(failure("reversed socket beam"));
                        }
                        let seats = &pose.satellites[first..];
                        for (i, (child, &plate)) in
                            pose.formation.children().iter().zip(seats).enumerate()
                        {
                            if let Some(bore) = child.face.bore()
                                && cam.covers(plate, bore, a.midpoint(b))
                            {
                                return Err(BridgeFailure {
                                    blocker: Some(first + i),
                                    ..failure("occluded socket beam")
                                });
                            }
                        }
                    }
                    let side = crate::geometry::beam_side(link.start, link.end, gauge);
                    for t in steps {
                        let p = a.lerp(b, t);
                        clear(p, &sockets)?;
                        clear(p + side, &sockets)?;
                        clear(p - side, &sockets)?;
                    }
                } else if required {
                    return Err(failure("missing socket beam"));
                }
            }
            Route::Arc { via, .. } => {
                let sockets = [seats[0], waypoints.next().unwrap(), seats[1]];
                for p in crate::geometry::arc_points(link.start.center, via.center, link.end.center)
                {
                    clear(p, &sockets)?;
                }
            }
        }
    }
    Ok(())
}

// Maximum projected coordinate along an axis. At tangency the pulled
// back line (n - x*w) just touches the protected circle of radius INK.
fn extent(plate: Mat3, axis: Vec2) -> f32 {
    let n = plate.transpose() * axis.extend(0.);
    let w = plate.row(2);
    let dot = |a: Vec3, b: Vec3| a.z * b.z - INK * INK * a.truncate().dot(b.truncate());
    let a = dot(w, w);
    let b = dot(n, w);
    (b + (b * b - a * dot(n, n)).max(0.).sqrt()) / a
}

#[cfg(test)]
pub(super) fn cluster(seed: u64, index: u64, playback: Playback) -> (serde_json::Value, Formation) {
    let mut stream = blake3::Hasher::new()
        .update(&seed.to_le_bytes())
        .finalize_xof();
    let mut key = [0; 32];
    stream.set_position(index * 32);
    stream.fill(&mut key);
    let (_, mut layout) = super::compose(&key, playback, false, None).unwrap();
    let wire = super::outline::apply(&mut layout, key[6], &[])
        .unwrap()
        .unwrap();
    (layout, wire)
}

#[test]
fn static_screening_observes_the_actual_frame() -> anyhow::Result<()> {
    // 91 clips only at another yaw. In 76 only the rotating envelope overlaps.
    for (seed, reason, at_rest) in [
        (91, "clipped seat", Ok(())),
        (76, "occluded center", Err("occluded center")),
    ] {
        let (_, still) = cluster(seed, 0, Playback::Static);
        let lunar = super::first_candidate(seed, Playback::Lunar)?;
        inspect(&still).unwrap();
        assert_eq!(lunar.rejected[0], reason);
        let rejected = lunar.first_rejected.unwrap().initial_pose();
        assert_eq!(rejected.satellites, still.initial_pose().satellites);
        assert_eq!(check(&rejected), at_rest);
    }

    for (seed, reason) in [
        (2, "clipped seat"),
        (8, "occluded center"),
        (30, "bridge through center"),
    ] {
        let sample = super::first_candidate(seed, Playback::Static)?;
        assert_eq!(sample.rejected[0], reason);
        assert_eq!(
            check(&sample.first_rejected.unwrap().initial_pose()),
            Err(reason)
        );
    }
    Ok(())
}

#[test]
fn inspect_original_candidates_even_when_an_earlier_pick_now_passes() {
    for (seed, index, expected) in [
        (16_u64, 61, Some("clipped seat")),
        (98, 1, Some("clipped seat")),
        (49, 9, Some("clipped seat")),
        (1, 6, Some("bridge through center")),
        (75, 7, Some("occluded center")),
        (15, 42, None),
    ] {
        let (_, score) = cluster(seed, index, Playback::Lunar);
        let projected = |pose: &crate::Pose| {
            screen(
                pose,
                Camera::new(pose, POSTER_SIZE),
                Playback::Lunar,
                &[],
                &mut Conflict::default(),
            )
        };
        assert_eq!(lunar_views(&score, projected).err(), expected, "{seed}");
        // In 98 the plates cross before the clipping view is reached.
        assert_eq!(
            inspect(&score).err(),
            if seed == 98 {
                Some("intersecting plates")
            } else {
                expected
            },
            "{seed}"
        );
        if matches!(expected, Some("clipped seat" | "bridge through center")) {
            for id in Phase::ALL {
                let pose = Rig::with_formation(id, score.clone()).pose(crate::still_time(id));
                assert_eq!(projected(&pose), Ok(()), "{seed} {id:?}");
            }
        }
    }
}

#[cfg(test)]
mod admission {
    use super::super::composition::{circle, dial, line, mount, plane, score};
    use super::*;
    use serde::Deserialize;
    use serde_json::{Value, json};

    fn parse(layout: &Value) -> Formation {
        Formation::deserialize(layout).unwrap()
    }

    fn rejection(layout: &Value) -> Option<&'static str> {
        inspect(&parse(layout)).err()
    }

    fn check_standalone_and_mounted(layout: &Value, expected: Option<&str>) {
        assert_eq!(rejection(layout), expected);
        let mut nested = dial(6);
        nested["playback"] = json!("static");
        // The static parent freezes even a lunar instance.
        let mut local = layout.clone();
        local["playback"] = json!("lunar");
        mount(&mut nested, "island", Vec2::ZERO, 0.65, 0., Some(local));
        assert_eq!(rejection(&nested), expected);
    }

    #[test]
    fn mounted_annulus_keeps_its_outline_but_reserves_no_center() {
        let mut local = dial(6);
        let rim = json!({"annulus":{"inner":0.75}});
        mount(&mut local, "rim", Vec2::X * 1.25, 0.4, 0., None)["face"] = rim.clone();
        let mut layout = dial(6);
        layout["playback"] = json!("static");
        mount(&mut layout, "seat", Vec2::NEG_X * 0.5, 0.4, 0., Some(local))["face"] = rim;
        mount(&mut layout, "pin", Vec2::ZERO, 0.08, 0., None);
        assert_eq!(rejection(&layout), None);
        // Keep the center on screen and push just the outer rim out of frame.
        layout["formations"]["seat"]["children"][0]["offset"][1] = json!(-2.65);
        assert_eq!(rejection(&layout), Some("clipped seat"));
        layout["formations"]["seat"]["children"][0]["offset"][1] = json!(0.);
        layout["formations"]["seat"]["children"][0]["face"] = json!("plate");
        assert_eq!(rejection(&layout), Some("occluded center"));
    }

    #[test]
    fn admission_is_independent_of_seat_order_and_focal_weight() {
        let ends = [Vec2::NEG_X * 0.5, Vec2::X * 0.5];
        let mut v = score(vec![], vec![line(&[ends[0], Vec2::Y * 0.2, ends[1]], 2.)]);
        v["playback"] = json!(Playback::Static);
        mount(&mut v, "left", ends[0], 0.48, -0.24, None);
        mount(&mut v, "right", ends[1], 0.36, 0.24, None)["fold_deg"] = json!(35);
        let before = inspect(&parse(&v)).unwrap();
        v["children"].as_array_mut().unwrap().reverse();
        assert!(before.near(&inspect(&parse(&v)).unwrap()));

        v["children"] = json!([]);
        mount(&mut v, "east", Vec2::X * 0.8, 0.55, 0., None);
        mount(&mut v, "near", Vec2::X * 0.05, 0.23, 0., None);
        assert_eq!(rejection(&v), None);

        v["children"] = json!([]);
        assert_eq!(rejection(&v), None);
        mount(&mut v, "left", ends[0], 0.43, 0., Some(dial(6)));
        assert_eq!(rejection(&v), None);
        mount(&mut v, "right", ends[1], 0.43, 0., Some(dial(6)));
        assert_eq!(rejection(&v), None);
        v["children"][0]["offset"] = json!([-0.95, 0, 0]);
        v["children"][1]["offset"] = json!([0.95, 0, 0]);
        assert_eq!(rejection(&v), None);
    }

    #[test]
    fn moving_a_wall_invalidates_the_same_seat() {
        let mut layout = score(
            vec![],
            vec![
                line(&[Vec2::NEG_X, Vec2::Y, Vec2::X], 3.),
                line(&[Vec2::NEG_X, Vec2::X], 3.),
            ],
        );
        layout["playback"] = json!("static");
        mount(&mut layout, "inside", Vec2::Y * 0.4, 0.4, 0., None);
        layout["relations"] = json!([{"cell":{"seat":"inside","walls":[[0,0],[0,1],[1,0]]}}]);
        assert_eq!(rejection(&layout), None);
        // The same wall rotated into place has roundoff at both ends.
        let wall = &mut layout["rings"][0]["motif"]["drawing"]["paths"][1];
        wall["shape"]["fold"] = json!([[0, 1], [0, -1]]);
        wall["angle_deg"] = json!(90.);
        assert_eq!(rejection(&layout), None);
        layout["rings"][0]["motif"]["drawing"]["paths"][1]["scale"] = json!(0.99);
        assert_eq!(rejection(&layout), Some("unscreened relation"));
        layout["rings"][0]["motif"]["drawing"]["paths"][1]["scale"] = json!(1.);
        layout["rings"][0]["motif"]["drawing"]["paths"][0]["shape"]["fold"][1] =
            json!([-0.42, 0.61]);
        assert_eq!(rejection(&layout), Some("outside cell"));
    }

    #[test]
    fn arc_checks_the_flight_between_two_valid_anchors() -> anyhow::Result<()> {
        let at = crate::geometry::spiral(Vec2::ZERO, 0., 90., [0.8; 2]);
        let points: Vec<_> = (0..=24).map(|i| at(i as f32 / 24.)).collect();
        let mut layout = score(vec![], vec![line(&points, 3.)]);
        layout["playback"] = json!("static");
        mount(&mut layout, "pin", points[0], 0.04, 0., None);
        layout["relations"] = json!([{"on_arc":{"seats":["pin"],"path":0,"hub":[0,0],"radius":0.8,"start":0,"sweep":90}}]);
        let base = Formation::deserialize(&layout)?;
        let mut scene = crate::Scene::from_formation(&base);
        let forms = json!({"initial":"a","seconds":1,"redirect":"target","forms":{
        "a":{"to":["b"]},"b":{"offsets":{"pin":[-0.8,0.8,0,0]}}}});
        let err = scene.set_forms(serde_json::from_value(forms)?).unwrap_err();
        assert!(err.to_string().contains("a -> b"));
        assert_eq!(err.root_cause().to_string(), "off arc");
        // A whole revolution would land on the same pin after crossing the gap.
        let wrap = json!({"initial":"a","seconds":1,"redirect":"target","forms":{
            "a":{"along_arc":{"pin":[4.,0.]}}
        }});
        let err = scene.set_forms(serde_json::from_value(wrap)?).unwrap_err();
        assert_eq!(err.root_cause().to_string(), "off arc");
        assert_eq!(scene.pose(), &base.initial_pose());
        layout["rings"][0]["motif"]["drawing"]["paths"][0]["shape"]["fold"] =
            json!([[0.8, 0.], [0., 0.8]]);
        assert_eq!(rejection(&layout), Some("unscreened relation"));
        let rig = Rig::with_formation(Phase::New, base);
        for p in points {
            let offset = (p - at(0.)).extend(0.).extend(0.);
            assert_eq!(
                check(&rig.pose_with_offsets(rig::STATIC_TIME, &[offset])),
                Ok(())
            );
        }
        Ok(())
    }

    #[test]
    fn orthogonal_empty_circles_intersect_only_at_equal_radius() {
        let mut layout = score(vec![circle(0.5)], vec![]);
        layout["playback"] = json!("static");
        let other = plane(json!({"regions":[circle(0.4)]}), 90., 0.);
        layout["rings"].as_array_mut().unwrap().push(other);
        layout["relations"] = json!([{"orthogonal_rims":["base","meridian"]}]);
        assert_eq!(rejection(&layout), None);
        layout["rings"][1]["fold_deg"] = json!(45.);
        assert_eq!(rejection(&layout), Some("misaligned rims"));
        layout["rings"][1]["fold_deg"] = json!(90.);
        layout["rings"][1]["depth"] = json!(0.2);
        assert_eq!(rejection(&layout), Some("misaligned rims"));
        layout["rings"][1]["depth"] = json!(0.);
        layout["rings"][1]["radius"] = json!(6.);
        assert_eq!(rejection(&layout), Some("clipped rim"));
        layout["rings"][1]["radius"] = json!(1.);
        layout["rings"][1]["motif"]["drawing"]["regions"][0]["outer"]["radius"] = json!(0.5);
        assert_eq!(rejection(&layout), Some("intersecting rims"));
        let region = &mut layout["rings"][1]["motif"]["drawing"]["regions"][0];
        region["outer"]["radius"] = json!(0.4);
        region["seals"] = json!(["hourglass"]);
        assert_eq!(rejection(&layout), Some("unscreened relation"));
        layout["rings"][1]["motif"]["drawing"]["regions"][0]["seals"] = json!([]);
        layout["rings"][1]["motif"]["drawing"]["regions"][0]["fill"] = json!(0.25);
        assert_eq!(rejection(&layout), Some("unscreened relation"));
        let drawing = &mut layout["rings"][1]["motif"]["drawing"];
        drawing["wireframe"] = json!(false);
        drawing["regions"][0]["fill"] = json!(0.);
        drawing["regions"][0]["reverse"] = json!(true);
        assert_eq!(rejection(&layout), Some("unscreened relation"));
    }

    #[test]
    fn declared_cover_is_local_and_still_requires_separate_plates() {
        let mut layout = dial(6);
        layout["playback"] = json!("static");
        mount(&mut layout, "outer", Vec2::ZERO, 0.55, 0., None);
        mount(&mut layout, "inset", Vec2::ZERO, 0.18, 0.1, None);
        check_standalone_and_mounted(&layout, Some("occluded center"));
        layout["relations"] = json!([{"cover":["inset","outer"]}]);
        check_standalone_and_mounted(&layout, None);
        layout["children"].as_array_mut().unwrap().reverse();
        assert_eq!(rejection(&layout), None);
        layout["children"][0]["offset"][2] = json!(-0.1);
        assert_eq!(rejection(&layout), Some("reversed plate order"));
        layout["children"][0]["fold_deg"] = json!(60);
        assert_eq!(rejection(&layout), Some("intersecting plates"));
        layout["children"][0]["fold_deg"] = json!(0);
        layout["children"][0]["offset"][2] = json!(0.1);
        mount(&mut layout, "third", Vec2::X * 0.3, 0.1, 0.2, None);
        assert_eq!(rejection(&layout), Some("occluded center"));
    }

    #[test]
    fn separated_plates_cannot_waive_a_swept_insert_collision() {
        let mut local = dial(6);
        mount(&mut local, "tip", Vec2::Y * 1.2, 0.5, 0., None);
        let mut layout = dial(6);
        mount(&mut layout, "a", Vec2::NEG_X * 0.43, 0.4, 0., Some(local))["speed"] = json!(1.);
        mount(&mut layout, "b", Vec2::X * 0.43, 0.4, 0., None);
        layout["relations"] = json!([{"cover":["a","b"]}]);
        let pose = parse(&layout).initial_pose();
        let cam = Camera::new(&pose, POSTER_SIZE);
        assert_eq!(
            cam.check_layer(pose.satellites[0], pose.satellites[1]),
            Ok(false)
        );
        assert_eq!(rejection(&layout), Some("occluded center"));
        layout["playback"] = json!("static");
        check_standalone_and_mounted(&layout, None);
    }

    #[test]
    fn cover_does_not_exempt_an_insert_inside_the_parent_ink() {
        let mut local = dial(6);
        mount(&mut local, "tip", Vec2::X * 0.5, 0.2, 0., None);
        let mut layout = dial(6);
        let a = mount(&mut layout, "a", Vec2::NEG_X * 0.45, 0.4, 0., Some(local));
        a["speed"] = json!(std::f64::consts::TAU / rig::STATIC_TIME);
        a["unfold"] = [[0.35, 0., 0.]; 4].into();
        let b = mount(&mut layout, "b", Vec2::X * 0.45, 0.4, 0.2, None);
        b["unfold"] = [[-0.35, 0., 0.]; 4].into();
        layout["relations"] = json!([{"cover":["b","a"]}]);
        assert_eq!(rejection(&layout), Some("occluded center"));
        layout["children"].as_array_mut().unwrap().reverse();
        assert_eq!(rejection(&layout), Some("occluded center"));
        layout["formations"]["a"]["children"] = json!([]);
        assert_eq!(rejection(&layout), None);
    }

    #[test]
    fn a_collapsed_instance_is_not_screened() {
        let mut layout = dial(6);
        layout["playback"] = json!("static");
        layout["formations"]["insert"] = dial(6);
        // Each reference costs one plane, even when the definition is shared.
        for i in 0..49 {
            let grid = Vec2::new((i % 7) as f32 - 3., (i / 7) as f32 - 3.);
            let seat = mount(&mut layout, &i.to_string(), grid * 0.3, 0.13, 0., None);
            seat["instance"] = json!({"formation":"insert"});
        }
        assert_eq!(rejection(&layout), Some("unscreened instance"));
        layout["children"].as_array_mut().unwrap().pop();
        assert_eq!(rejection(&layout), None);
    }

    #[test]
    fn center_connections_only_exempt_their_own_two_anchors() {
        let mut layout = dial(6);
        layout["playback"] = json!("static");
        // As in static 42, candidate 2, the endpoint contains a raised central ornament.
        let mut end = dial(6);
        mount(&mut end, "core", Vec2::ZERO, 0.22, 0.06, None);
        mount(&mut layout, "a", Vec2::NEG_X * 0.7, 0.2, 0., Some(end));
        mount(&mut layout, "b", Vec2::X * 0.7, 0.2, 0., None);
        layout["links"] = json!([{"from":"a","to":"b","power":"always","route":{"beam":{}}}]);
        check_standalone_and_mounted(&layout, None);
        layout["formations"]["a"]["children"][0]["offset"][0] = json!(0.65);
        check_standalone_and_mounted(&layout, Some("bridge through center"));
        layout["formations"]["a"]["children"][0]["offset"][0] = json!(0.);
        mount(&mut layout, "c", Vec2::ZERO, 0.2, 0., None);
        check_standalone_and_mounted(&layout, Some("bridge through center"));
        layout["links"][0]["route"]["beam"]["branches"] = json!([{"at":0.4,"to":"c"}]);
        check_standalone_and_mounted(&layout, Some("bridge through center"));
        layout["children"][2]["offset"][1] = json!(0.7);
        check_standalone_and_mounted(&layout, None);
        mount(&mut layout, "block", Vec2::new(-0.07, 0.35), 0.1, 0., None);
        check_standalone_and_mounted(&layout, Some("bridge through center"));
        layout["links"][0]["route"] = json!({"arc":{"via":"c","width":3}});
        check_standalone_and_mounted(&layout, None);
        layout["children"][3]["offset"] = json!([0.495, 0.495, 0.]);
        check_standalone_and_mounted(&layout, Some("bridge through center"));
    }

    #[test]
    fn folded_solid_rims_can_pierce_without_hiding_either_center() {
        let mut layout = dial(6);
        layout["playback"] = json!("static");
        mount(&mut layout, "a", Vec2::NEG_X * 0.4, 0.45, 0., None);
        let right = mount(&mut layout, "b", Vec2::X * 0.4, 0.45, 0., None);
        right["fold_deg"] = json!(45);
        assert_eq!(rejection(&layout), Some("intersecting plates"));
        layout["children"][1]["offset"][2] = json!(0.4);
        assert_eq!(rejection(&layout), None);
    }

    #[test]
    fn a_strand_still_has_to_fit_the_frame() -> anyhow::Result<()> {
        let strand = crate::select(16, Playback::Static, Some(0))?.winner;
        let mut layout: Value = serde_json::from_slice(&strand.config)?;
        layout["rings"][0]["motif"]["drawing"]["paths"][0]["scale"] = json!(2.);
        let score = Formation::parse(&serde_json::to_vec(&layout)?)?;
        assert_eq!(inspect(&score).err(), Some("clipped path"));
        layout["rings"] = json!([]);
        assert!(Formation::parse(&serde_json::to_vec(&layout)?).is_err());
        Ok(())
    }
}
