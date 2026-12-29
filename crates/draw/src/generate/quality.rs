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
    let pose = score.initial_pose();
    if score.playback() == Playback::Static {
        check(&pose)?;
    } else {
        lunar_views(score, check)?;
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
    check: impl Fn(&crate::Pose) -> Result<(), &'static str>,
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

pub(crate) fn check(pose: &crate::Pose) -> Result<(), &'static str> {
    check_group(pose, Camera::new(pose, POSTER_SIZE), true)
}

fn check_group(pose: &crate::Pose, cam: Camera, root: bool) -> Result<(), &'static str> {
    // A declaration in an unexpanded instance has no evaluated geometry.
    if pose.instances.len()
        != pose
            .formation
            .children()
            .iter()
            .filter(|s| s.instance.is_some())
            .count()
    {
        return Err("unscreened instance");
    }
    for (i, local) in &pose.instances {
        check_group(local, cam.mounted(pose.satellites[*i]), false)?;
    }
    let covers = super::relations::check(pose, cam)?;
    if root {
        screen(pose, cam, &covers)?;
    } else {
        // The root projects insert centers. Still check local route support,
        // required sockets and clipping in the actual mounted frame.
        visit_bridges(pose, cam, |point, _| bridge_point(cam, point).map(|_| ()))?;
    }
    // Coplanar engraving can share a rim unless an explicit layer order
    // forbids it. Nonparallel solid plates may not pierce each other.
    let seats = &pose.satellites[pose.formation.chains().count()..];
    let children = pose.formation.children();
    for (i, child) in children.iter().enumerate() {
        if child.face == rig::Face::Plate
            && children[..i].iter().zip(seats).any(|(other, &disc)| {
                other.face == rig::Face::Plate && crate::geometry::intersect(seats[i], disc, false)
            })
        {
            return Err("intersecting plates");
        }
    }

    Ok(())
}

fn bridge_point(cam: Camera, point: Vec3) -> Result<Vec3, &'static str> {
    let q = cam.clip(point);
    if q.x.abs().max(q.y.abs()) >= q.w {
        return Err("clipped bridge");
    }
    Ok(q.xyw())
}

fn screen(pose: &crate::Pose, cam: Camera, covers: &[[usize; 2]]) -> Result<(), &'static str> {
    let half = Vec2::from(POSTER_SIZE.map(|v| v as f32)) * 0.5;
    for (motif, &ring) in pose.formation.motifs().zip(&pose.rings) {
        if let rig::Motif::Drawing(drawing) = motif {
            let projection = cam.mounted(ring);
            let scale = if drawing.border {
                crate::mesh::BORDER_SCALE
            } else {
                1.
            };
            for path in &drawing.paths {
                for p in crate::mesh::edges(path, pose).into_iter().flatten() {
                    let q = projection.clip((p * scale).extend(0.));
                    if q.x.abs().max(q.y.abs()) >= q.w {
                        return Err("clipped path");
                    }
                }
            }
        }
    }
    let mut marks = Vec::new();
    for (i, &disc) in pose.satellites.iter().enumerate() {
        let prior = marks.len();
        let mut mark = |plate: Mat3, reach: f32, seat: Option<usize>| {
            if !crate::geometry::in_frame(plate, POSTER_SIZE) {
                return Err("clipped seat");
            }
            let center = plate.z_axis.truncate() * half / plate.z_axis.z;
            let swept = plate * Mat3::from_scale(Vec2::splat(reach / INK));
            for &(other, p, _, previous) in &marks[..prior] {
                if let (Some(a), Some(b)) = (previous, seat)
                    && covers.contains(&[a, b])
                {
                    continue;
                }
                let axis: Vec2 = center - other;
                if axis == Vec2::ZERO || extent(p, axis * half) + extent(swept, -axis * half) > 0. {
                    return Err("occluded center");
                }
            }
            marks.push((center, swept, plate.inverse(), seat));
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
            mark(cam.plate(disc), INK, Some(i))?;
            for &insert in inserts {
                mark(cam.mounted(disc).plate(insert), INK, None)?;
            }
        } else {
            // The preset rotates through every bearing of the mounted group.
            let reach = inserts
                .map(|d| d.center.truncate().length() + INK * d.radius)
                .fold(INK, f32::max);
            mark(cam.plate(disc), reach, Some(i))?;
        }
    }

    visit_bridges(pose, cam, |point, sockets| {
        let q = bridge_point(cam, point)?;
        for (_, _, m, seat) in &marks {
            if seat.is_some() && sockets.contains(seat) {
                continue;
            }
            let local = *m * q;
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
    mut clear: impl FnMut(Vec3, [Option<usize>; 2]) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    for ((link, route), seats) in pose.routes().zip(pose.formation.link_seats()) {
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
                    clear(point, [None; 2])?;
                }
            }
            Route::Rib(spec) => {
                for point in steps.flat_map(crate::geometry::rib(link, spec)) {
                    clear(point, [None; 2])?;
                }
            }
            Route::Beam {
                rim,
                gauge,
                branches,
            } => {
                if !branches.is_empty() {
                    return Err("unscreened route");
                }
                // Center-to-center beams and physical sockets intentionally
                // enter the attached plates. Rim-trimmed beams stop outside.
                let sockets = if rim == rig::Rim::Trim(true) {
                    [None; 2]
                } else {
                    seats
                };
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
                            if child.face == rig::Face::Plate && cam.covers(plate, a.midpoint(b)) {
                                return Err("occluded socket beam");
                            }
                        }
                    }
                    let side = crate::geometry::beam_side(link.start, link.end, gauge);
                    for t in steps {
                        let p = a.lerp(b, t);
                        clear(p, sockets)?;
                        clear(p + side, sockets)?;
                        clear(p - side, sockets)?;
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

#[cfg(test)]
pub(super) fn cluster(seed: u64, index: u64, playback: Playback) -> (serde_json::Value, Formation) {
    let mut stream = blake3::Hasher::new()
        .update(&seed.to_le_bytes())
        .finalize_xof();
    let mut key = [0; 32];
    stream.set_position(index * 32);
    stream.fill(&mut key);
    let (_, mut layout) = super::compose(&key, playback).unwrap();
    let wire = super::outline::apply(&mut layout, key[6]).unwrap();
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
        let lunar = crate::sample(seed)?;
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
        let (_, score) = cluster(seed, index, Playback::Lunar);
        let projected = |pose: &crate::Pose| screen(pose, Camera::new(pose, POSTER_SIZE), &[]);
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
        assert_eq!(rejection(&layout), Some("occluded center"));
        layout["relations"] = json!([{"cover":["inset","outer"]}]);
        assert_eq!(rejection(&layout), None);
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
        assert_eq!(rejection(&layout), Some("occluded center"));
        layout["playback"] = json!("static");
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
        mount(&mut layout, "a", Vec2::NEG_X * 0.7, 0.2, 0., None);
        mount(&mut layout, "b", Vec2::X * 0.7, 0.2, 0., None);
        layout["links"] = json!([{"from":"a","to":"b","power":"always","route":{"beam":{}}}]);
        assert_eq!(rejection(&layout), None);
        mount(&mut layout, "c", Vec2::ZERO, 0.2, 0., None);
        assert_eq!(rejection(&layout), Some("bridge through center"));
        layout["links"][0]["route"]["beam"]["branches"] = json!([{"at":0.4,"to":"c"}]);
        assert_eq!(rejection(&layout), Some("unscreened route"));
        layout["links"][0]["route"] = json!({"arc":{"via":"c","width":0.02}});
        assert_eq!(rejection(&layout), Some("unscreened route"));
        let mut nested = dial(6);
        nested["playback"] = json!("static");
        mount(&mut nested, "island", Vec2::ZERO, 0.55, 0., Some(layout));
        assert_eq!(rejection(&nested), Some("unscreened route"));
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
        let strand = crate::sample_for(16, Playback::Static)?;
        let mut layout: Value = serde_json::from_slice(&strand.config)?;
        layout["rings"][0]["motif"]["drawing"]["paths"][0]["scale"] = json!(2.);
        let score = Formation::parse(&serde_json::to_vec(&layout)?)?;
        assert_eq!(inspect(&score).err(), Some("clipped path"));
        layout["rings"] = json!([]);
        assert!(Formation::parse(&serde_json::to_vec(&layout)?).is_err());
        Ok(())
    }
}
