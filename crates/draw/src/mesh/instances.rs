use super::*;
use crate::{POSTER_SIZE, Pack};
use bevy::math::Quat;
use rig::{Formation, Phase, Rig};
use serde_json::{Value, json};

fn oriel() -> Value {
    serde_json::from_str(include_str!("../../../rig/oriel.json")).unwrap()
}

fn load(config: &Value) -> Result<Pack> {
    fixture_pack(&serde_json::to_vec(config)?)
}

#[test]
fn nested_references_and_art_are_local_even_on_a_collapsed_seat() {
    let mut config = oriel();
    config["children"][0]["instance"]["formation"] = "well".into();
    assert!(load(&config).is_err());
    let mut config = oriel();
    config["formations"]["haven"]["links"][0]["from"] = "sky".into();
    assert!(load(&config).is_err());
    let mut config = oriel();
    config["formations"]["haven"]["children"][0]["scale"] = 0.001.into();
    config["formations"]["haven"]["formations"]["well"]["children"][1]["seal"] = "chart".into();
    assert!(load(&config).is_err());
}

#[test]
fn standalone_score_follows_redirects_in_two_independent_seats() {
    let mut config = oriel();
    let rig = |c: &Value| Rig::with_formation(Phase::New, load(c).unwrap().formation);
    let mut alone = rig(&config["formations"]["haven"]);
    let mut pair = rig(&config);
    config["children"][0]["instance"]["rate"] = 3.into();
    let mut faster = rig(&config);
    for (target, start) in [(Phase::Gibbous, 0.), (Phase::Quarter, 1.6)] {
        for score in [&mut alone, &mut pair, &mut faster] {
            score.select(target, start);
        }
        for t in [start + 0.52, start + 1.6, start + 3.7] {
            let a = pair.pose(t);
            let b = faster.pose(t);
            assert_eq!(a.instances[0].1, alone.pose(t));
            assert_eq!(a.instances[1..], b.instances[1..]);
            assert_eq!(a.satellites, b.satellites);
            let west = &b.instances[0].1;
            assert_eq!(west.layout, a.layout);
            assert_eq!(west.instances[0].1.seconds, (3. * t) as f32);
            assert_eq!(a.instances[1].1.seconds, (t * f64::from(-1.4_f32)) as f32);
            let link = west.links().next().unwrap();
            assert_ne!(
                link.start.center,
                a.instances[0].1.links().next().unwrap().start.center
            );
            assert_eq!(
                (link.start, link.end),
                (west.satellites[2], west.satellites[1])
            );
        }
    }
}

#[test]
fn local_rails_project_through_the_seat_and_share_parent_depth_order() {
    let pose = Rig::with_formation(Phase::New, load(&oriel()).unwrap().formation).pose(2.75);
    let mut batch = fixture_batch();
    let views = batch.views(&pose, POSTER_SIZE);
    let root = views[0];
    let west = views[1];
    let seat = pose.satellites[0];
    let world =
        |p| seat.center + seat.rotation * (Quat::from_rotation_z(seat.spin) * p) * seat.radius;
    let link = west.pose.links().next().unwrap();
    let arc = Bridge::arc(link.start, link.end, link.bend);
    for t in [0., 0.5, 1.] {
        for p in arc.rails(t) {
            assert!(
                west.camera
                    .clip(p)
                    .abs_diff_eq(root.camera.clip(world(p)), 1e-5)
            );
        }
    }
    let local = &batch.planes[west.base];
    let distance = |z| local.plane.dot(root.camera.clip(world(Vec3::Z * z)));
    assert!(distance(-0.1) < 0. && distance(0.).abs() < 1e-5 && distance(0.1) > 0.);
    let star = views[2];
    let inner = west.pose.satellites[0];
    assert!(
        star.camera
            .clip(Vec3::ZERO)
            .abs_diff_eq(root.camera.clip(world(inner.center)), 1e-5)
    );
}

#[test]
fn shrinking_prunes_inner_planes_and_detailed_ink_but_preserves_rims() {
    let pose = Rig::with_formation(Phase::New, load(&oriel()).unwrap().formation).pose(2.75);
    let mut batch = fixture_batch();
    let mut counts = |size| {
        let vertices = batch.build(&pose, size);
        let rims = vertices.iter().filter(|v| v.params[0] == 2.).count();
        let letters = vertices.iter().filter(|v| v.params[0] == 5.).count();
        (batch.planes.len(), rims, letters)
    };
    let full = counts(POSTER_SIZE);
    let medium = counts([420, 300]);
    let tiny = counts([210, 150]);
    assert_eq!(full.0, 24);
    // Only the larger of the two five-point stars still resolves.
    assert_eq!(medium.0, 21);
    assert_eq!(tiny.0, 4);
    assert!(tiny.1 >= 18 && full.2 > medium.2 && medium.2 > tiny.2);
    assert_eq!(full, counts(POSTER_SIZE));
}

#[test]
fn repeated_instances_share_one_expansion_budget() {
    let mut config = oriel();
    config["links"] = json!([]);
    config["children"] = (0..12)
        .map(|i| {
            json!({
                "id":i.to_string(), "parent":"sky", "scale":0.6, "offset":[0,0,0],
                "instance":{"formation":"haven"}
            })
        })
        .collect();
    // The last three planes can still take a smaller definition after a miss.
    config["formations"]["well"] = config["formations"]["haven"]["formations"]["well"].clone();
    config["children"][10]["instance"]["formation"] = "well".into();
    config["children"][11]["instance"]["formation"] = "rose".into();
    let formation = Formation::parse(&serde_json::to_vec(&config).unwrap()).unwrap();
    let pose = Rig::with_formation(Phase::New, formation).pose(0.);
    assert_eq!(pose.satellites.len(), 12);
    // Five complete copies (6 + 3 planes each), then one 3-plane well.
    assert_eq!(pose.instances.len(), 6);
    assert!(
        pose.instances[..5]
            .iter()
            .all(|(_, p)| p.instances.len() == 1)
    );
    assert_eq!(pose.instances[5].0, 10);
}

#[test]
fn folded_views_lose_area_and_flat_views_keep_their_local_stack() {
    let mut rig = Rig::with_formation(Phase::New, load(&oriel()).unwrap().formation);
    rig.select(Phase::Full, 0.);
    let mut pose = rig.pose(1.6);
    pose.yaw = 0.;
    pose.tilt = 0.;
    let mut batch = fixture_batch();
    let views = batch.views(&pose, POSTER_SIZE);
    let west = views[1].base;
    let well = views[2].base;
    assert_eq!(batch.planes[west].bias, batch.planes[1].bias);
    assert!(batch.planes[west + 1].bias > batch.planes[west].bias);
    assert_eq!(batch.planes[well].bias, batch.planes[west + 3].bias);
    let seat = &mut pose.satellites[0];
    seat.center = Vec3::ZERO;
    seat.rotation = Quat::from_rotation_x(TAU / 4.);
    let views = batch.views(&pose, POSTER_SIZE);
    assert_eq!(views.len(), 4);
    assert!(std::ptr::eq(views[1].pose, &pose.instances[1].1));
}
