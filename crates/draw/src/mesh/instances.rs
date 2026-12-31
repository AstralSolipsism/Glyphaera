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
    let medium = counts([84, 60]);
    let tiny = counts([35, 25]);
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

fn flat_pose(config: &Value) -> Pose {
    let mut rig = Rig::with_formation(Phase::New, load(config).unwrap().formation);
    rig.select(Phase::Full, 0.);
    let pose = rig.pose(1.6);
    assert_eq!(pose.extrude, 0.);
    pose
}

// Keep all clipping planes, but isolate one instance's emitted vertices.
fn paint_only(batch: &mut Batch, view: View) {
    for layer in &mut batch.layers {
        layer.clear();
    }
    batch.paint(view, POSTER_SIZE);
}

fn layer(batch: &Batch, matches: impl Fn(&Vertex) -> bool) -> usize {
    let mut hits = batch
        .layers
        .iter()
        .enumerate()
        .filter(|(_, vertices)| vertices.iter().any(&matches));
    let (index, _) = hits.next().expect("missing geometry");
    assert!(hits.next().is_none(), "flat geometry split across layers");
    index
}

#[test]
fn flat_paint_keeps_nested_rings_and_rails_above_their_seats() {
    let mut config = oriel();
    // Leave just the cut tide and uncut track as the two region primitives.
    config["formations"]["haven"]["rings"][0]["motif"]["drawing"]["regions"][0]["seals"] =
        json!([]);
    let pose = flat_pose(&config);
    let mut batch = fixture_batch();
    let views = batch.views(&pose, POSTER_SIZE);
    let discs = |v: &Vertex| v.params[0] == 2.;
    paint_only(&mut batch, views[0]);
    let west = layer(&batch, discs);
    paint_only(&mut batch, views[1]);
    let tide = layer(&batch, |v| {
        v.params[0] == drawing::REGION && v.params[3] > 0.
    });
    let rim = layer(&batch, |v| v.params[0] == 1.);
    let track = layer(&batch, |v| v.params == [drawing::REGION, 0., 0., 0.]);
    let rails = layer(&batch, |v| v.params[0] == 0.);
    let star = layer(&batch, discs);
    assert_eq!(west, tide);
    assert!(tide < rim && rim < track);
    assert_eq!(track, rails);
    assert!(rails < star);
    paint_only(&mut batch, views[2]);
    assert_eq!(star, layer(&batch, |v| v.params[0] == drawing::REGION));
    assert!(star < layer(&batch, discs));
}

#[test]
fn flat_paint_places_vines_and_moon_on_the_local_outer_and_inner_rings() {
    let mut config = oriel();
    for ring in config["formations"]["rose"]["rings"]
        .as_array_mut()
        .unwrap()
    {
        ring["motif"] = "star".into();
    }
    let pose = flat_pose(&config);
    let mut batch = fixture_batch();
    let views = batch.views(&pose, POSTER_SIZE);
    paint_only(&mut batch, views[0]);
    let seat = layer(&batch, |v| v.params[0] == 2.);
    let rose = *views.last().unwrap();
    paint_only(&mut batch, rose);
    let ring = |i: usize| {
        layer(&batch, |v| {
            v.params[0] == 1. && v.params[1] == rose.pose.rings[i].spin
        })
    };
    assert_eq!(seat, ring(0));
    assert_eq!(ring(0), layer(&batch, |v| matches!(v.params[0], 5. | 8.)));
    assert!(ring(0) < ring(1));
    assert_eq!(ring(1), layer(&batch, |v| v.params[0] == 3.));
}

#[test]
fn projection_fades_engraving_then_structure_and_culls_edge_on_and_rear_seats() {
    let mut pose = flat_pose(&oriel());
    pose.yaw = 0.;
    pose.tilt = 0.;
    let mut batch = fixture_batch();
    let size = [512, 512];
    let camera = Camera::new(&pose, size);
    let radius = |seat| camera.mounted(seat).pixel_radius(Vec2::splat(512.));
    let west = &mut pose.satellites[0];
    west.center = Vec3::ZERO;
    west.rotation = Quat::IDENTITY;
    west.spin = 0.;
    let mut sample = |px: f32| {
        pose.satellites[0].radius = px / (0.81 * 256.);
        assert!((radius(pose.satellites[0]) - px).abs() < 1e-4);
        let views = batch.views(&pose, size);
        let west = views[1];
        assert!(std::ptr::eq(west.pose, &pose.instances[0].1));
        for layer in &mut batch.layers {
            layer.clear();
        }
        batch.paint(west, size);
        let weight = |kind| {
            batch
                .layers
                .iter()
                .flatten()
                .filter(|v| v.params[0] == kind)
                .map(|v| v.visibility)
                .fold(0., f32::max)
        };
        (weight(drawing::REGION), weight(5.))
    };
    let full = sample(48.);
    assert_eq!(full, (1., 1.));
    assert!(sample(47.9).1 > 0.99);
    let half = sample(36.);
    assert_eq!(half, (1., 0.5));
    assert_eq!(sample(24.), (1., 0.));
    assert_eq!(sample(16.), (0.5, 0.));
    assert!(sample(8.1).0 < 0.001);
    assert_eq!(sample(36.), half);
    assert_eq!(sample(48.), full);

    for (z, rotation) in [
        (0., Quat::from_rotation_x(TAU / 4.)),
        (5., Quat::IDENTITY),
        (6., Quat::IDENTITY),
    ] {
        let seat = &mut pose.satellites[0];
        seat.center = Vec3::Z * z;
        seat.rotation = rotation;
        assert!(radius(*seat) < 1., "seat z={z}");
        let views = batch.views(&pose, size);
        assert_eq!(views.len(), 4, "seat z={z}");
        assert!(std::ptr::eq(views[1].pose, &pose.instances[1].1));
    }
}

#[test]
fn automatic_imprints_replay_stars_on_their_off_center_rims() -> Result<()> {
    // Rail occupant, radial material and a leaf of the zigzag cluster.
    for (seed, index, seat) in [(29, 0, "start"), (9, 2, "0"), (0, 3, "node3")] {
        let sample = crate::select(seed, crate::Playback::Static, Some(index))?.winner;
        let pose = Formation::parse(&sample.config)?.initial_pose();
        let index = pose.formation.seat_index(seat).unwrap();
        let (_, local) = pose.instances.iter().find(|(i, _)| *i == index).unwrap();
        let Some(Motif::Drawing(d)) = local.motifs().next() else {
            panic!("expected an imprint at {seed}/{seat}");
        };
        let mut radii = Vec::new();
        for rim in d.regions.iter().map(|r| &r.outer) {
            let at = [rim.x[0], rim.y[0]];
            if at == [0.; 2] {
                continue;
            }
            radii.push(rim.radius[0]);
            let star = d
                .paths
                .iter()
                .find(|p| matches!(p.shape, rig::Shape::Star { center, .. } if center == at))
                .unwrap();
            let lines = edges(star, local);
            let mean = lines.iter().map(|[a, _]| *a).sum::<Vec2>() / lines.len() as f32;
            let tip = Vec2::from(at) + polar(star.angle_deg[0].to_radians(), star.scale[0]);
            assert!(mean.abs_diff_eq(at.into(), 1e-6), "seed {seed}");
            assert!(lines[0][0].abs_diff_eq(tip, 1e-6), "seed {seed}");
        }
        assert!(
            radii.windows(2).any(|r| r[0] != r[1]),
            "no nested marks for {seed}"
        );
    }
    Ok(())
}

#[test]
fn etched_light_travels_by_length_in_the_folded_spinning_frame() -> Result<()> {
    let sample = crate::sample_for(42, crate::Playback::Static)?;
    let mut config: Value = serde_json::from_slice(&sample.config)?;
    let seats = &mut config["formations"]["node1"]["children"];
    seats[0]["etch"] = json!([{
        "shape":{"fold":[[-0.5,0],[0.25,0],[0.25,0.25]]},
        "width":2, "scale":1, "min_radius_px":20
    }]);
    seats[1]["etch"] = json!([]);
    let mut pose = load(&config)?.formation.initial_pose();
    pose.yaw = 38_f32.to_radians();
    pose.satellites[1].rotation = Quat::from_rotation_x(0.4);
    let local = &mut pose.instances[1].1;
    local.light_turn = 0.;
    local.satellites[0].spin = TAU / 8.;
    let seat = local.satellites[0];
    let mut batch = fixture_batch();
    for (turn, point) in [
        (0.125, Vec2::new(-0.25, 0.)),
        (0.75, Vec2::new(0.25, 0.125)),
    ] {
        pose.satellites[1].spin = turn * TAU;
        let view = batch.views(&pose, POSTER_SIZE)[2];
        let expected = view.camera.mounted(seat).clip(point.extend(0.));
        paint_only(&mut batch, view);
        let spark: Vec<_> = batch
            .layers
            .iter()
            .flatten()
            .filter(|v| v.params[0] == FLARE)
            .collect();
        assert_eq!(spark.len(), 6);
        let head = (Vec4::from(spark[0].clip) + Vec4::from(spark[2].clip)) * 0.5;
        assert!(head.abs_diff_eq(expected, 1e-5));
    }
    batch.layers.clear();
    let view = batch.views(&pose, [336, 240])[2];
    batch.paint(view, [336, 240]);
    assert!(batch.layers.iter().flatten().all(|v| v.params[0] != FLARE));
    Ok(())
}

#[test]
fn imprints_drop_fine_lines_then_rims_without_adding_planes() -> Result<()> {
    let sample = crate::Composition::Imprint {
        sectors: 6,
        gap: None,
    }
    .select(15, Some(0))?
    .winner;
    let pose = sample.wire.initial_pose();
    let mut batch = fixture_batch();
    let mut counts = |size| {
        let vertices = batch.build(&pose, size);
        let rims = vertices
            .iter()
            .filter(|v| v.params[0] == drawing::REGION)
            .count();
        let lines = vertices.len() - rims;
        assert_eq!(batch.planes.len(), 1);
        (rims, lines)
    };
    let full = counts(POSTER_SIZE);
    let medium = counts([336, 240]);
    let small = counts([168, 120]);
    assert_eq!(full.0, medium.0);
    assert!(full.1 > medium.1 && medium.0 > small.0);
    assert_eq!(medium.1, small.1);
    assert_eq!(full, counts(POSTER_SIZE));
    Ok(())
}
