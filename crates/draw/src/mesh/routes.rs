use super::*;
use crate::POSTER_SIZE;
use rig::{Formation, Phase, Rig};
use serde_json::{Value, json};

const VAULT: &[u8] = include_bytes!("../../../rig/routes/vault.json");
const FORK: &[u8] = include_bytes!("../../../rig/routes/fork.json");
const BOW: &[u8] = include_bytes!("../../../rig/routes/bow.json");
const DRIFT: &[u8] = include_bytes!("../../../rig/routes/drift.json");

fn score(source: &[u8]) -> Rig {
    Rig::with_formation(Phase::New, Formation::parse(source).unwrap())
}

#[test]
fn reject_invalid_route_anchors_before_sampling() {
    for (src, path, value) in [
        (BOW, "/arc/via", json!("missing")),
        (BOW, "/arc/via", json!("left")),
        (
            FORK,
            "/beam",
            json!({"rim":true,"branches":[{"at":0.38,"to":"c"}]}),
        ),
        (FORK, "/beam/branches/0/to", json!("missing")),
        (FORK, "/beam/branches/0/at", json!(1.1)),
        (VAULT, "/beam", json!({"rim":[0,1]})),
        (VAULT, "/beam", json!({"rim":[0.5,1.1]})),
        (
            FORK,
            "/beam",
            json!({"rim":[0.5,1],"branches":[{"at":0.38,"to":"c"}]}),
        ),
        (VAULT, "/beam/gauge", json!(-0.1)),
    ] {
        let mut data: Value = serde_json::from_slice(src).unwrap();
        *data["links"][0]["route"].pointer_mut(path).unwrap() = value;
        assert!(Formation::parse(&serde_json::to_vec(&data).unwrap()).is_err());
    }
}

fn motion(name: &str) -> Rig {
    let (_, config) = crate::motions()
        .unwrap()
        .into_iter()
        .find(|(id, _)| *id == name)
        .unwrap();
    score(&serde_json::to_vec(&config).unwrap())
}

// Recover the actual projected endpoints from the two triangles of a stroke.
fn ends(v: &[Vertex]) -> [Vec4; 2] {
    let p = |i: usize| Vec4::from_array(v[i].clip);
    [(p(0) + p(5)) * 0.5, (p(1) + p(2)) * 0.5]
}

#[test]
fn moving_plates_occlude_two_independent_triangles() {
    check_vault(score(VAULT));
    check_vault(motion("g7"));
}

fn check_vault(mut rig: Rig) {
    let mut batch = fixture_batch();
    let initial = rig.pose(0.);
    rig.select(Phase::Quarter, 0.);
    let flat = rig.pose(1.75);
    rig.select(Phase::Gibbous, 1.75);
    assert_eq!(rig.pose(1.75).satellites, flat.satellites);
    let final_pose = rig.pose(6.);
    assert!(flat.satellites[4].center.x > initial.satellites[4].center.x);
    assert!(final_pose.satellites[3].center.x < initial.satellites[3].center.x);
    let open = rig.pose(3.7);
    rig.select(Phase::Full, 3.7);
    assert_eq!(open.satellites, rig.pose(3.7).satellites);
    for mut pose in [initial.clone(), flat, rig.pose(4.2), open, final_pose] {
        let seats = &pose.satellites;
        assert_eq!(seats.len(), 6);
        for (seat, old) in seats[..3].iter().zip(&initial.satellites) {
            assert_eq!(seat.center.truncate(), old.center.truncate());
        }
        for yaw in [0., 38_f32.to_radians()] {
            pose.yaw = yaw;
            let camera = Camera::new(&pose, POSTER_SIZE);
            let vertices = batch.build(&pose, POSTER_SIZE);
            let quads = |kind| {
                vertices
                    .iter()
                    .enumerate()
                    .filter_map(|(i, v)| (v.params[0] == kind).then_some(i))
                    .step_by(6)
                    .collect::<Vec<_>>()
            };
            let beams = quads(BEAM);
            let plates = quads(PLATE);
            assert_eq!((beams.len(), plates.len()), (6, 6));
            assert!(beams[2] < plates[0] && beams[5] < plates[3]);
            assert!(beams[2] < beams[3] && plates[2] < plates[3]);
            for (index, (i, j)) in
                beams
                    .into_iter()
                    .zip([(0, 1), (0, 2), (2, 1), (3, 4), (3, 5), (4, 5)])
            {
                let [a, b] = ends(&vertices[index..]);
                assert!(a.abs_diff_eq(camera.clip(seats[i].center), 1e-5));
                assert!(b.abs_diff_eq(camera.clip(seats[j].center), 1e-5));
            }
        }
    }
}

fn strokes(batch: &mut Batch, pose: &Pose, width: f32) -> Vec<[Vec4; 2]> {
    batch
        .build(pose, POSTER_SIZE)
        .as_chunks::<6>()
        .0
        .iter()
        .filter(|v| v[0].params == [0., width, 0., 0.])
        .map(|v| ends(v))
        .collect()
}

#[test]
fn fork_tracks_both_ends_without_an_extra_seat() {
    let mut batch = fixture_batch();
    for (phase, moved) in [(Phase::Quarter, 0), (Phase::Gibbous, 1)] {
        for mut rig in [score(FORK), motion("fork")] {
            let initial = rig.pose(0.);
            rig.select(phase, 0.);
            for pose in [rig.pose(1.6), rig.pose(2.95), rig.pose(4.)] {
                let seats = &pose.satellites;
                assert_eq!(seats.len(), 3);
                assert_ne!(seats[moved], initial.satellites[moved]);
                let camera = Camera::new(&pose, POSTER_SIZE);
                let lines = strokes(&mut batch, &pose, 1.5);
                assert_eq!(lines.len(), 2);
                let at = seats[0].center * 0.62 + seats[1].center * 0.38;
                assert!(
                    lines
                        .into_iter()
                        .any(|[tap, tip]| tap.abs_diff_eq(camera.clip(at), 1e-5)
                            && tip.abs_diff_eq(camera.clip(seats[2].center), 1e-5))
                );
            }
        }
    }
}

#[test]
fn band_and_spine_share_both_tips_through_a_redirect() {
    let mut batch = fixture_batch();
    let mut rig = motion("g8");
    rig.select(Phase::Gibbous, 0.);
    for t in [0., 1.5, 2.92, 3.3, 4.5, 6.] {
        if t == 2.92 {
            rig.select(Phase::Quarter, t);
        }
        let mut pose = rig.pose(t);
        for yaw in [0., 38_f32.to_radians()] {
            pose.yaw = yaw;
            let band = strokes(&mut batch, &pose, 3.5);
            let spine = strokes(&mut batch, &pose, 1.2);
            for tip in [spine[0][0], spine.last().unwrap()[1]] {
                assert_eq!(
                    band.iter()
                        .flatten()
                        .filter(|p| p.abs_diff_eq(tip, 1e-5))
                        .count(),
                    2
                );
            }
        }
    }
}

#[test]
fn shared_arc_passes_through_the_moving_seat() {
    let mut batch = fixture_batch();
    let mut rig = score(BOW);
    rig.select(Phase::Quarter, 0.);
    for t in [0., 1.75, 4.] {
        let mut pose = rig.pose(t);
        pose.yaw = 0.;
        let camera = Camera::new(&pose, POSTER_SIZE);
        let spans = strokes(&mut batch, &pose, 4.5);
        let hits = |d: Disc| {
            spans
                .iter()
                .flatten()
                .any(|p| p.distance(camera.clip(d.center)) < 0.001)
        };
        assert!(pose.satellites[..3].iter().copied().all(hits));
        for pair in spans.windows(2) {
            assert!(pair[0][1].distance(pair[1][0]) < 0.002);
            let dir = |line: [Vec4; 2]| (line[1] - line[0]).normalize();
            assert!(dir(pair[0]).dot(dir(pair[1])) > 0.99);
        }
    }
}

#[test]
fn shared_hub_moves_without_closing_the_chain() {
    let mut rig = score(include_bytes!("../../../rig/routes/hinge.json"));
    let start = rig.pose(0.);
    rig.select(Phase::Quarter, 0.);
    let end = rig.pose(4.);
    let delta = end.satellites[0].center - start.satellites[0].center;
    assert!(delta.abs_diff_eq(Vec3::new(0.145, 0.089, 0.), 1e-5));
    assert_eq!(start.satellites[1..], end.satellites[1..]);
    let mut rods = end.links();
    assert_eq!(rods.len(), 3);
    for i in [1, 2] {
        let link = rods.next().unwrap();
        assert_eq!(
            (link.start, link.end),
            (end.satellites[0], end.satellites[i])
        );
    }
    assert_eq!(rods.next().unwrap().start, end.satellites[7]);
}

#[test]
fn small_plate_quads_cover_the_outer_stroke() {
    let mut pose = score(DRIFT).pose(0.);
    let mut batch = fixture_batch();
    for yaw in [0., 38_f32.to_radians()] {
        pose.yaw = yaw;
        let camera = Camera::new(&pose, POSTER_SIZE);
        let size = Vec2::from_array(POSTER_SIZE.map(|n| n as f32));
        let plates = batch
            .build(&pose, POSTER_SIZE)
            .iter()
            .filter(|v| v.params[0] == PLATE)
            .step_by(6);
        for (i, filled, gap) in [(3, 1., 0.), (8, 0., 75.), (15, 0., 0.)] {
            let d = pose.satellites[i];
            let v = plates.clone().nth(i).unwrap();
            assert_eq!(v.params[2], filled);
            assert!((2. * v.params[3].to_degrees() - gap).abs() < 1e-5);
            let pixel = |p: Vec3| {
                let c = camera.clip(p);
                c.xy() / c.w * size * 0.5
            };
            for axis in [Vec2::X, Vec2::Y] {
                let at = |r| pixel(d.point(axis * d.radius * r));
                // 1.8 px stroke plus the half-pixel antialiasing fringe.
                assert!(at(v.uv[0].abs()).distance(at(1.)) >= 1.4);
            }
        }
    }
}

#[test]
fn solid_beam_covers_both_branch_roots() {
    let pose = score(include_bytes!("../../../rig/routes/bough.json")).pose(0.);
    let (link, route) = pose.routes().nth(1).unwrap();
    let [_, layer, _] = layers_at(&pose, None, 1, |pen| pen.route(link, route, true));
    let backing = layer.iter().position(|v| v.params[0] == BEAM).unwrap();
    assert_eq!(backing, 2 * 6);
    assert!(layer[..backing].iter().all(|v| v.params[0] == 0.));
}

#[test]
fn open_ring_rejects_empty_or_full_gaps() {
    let mut data: Value = serde_json::from_slice(DRIFT).unwrap();
    for gap in [0, 360] {
        data["children"][8]["face"]["open"]["gap_deg"] = json!(gap);
        assert!(Formation::parse(&serde_json::to_vec(&data).unwrap()).is_err());
    }
}

#[test]
fn wire_routes_emit_only_geometry() {
    let mut batch = fixture_batch();
    for source in [
        include_bytes!("../../../rig/routes/crossing.json").as_slice(),
        include_bytes!("../../../rig/routes/junction.json"),
    ] {
        let mut rig = score(source);
        rig.select(Phase::Quarter, 0.);
        let vertices = batch.build(&rig.pose(1.6), POSTER_SIZE);
        assert!(vertices.iter().any(|v| v.params[0] == BEAM));
        assert!(
            vertices
                .iter()
                .all(|v| matches!(v.params[0], 0. | BEAM | PLATE | drawing::REGION))
        );
    }
}

#[test]
fn nearly_coincident_seats_do_not_add_a_full_turn() {
    let mut pose = score(BOW).pose(0.);
    pose.rings[0].center.z = -0.05;
    // The first chord is subpixel. The intended arc stays on or above z=0.
    let [behind, _, front] = layers_at(&pose, None, 0, |pen| {
        pen.arc(Vec3::ZERO, Vec3::new(1., 0., 3.) * 1e-9, Vec3::ONE, 1., 1.);
    });
    assert!(behind.is_empty() && !front.is_empty());
}

#[test]
fn spatial_scores_keep_their_mounts_across_reversals_and_redirects() {
    fn same_mounts(before: &Pose, after: &Pose) {
        assert_eq!(before.rings, after.rings);
        assert_eq!(before.satellites, after.satellites);
        assert!(before.links().eq(after.links()));
        assert_eq!(before.instances.len(), after.instances.len());
        for ((i, a), (j, b)) in before.instances.iter().zip(&after.instances) {
            assert_eq!(i, j);
            same_mounts(a, b);
        }
    }
    for (_, config) in crate::motions().unwrap() {
        let mut rig = score(&serde_json::to_vec(&config).unwrap());
        let formation = rig.pose(0.).formation;
        rig.select(Phase::Gibbous, 0.);
        for (time, target) in [
            (0.46, Phase::New),
            (1.5, Phase::Full),
            (3., Phase::Gibbous),
            (5., Phase::Quarter),
        ] {
            let before = rig.pose(time);
            rig.select(target, time);
            same_mounts(&before, &rig.pose(time));
        }
        rig.select(Phase::Quarter, 5.4);
        assert_eq!(
            rig.pose(8.61),
            Rig::with_formation(Phase::Quarter, formation).pose(8.61)
        );
    }
}

#[test]
fn socket_occlusion_compares_both_depths_after_projection() {
    let mut pose = score(VAULT).pose(0.);
    pose.yaw = 0.;
    pose.tilt = 0.;
    let camera = Camera::new(&pose, POSTER_SIZE);
    let mut plate = pose.satellites[0];
    plate.rotation = bevy::math::Quat::IDENTITY;
    for z in [-0.3, 0.3] {
        plate.center = Vec3::Z * z;
        assert!(camera.covers(plate, 0., plate.center - Vec3::Z * 0.01));
        assert!(!camera.covers(plate, 0., plate.center + Vec3::Z * 0.01));
        let behind = plate.center - Vec3::Z;
        let span = Vec3::X * plate.radius * camera.clip(behind).w / camera.clip(plate.center).w;
        assert!(!camera.covers(plate, 0.5, behind + span * 0.48));
        assert!(camera.covers(plate, 0.5, behind + span * 0.52));
    }
}

#[test]
fn rim_beam_stops_at_the_projected_edges_of_tilted_plates() {
    let mut pose = score(VAULT).pose(0.);
    pose.yaw = 0.14;
    let (mut link, _) = pose.routes().next().unwrap();
    link.start.rotation = bevy::math::Quat::from_rotation_y(0.65);
    let camera = Camera::new(&pose, POSTER_SIZE);
    let sockets = camera
        .beam_span(link.start, link.end, rig::Rim::Sockets([0.78, 1.]))
        .unwrap();
    for ((seat, r), p) in [(link.start, 0.78), (link.end, 1.)]
        .into_iter()
        .zip(sockets)
    {
        let local = seat.rotation.inverse() * (p - seat.center);
        assert!(local.z.abs() < 1e-5 && (local.length() - r * seat.radius).abs() < 1e-5);
    }
    let layers = layers_at(&pose, None, 0, |pen| {
        pen.beam(link, 0.035, rig::Rim::Trim(true))
    });
    let vertices: Vec<_> = layers
        .into_iter()
        .flatten()
        .filter(|v| v.params[0] == BEAM)
        .collect();
    assert_eq!(vertices.len(), 6);
    for (seat, tip) in [link.start, link.end].into_iter().zip(ends(&vertices)) {
        let local = camera.plate(seat).inverse() * tip.xyw();
        assert!((local.truncate().length() / local.z - 1.).abs() < 1e-4);
    }
}

#[test]
fn rib_tracks_both_hinges_while_the_engraving_spins() {
    let mut data: Value = serde_json::from_slice(BOW).unwrap();
    data["links"][0]["route"] = json!({"rib":{
        "from_deg":[-30,30],"to_deg":[225,135],"bow":0.2
    }});
    let pose = score(&serde_json::to_vec(&data).unwrap()).pose(2.75);
    let (mut link, Route::Rib(spec)) = pose.routes().next().unwrap() else {
        panic!("lost rib");
    };
    for tilt in [0., 0.9, -0.3] {
        link.start.rotation = bevy::math::Quat::from_rotation_y(tilt);
        link.end.rotation = bevy::math::Quat::from_rotation_x(-tilt);
        link.end.spin = tilt * 2.;
        let rails = crate::geometry::rib(link, spec);
        let start = rails(0.);
        let end = rails(1.);
        let mid = rails(0.5);
        let span = start[0]
            .midpoint(start[1])
            .distance(end[0].midpoint(end[1]));
        for i in [0, 1] {
            let side = if i == 0 { -1. } else { 1. };
            let a = link.start.point(polar(side * TAU / 12., link.start.radius));
            let b = link
                .end
                .point(polar(TAU * (0.5 - side / 8.), link.end.radius));
            assert!(start[i].abs_diff_eq(a, 1e-6));
            assert!(end[i].abs_diff_eq(b, 1e-6));
            let sag = link.start.rotation * Vec3::X * (0.2 * span);
            assert!(mid[i].abs_diff_eq(a.midpoint(b) + sag, 1e-6));
        }
    }
    data["links"][0]["route"]["rib"]["to_deg"] = json!([90, 90]);
    assert!(Formation::parse(&serde_json::to_vec(&data).unwrap()).is_err());
}
