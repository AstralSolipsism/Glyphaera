use super::*;
use crate::POSTER_SIZE;
use rig::{Formation, Phase, Rig};
use serde_json::{Value, json};

const VAULT: &[u8] = include_bytes!("../../../rig/routes/vault.json");
const FORK: &[u8] = include_bytes!("../../../rig/routes/fork.json");
const BOW: &[u8] = include_bytes!("../../../rig/routes/bow.json");

fn score(source: &[u8]) -> Rig {
    Rig::with_formation(Phase::New, Formation::parse(source).unwrap())
}

#[test]
fn reject_invalid_route_anchors_before_sampling() {
    for (src, path, value) in [
        (BOW, "/arc/via", json!("missing")),
        (BOW, "/arc/via", json!("left")),
        (FORK, "/beam/branches/0/to", json!("missing")),
        (FORK, "/beam/branches/0/at", json!(1.1)),
        (VAULT, "/beam/gauge", json!(-0.1)),
    ] {
        let mut data: Value = serde_json::from_slice(src).unwrap();
        *data["links"][0]["route"].pointer_mut(path).unwrap() = value;
        assert!(Formation::parse(&serde_json::to_vec(&data).unwrap()).is_err());
    }
}

// Recover the actual projected endpoints from the two triangles of a stroke.
fn ends(v: &[Vertex]) -> [Vec4; 2] {
    let p = |i: usize| Vec4::from_array(v[i].clip);
    [(p(0) + p(5)) * 0.5, (p(1) + p(2)) * 0.5]
}

#[test]
fn moving_plates_occlude_two_independent_triangles() {
    let mut batch = fixture_batch();
    let mut rig = score(VAULT);
    let initial = rig.pose(0.);
    rig.select(Phase::Quarter, 0.);
    let flat = rig.pose(1.75);
    rig.select(Phase::Gibbous, 1.75);
    assert_eq!(rig.pose(1.75).satellites, flat.satellites);
    let final_pose = rig.pose(6.);
    assert!(flat.satellites[4].center.x > initial.satellites[4].center.x);
    assert!(final_pose.satellites[3].center.x < initial.satellites[3].center.x);
    for mut pose in [initial.clone(), flat, rig.pose(3.), final_pose] {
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
        let mut rig = score(FORK);
        let initial = rig.pose(0.);
        rig.select(phase, 0.);
        let pose = rig.pose(4.);
        let seats = &pose.satellites;
        assert_eq!(seats.len(), 3);
        assert_ne!(seats[moved], initial.satellites[moved]);
        let camera = Camera::new(&pose, POSTER_SIZE);
        let lines = strokes(&mut batch, &pose, 1.5);
        assert_eq!(lines.len(), 2);
        let [tap, tip] = lines[1];
        let at = seats[0].center * 0.62 + seats[1].center * 0.38;
        assert!(tap.abs_diff_eq(camera.clip(at), 1e-5));
        assert!(tip.abs_diff_eq(camera.clip(seats[2].center), 1e-5));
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
    assert_ne!(start.satellites[0], end.satellites[0]);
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
