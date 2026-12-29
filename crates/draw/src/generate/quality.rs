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

pub(super) fn inspect(score: &Formation) -> Result<Skeleton, &'static str> {
    let nodes = score.children();
    let mut radii = Vec::new();
    let mut spans = Vec::new();
    let mut moment = Vec2::ZERO;
    let mut area = 0.;
    for (i, node) in nodes.iter().enumerate() {
        let center = Vec3::from(node.offset).truncate();
        radii.push(node.scale);
        let weight = node.scale.powi(2);
        moment += center * weight;
        area += weight;
        let mut gap = f32::INFINITY;
        for (j, other) in nodes.iter().enumerate() {
            if i == j {
                continue;
            }
            let d = center.distance(Vec3::from(other.offset).truncate());
            gap = gap.min(d - node.scale - other.scale);
            if j < i {
                spans.push(d);
            }
        }
        if gap > 0.62 {
            return Err("isolated seat");
        }
    }
    radii.sort_by(f32::total_cmp);
    spans.sort_by(f32::total_cmp);
    if area < 0.34 || radii[radii.len() - 2] > nodes[0].scale * 0.9 {
        return Err("weak focal point");
    }
    if moment.length() > area * 0.34 {
        return Err("unbalanced");
    }
    let locals: Vec<_> = score.definitions().collect();
    if locals
        .iter()
        .enumerate()
        .any(|(i, d)| locals[..i].contains(d))
    {
        return Err("repeated dial");
    }

    let skeleton = Skeleton { radii, spans };
    if score.playback() == Playback::Static {
        check(&score.initial_pose())?;
        return Ok(skeleton);
    }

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
    Ok(skeleton)
}

pub(super) const INK: f32 = 0.68;

pub(crate) fn check(pose: &crate::Pose) -> Result<(), &'static str> {
    let cam = Camera::new(pose, POSTER_SIZE);
    let half = Vec2::from(POSTER_SIZE.map(|v| v as f32)) * 0.5;
    let first = pose.formation.chains().count();
    let children = pose.formation.children();
    let seats = &pose.satellites[first..];
    for (i, child) in children.iter().enumerate() {
        let Some(a) = child.face.bore() else { continue };
        for (other, &seat) in children[..i].iter().zip(seats) {
            if let Some(b) = other.face.bore()
                && (a > 0. || b > 0.)
                && crate::geometry::intersect(seats[i], seat, [a, b])
            {
                return Err("intersecting annulus");
            }
        }
    }
    let mut marks = Vec::new();
    for (i, &disc) in pose.satellites.iter().enumerate() {
        let prior = marks.len();
        let mut mark = |plate: Mat3, reach: f32| {
            // A screen half-plane pulled back onto a unit disc reaches its
            // maximum at the length of the two radial coefficients.
            for axis in 0..2 {
                for sign in [-1., 1.] {
                    let edge = plate.row(axis) * sign - plate.row(2) * (1. - 2. / half[axis]);
                    if edge.truncate().length() + edge.z >= 0. {
                        return Err("clipped seat");
                    }
                }
            }
            // A bore has an outline to frame but no opaque center to reserve.
            if reach == 0. {
                return Ok(());
            }
            let center = plate.z_axis.truncate() * half / plate.z_axis.z;
            let swept = plate * Mat3::from_scale(Vec2::splat(reach / INK));
            for &(other, p, _) in &marks[..prior] {
                let axis: Vec2 = center - other;
                if axis == Vec2::ZERO || extent(p, axis * half) + extent(swept, -axis * half) > 0. {
                    return Err("occluded center");
                }
            }
            marks.push((center, swept, plate.inverse()));
            Ok(())
        };
        let inserts = pose
            .instances
            .iter()
            .filter(|(index, _)| *index == i)
            .flat_map(|(_, local)| &local.satellites);
        if pose.formation.playback() == Playback::Static {
            // Compare against other groups only. A stationary insert protects
            // its actual position, including against bridges across its rim.
            let hollow =
                i >= first && matches!(children[i - first].face, rig::Face::Annulus { .. });
            mark(cam.plate(disc), if hollow { 0. } else { INK })?;
            for &insert in inserts {
                mark(cam.mounted(disc).plate(insert), INK)?;
            }
        } else {
            // The preset rotates through every bearing of the mounted group.
            let reach = inserts
                .map(|d| d.center.truncate().length() + INK * d.radius)
                .fold(INK, f32::max);
            mark(cam.plate(disc), reach)?;
        }
    }

    visit_bridges(pose, cam, |point| {
        let q = cam.clip(point);
        if q.x.abs().max(q.y.abs()) >= q.w {
            return Err("clipped bridge");
        }
        for (_, _, m) in &marks {
            let local = *m * Vec3::new(q.x, q.y, q.w);
            if local.truncate().length_squared() < (local.z * INK).powi(2) {
                return Err("bridge through center");
            }
        }
        Ok(())
    })
}

pub(super) fn visit_bridges(
    pose: &crate::Pose,
    cam: Camera,
    mut clear: impl FnMut(Vec3) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    for (link, route) in pose.routes() {
        let required = matches!(
            route,
            Route::Beam {
                rim: rig::Rim::Sockets(_),
                ..
            }
        );
        if link.weight == 0. {
            if required {
                return Err("missing socket beam");
            }
            continue;
        }
        let steps = crate::geometry::rail_steps();
        match route {
            Route::Tangent => {
                let bridge = Bridge::arc(link.start, link.end, link.bend);
                for point in steps.flat_map(|t| bridge.rails(t)) {
                    clear(point)?;
                }
            }
            Route::Rib(spec) => {
                for point in steps.flat_map(crate::geometry::rib(link, spec)) {
                    clear(point)?;
                }
            }
            Route::Beam { rim, gauge, .. } => {
                if let Some([a, b]) = cam.beam_span(link.start, link.end, rim) {
                    if required {
                        let screen = |p| {
                            let v = cam.clip(p);
                            v.xy() / v.w
                        };
                        let axis = screen(link.end.center) - screen(link.start.center);
                        if (screen(b) - screen(a)).dot(axis) <= 0. {
                            return Err("reversed socket beam");
                        }
                        let seats = &pose.satellites[pose.formation.chains().count()..];
                        for (child, &plate) in pose.formation.children().iter().zip(seats) {
                            if let Some(bore) = child.face.bore()
                                && cam.covers(plate, bore, a.midpoint(b))
                            {
                                return Err("occluded socket beam");
                            }
                        }
                    }
                    let side = crate::geometry::beam_side(link.start, link.end, gauge);
                    for t in steps {
                        let p = a.lerp(b, t);
                        clear(p)?;
                        clear(p + side)?;
                        clear(p - side)?;
                    }
                } else if required {
                    return Err("missing socket beam");
                }
            }
            Route::Arc { .. } => return Err("unscreened route"),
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

#[test]
fn static_screening_observes_the_actual_frame() -> anyhow::Result<()> {
    // 91 clips only at another yaw. In 76 only the rotating envelope overlaps.
    for (seed, reason, at_rest) in [
        (91, "clipped seat", Ok(())),
        (76, "occluded center", Err("occluded center")),
    ] {
        let still = crate::sample_for(seed, Playback::Static)?;
        let lunar = crate::sample(seed)?;
        assert!(still.rejected.is_empty());
        assert_eq!(lunar.rejected[0], reason);
        let rejected = lunar.first_rejected.unwrap().initial_pose();
        assert_eq!(rejected.satellites, still.wire.initial_pose().satellites);
        assert_eq!(check(&rejected), at_rest);
    }

    for (seed, reason) in [
        (2, "clipped seat"),
        (8, "occluded center"),
        (30, "bridge through center"),
    ] {
        let sample = crate::sample_for(seed, Playback::Static)?;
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
        let mut stream = blake3::Hasher::new()
            .update(&seed.to_le_bytes())
            .finalize_xof();
        let mut key = [0; 32];
        stream.set_position(index * 32);
        stream.fill(&mut key);
        let (_, mut layout) = super::compose(&key, Playback::Lunar).unwrap();
        let score = super::outline::apply(&mut layout, key[6]).unwrap();
        assert_eq!(inspect(&score).err(), expected, "{seed}");
        if matches!(expected, Some("clipped seat" | "bridge through center")) {
            for id in Phase::ALL {
                let pose = Rig::with_formation(id, score.clone()).pose(crate::still_time(id));
                assert_eq!(check(&pose), Ok(()), "{seed} {id:?}");
            }
        }
    }
}
