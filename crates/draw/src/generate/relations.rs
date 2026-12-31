use crate::{
    POSTER_SIZE, Pose,
    geometry::{COPLANAR, in_frame},
    mesh,
};
use bevy::math::{Vec2, Vec3};
use rig::{Joint, Motif, Relation};

const UNKNOWN: &str = "unscreened relation";

fn edges(pose: &Pose, i: usize) -> Result<Vec<[Vec2; 2]>, &'static str> {
    let Some(Motif::Drawing(d)) = pose.motifs().next() else {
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
    let index = pose.formation.seat_index(id).ok_or(UNKNOWN)?;
    let seat = pose.satellites[index];
    let delta = base.rotation.inverse() * (seat.center - base.center) / base.radius;
    if delta.z.abs() > COPLANAR {
        return Err("off drawing plane");
    }
    // A centered hinge keeps the pin flat. The full radius below still
    // bounds its footprint at every angle, including during a redirect.
    if !pose.hinges.contains(&index) {
        let normal = base.rotation.inverse() * (seat.rotation * Vec3::Z);
        if normal.truncate().length() > COPLANAR {
            return Err(UNKNOWN);
        }
    }
    Ok((
        Vec2::from_angle(-base.spin).rotate(delta.truncate()),
        seat.radius / base.radius,
    ))
}

// The pin stays fixed even when its cell shares all three walls.
pub(crate) fn tangent(pose: &Pose, id: &str) -> Result<Joint, &'static str> {
    let (center, _) = local(pose, id)?;
    let axis = center
        .perp()
        .try_normalize()
        .ok_or("missing radial direction")?;
    Ok(Joint::Tangent { axis })
}

fn arc_position(
    center: Vec2,
    hub: Vec2,
    radius: f32,
    start: f32,
    sweep: f32,
) -> Result<f32, &'static str> {
    let radial = center - hub;
    if (radial.length() - radius).abs() > COPLANAR {
        return Err("off arc");
    }
    let at = crate::geometry::spiral(hub, start, sweep, [radius; 2]);
    let angle = (radial.to_angle().to_degrees() - start) * sweep.signum();
    let distance = angle.rem_euclid(360.);
    if center.distance(at(0.)) <= COPLANAR {
        Ok(0.)
    } else if distance <= sweep.abs() {
        Ok(distance / sweep.abs())
    } else if center.distance(at(1.)) <= COPLANAR {
        Ok(1.)
    } else {
        Err("off arc")
    }
}

pub(crate) fn arc(pose: &Pose, id: &str) -> Result<Joint, &'static str> {
    for rule in pose.formation.relations() {
        if let Relation::OnArc {
            seats,
            hub,
            radius,
            start,
            sweep,
            ..
        } = rule
            && seats.iter().any(|s| s == id)
        {
            let (center, _) = local(pose, id)?;
            let hub = Vec2::from(*hub);
            if *radius <= COPLANAR || *sweep == 0. {
                return Err("off arc");
            }
            return Ok(Joint::Arc {
                hub,
                sweep: *sweep,
                origin: arc_position(center, hub, *radius, *start, *sweep)?,
            });
        }
    }
    Err("requires on_arc")
}

// Moving the shared vertex of two consecutive strokes must also move the
// incircle they carry. A smaller, freely placed seat has no such binding.
pub(crate) fn cell(pose: &Pose, id: &str) -> Result<(Joint, Vec2), &'static str> {
    let [[path, before], [second, vertex], _] = pose
        .formation
        .relations()
        .iter()
        .find_map(|rule| match rule {
            Relation::Cell { seat, walls } if seat == id => Some(*walls),
            _ => None,
        })
        .ok_or("requires a cell")?;
    let outline = edges(pose, path)?;
    let &[a, point] = outline.get(before).ok_or(UNKNOWN)?;
    let &[_, axis] = outline.get(vertex).ok_or(UNKNOWN)?;
    if second != path
        || vertex != before + 1
        || (axis.length() - 1.).abs() > COPLANAR
        || (a + axis).length() > COPLANAR
    {
        return Err("requires two adjacent walls on a diameter");
    }
    let tip = Vec2::new(axis.dot(point), axis.perp_dot(point));
    let (center, radius) = rig::incircle(tip);
    let (pin, r) = local(pose, id)?;
    if tip.y <= 0. || pin.distance(axis.rotate(center)) > COPLANAR || (r - radius).abs() > COPLANAR
    {
        return Err("requires an incircle");
    }
    Ok((
        Joint::Cell {
            path,
            vertex,
            axis,
            tip,
        },
        tip,
    ))
}

fn rim(pose: &Pose, id: &str) -> Result<rig::Disc, &'static str> {
    let i = pose.formation.ring_index(id).ok_or(UNKNOWN)?;
    let Some(Motif::Drawing(d)) = pose.motifs().nth(i) else {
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

pub(super) struct Violation {
    pub index: usize,
    // A shared arc can fail at just one of its pins.
    pin: Option<usize>,
}

impl Violation {
    pub fn seats<'a>(&self, rules: &'a [Relation]) -> &'a [String] {
        match &rules[self.index] {
            Relation::Cell { seat, .. } => std::slice::from_ref(seat),
            Relation::OnArc { seats, .. } => match self.pin {
                Some(i) => std::slice::from_ref(&seats[i]),
                None => seats,
            },
            Relation::Cover(pair) => pair,
            Relation::OrthogonalRims(_) => &[],
        }
    }
}

pub(super) fn check(
    pose: &Pose,
    cam: crate::Camera,
    current: &mut Option<Violation>,
) -> Result<Vec<[usize; 2]>, &'static str> {
    let mut covers = Vec::new();
    for (index, rule) in pose.formation.relations().iter().enumerate() {
        let rule_hit = current.insert(Violation { index, pin: None });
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
                for (i, id) in seats.iter().enumerate() {
                    rule_hit.pin = Some(i);
                    let (center, _) = local(pose, id)?;
                    arc_position(center, hub, *radius, *start, *sweep)?;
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
    *current = None;
    Ok(covers)
}
