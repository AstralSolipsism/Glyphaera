use crate::{
    POSTER_SIZE, Pose,
    geometry::{COPLANAR, in_frame},
    mesh,
};
use bevy::math::{Vec2, Vec3};
use rig::{Motif, Relation};

const UNKNOWN: &str = "unscreened relation";

fn edges(pose: &Pose, i: usize) -> Result<Vec<[Vec2; 2]>, &'static str> {
    let Some(Motif::Drawing(d)) = pose.formation.motifs().next() else {
        return Err(UNKNOWN);
    };
    let path = d.paths.get(i).ok_or(UNKNOWN)?;
    if !matches!(path.shape, rig::Shape::Fold(_))
        || d.border
        || !path.behind.is_empty()
        || path.weave.is_some()
        || d.paths
            .iter()
            .any(|p| p.weave.as_ref().is_some_and(|w| w.with == i))
    {
        return Err(UNKNOWN);
    }
    Ok(mesh::edges(path, pose))
}

// Work in the same rotating, unit-radius frame as the actual drawing.
fn local(pose: &Pose, id: &str) -> Result<(Vec2, f32), &'static str> {
    let base = pose.rings[0];
    let seat = pose.satellites[pose.formation.seat_index(id).ok_or(UNKNOWN)?];
    let delta = base.rotation.inverse() * (seat.center - base.center) / base.radius;
    if delta.z.abs() > COPLANAR {
        return Err("off drawing plane");
    }
    let normal = base.rotation.inverse() * (seat.rotation * Vec3::Z);
    if normal.truncate().length() > COPLANAR {
        return Err(UNKNOWN);
    }
    Ok((
        Vec2::from_angle(-base.spin).rotate(delta.truncate()),
        seat.radius / base.radius,
    ))
}

fn rim(pose: &Pose, id: &str) -> Result<rig::Disc, &'static str> {
    let i = pose.formation.ring_index(id).ok_or(UNKNOWN)?;
    let Some(Motif::Drawing(d)) = pose.formation.motifs().nth(i) else {
        return Err(UNKNOWN);
    };
    let [region] = d.regions.as_slice() else {
        return Err(UNKNOWN);
    };
    let circle = &region.outer;
    if d.border
        || !d.paths.is_empty()
        || region.cut.is_some()
        || region.fill != 0.
        || region.reverse
        || !region.seals.is_empty()
        || pose.layout.dot(circle.x.into()) != 0.
        || pose.layout.dot(circle.y.into()) != 0.
    {
        return Err(UNKNOWN);
    }
    let mut disc = pose.rings[i];
    disc.radius *= pose.radius(circle.radius);
    Ok(disc)
}

pub(super) fn check(pose: &Pose, cam: crate::Camera) -> Result<Vec<[usize; 2]>, &'static str> {
    let mut covers = Vec::new();
    for rule in pose.formation.relations() {
        match rule {
            Relation::Cover([front, back]) => {
                let plate = |id: &str| {
                    let i = pose.formation.seat_index(id)?;
                    let child = pose
                        .formation
                        .children()
                        .get(i.checked_sub(pose.formation.chains().count())?)?;
                    (child.face == rig::Face::Plate).then_some(i)
                };
                let a = plate(front).ok_or(UNKNOWN)?;
                let b = plate(back).ok_or(UNKNOWN)?;
                if cam.check_layer(pose.satellites[a], pose.satellites[b])? {
                    covers.push([a.min(b), a.max(b)]);
                }
            }
            Relation::OrthogonalRims([a, b]) => {
                let (a, b) = (rim(pose, a)?, rim(pose, b)?);
                if a.center.distance(b.center) > COPLANAR
                    || (a.rotation * Vec3::Z).dot(b.rotation * Vec3::Z).abs() > COPLANAR
                {
                    return Err("misaligned rims");
                }
                if !in_frame(cam.plate(a), POSTER_SIZE) || !in_frame(cam.plate(b), POSTER_SIZE) {
                    return Err("clipped rim");
                }
                // On the common diameter each trace occupies just ±radius.
                if (a.radius - b.radius).abs() <= COPLANAR {
                    return Err("intersecting rims");
                }
            }
            Relation::OnArc {
                seats,
                path,
                hub,
                radius,
                start,
                sweep,
            } => {
                let arc = edges(pose, *path)?;
                // Two endpoints alone can only establish a chord. A closed
                // loop repeats its first point and needs one more segment.
                let min_segments = if sweep.abs() == 360. { 3 } else { 2 };
                if arc.len() < min_segments
                    || seats.is_empty()
                    || *radius <= 0.
                    || !(0. < sweep.abs() && sweep.abs() <= 360.)
                {
                    return Err(UNKNOWN);
                }
                let hub = Vec2::from(*hub);
                let at = crate::geometry::spiral(hub, *start, *sweep, [*radius; 2]);
                for (i, segment) in arc.iter().enumerate() {
                    for (j, &p) in segment.iter().enumerate() {
                        if p.distance(at((i + j) as f32 / arc.len() as f32)) > COPLANAR {
                            return Err("arc differs from drawing");
                        }
                    }
                }
                for id in seats {
                    let (center, _) = local(pose, id)?;
                    let radial = center - hub;
                    let angle = (radial.to_angle().to_degrees() - start) * sweep.signum();
                    if (radial.length() - radius).abs() > COPLANAR
                        || (angle.rem_euclid(360.) > sweep.abs()
                            && center.distance(at(0.)).min(center.distance(at(1.))) > COPLANAR)
                    {
                        return Err("off arc");
                    }
                }
            }
            Relation::Cell { seat, walls } => {
                let (center, radius) = local(pose, seat)?;
                let mut sides = [[Vec2::ZERO; 2]; 3];
                for (side, &[path, segment]) in sides.iter_mut().zip(walls) {
                    *side = *edges(pose, path)?.get(segment).ok_or(UNKNOWN)?;
                }
                // A shared wall can run either way. Reconstruct the closed
                // triangle first so a broken boundary cannot certify a seat.
                let vertex = |i: usize, j: usize| {
                    sides[i]
                        .into_iter()
                        .find(|p| sides[j].iter().any(|q| q.distance(*p) <= COPLANAR))
                        .ok_or(UNKNOWN)
                };
                let (a, b, c) = (vertex(2, 0)?, vertex(0, 1)?, vertex(1, 2)?);
                let area = (b - a).perp_dot(c - a);
                if area.abs() <= COPLANAR {
                    return Err(UNKNOWN);
                }
                for (p, q) in [(a, b), (b, c), (c, a)] {
                    let inward = (q - p).perp().normalize() * area.signum();
                    if (center - p).dot(inward) + COPLANAR < radius {
                        return Err("outside cell");
                    }
                }
            }
        }
    }
    Ok(covers)
}
