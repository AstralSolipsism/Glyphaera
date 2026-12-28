use bevy::math::Vec3;
use rig::{Beat, Disc, Link, Phase, Pose, Rig};

#[test]
fn redirect_at_same_time() {
    for start in Phase::ALL {
        for target in Phase::ALL.into_iter().filter(|&id| id != start) {
            let mut rig = Rig::new(start);
            rig.select(target, 0.);
            let flat = rig.pose(1.63);
            assert_eq!(flat.beat, Beat::Arrange);
            assert_eq!(flat.crests, [0.; 4]);
            for d in flat.rings.iter().chain(&flat.satellites) {
                assert_eq!(d.center.z, 0.);
                assert_eq!(d.rotation * Vec3::Z, Vec3::Z);
            }
            let open = rig.pose(2.91);
            assert_eq!(open.beat, Beat::Open);
            assert!(open.crests[target as usize] > 0.);
            let (a, b) = (rig.pose(0.).moon, rig.pose(3.61).moon);
            assert!(open.moon > a.min(b) && open.moon < a.max(b));
            rig.select(target, 3.5);
            assert_eq!(rig.pose(3.601), Rig::new(target).pose(3.601));

            for next in Phase::ALL.into_iter().filter(|&id| id != target) {
                for t in [0.31, 0.95, 1.63, 2.25, 2.91, 3.58] {
                    let mut rig = Rig::new(start);
                    rig.select(target, 0.);
                    let before = rig.pose(t);
                    rig.select(next, t);
                    let after = rig.pose(t);
                    assert_eq!(
                        Pose {
                            target: next,
                            beat: after.beat,
                            ..before
                        },
                        after
                    );
                    let end = match before.beat {
                        Beat::Close => 3.601,
                        Beat::Arrange => t + 2.651,
                        _ if before.extrude == 0. => t + 2.651,
                        _ => t + 3.601,
                    };
                    rig.select(next, t + 0.8);
                    assert_eq!(rig.pose(end), Rig::new(next).pose(end));
                }
            }
        }
    }
}

#[test]
fn foreground_disc_mask() {
    for id in Phase::ALL {
        let pose = Rig::new(id).pose(2.75);
        for disc in pose.satellites {
            assert!((0.75..=0.85).contains(&(disc.opacity * pose.mask)));
        }
    }
}

fn link(pose: &Pose, start: Disc, end: Disc) -> Link {
    pose.links()
        .find(|l| l.start == start && l.end == end)
        .unwrap()
}

#[test]
fn quarter_groups_reconnect_in_plane() {
    let mut rig = Rig::new(Phase::Quarter);
    let quarter = rig.pose(0.);
    let [tip, large, west, island, lower] = quarter.satellites[..] else {
        panic!("expected five satellites")
    };
    assert!(large.radius > 3. * island.radius);
    assert!(large.center.length() < quarter.rings[0].radius);
    assert!(tip.center.length() > quarter.rings[0].radius + tip.radius);
    assert!(
        quarter
            .links()
            .all(|l| l.start != island && l.end != island)
    );
    assert_eq!(link(&quarter, west, tip).weight, 1.);
    assert_eq!(link(&quarter, tip, lower).weight, 1.);
    assert_eq!(link(&quarter, tip, quarter.rings[5]).weight, 1.);
    let arc = link(&quarter, lower, large);
    assert!(arc.bend > 0. && arc.weight > 0.);

    let branch = |p: &Pose| link(p, p.satellites[0], p.satellites[4]).weight;
    rig.select(Phase::New, 0.);
    let halfway = rig.pose(1.6);
    assert_eq!(halfway.beat, Beat::Arrange);
    assert_eq!(
        link(&halfway, halfway.satellites[2], halfway.satellites[0]).weight,
        1.
    );
    assert!((branch(&halfway) - 0.5).abs() < 1e-5);
    assert_eq!(branch(&rig.pose(2.25)), 0.);
    rig.select(Phase::Gibbous, 1.6);
    assert!(rig.pose(1.6).links().eq(halfway.links()));
}

#[test]
fn shell_and_inverted_crown() {
    let globe = Rig::new(Phase::Gibbous).pose(0.);
    assert_eq!(link(&globe, globe.satellites[0], globe.rings[5]).weight, 1.);
    let equator = globe.rings[0];
    for (i, ring) in globe.rings[1..=3].iter().enumerate() {
        let normal = equator.rotation.inverse() * (ring.rotation * Vec3::Z);
        assert!(normal.z.abs() < 1e-6);
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_3).sin_cos();
        assert!(normal.distance(Vec3::new(sin, -cos, 0.)) < 1e-6);
    }
    for disc in globe.satellites {
        let normal = disc.rotation * Vec3::Z;
        assert!(disc.center.distance(normal * globe.rings[0].radius) < 1e-6);
    }
    let full = Rig::new(Phase::Full).pose(0.);
    let (base, crown) = (full.rings[0], full.rings[2]);
    assert!(base.center.y < 0. && crown.center.y > 0.);
    assert_eq!(full.links().filter(|l| l.weight > 0.).count(), 7);
    assert_eq!(
        link(&full, full.satellites[2], full.satellites[0]).weight,
        0.95
    );
    assert!((base.rotation * Vec3::Z).dot(crown.rotation * Vec3::Z) < -0.99999);
    assert_eq!(full.accent * 255., Vec3::new(214., 182., 118.));
    assert_eq!(globe.accent, globe.silver);
}

fn pair<T>(mut mounts: impl ExactSizeIterator<Item = T>) -> [T; 2] {
    assert_eq!(mounts.len(), 2);
    std::array::from_fn(|_| mounts.next().unwrap())
}

#[test]
fn outer_seals_sweep_past_their_resting_positions() {
    let seals = |pose: &Pose| {
        let [(_, _, gate), (_, _, eclipse)] = pair(pose.signets());
        let [(_, wing), (_, chalice)] = pair(pose.orbits());
        [gate, eclipse, wing, chalice]
    };
    for from in Phase::ALL {
        for to in Phase::ALL.into_iter().filter(|&id| id != from) {
            let mut rig = Rig::new(from);
            rig.select(to, 0.);
            let flat = rig.pose(1.8);
            for (i, disc) in seals(&flat).into_iter().enumerate() {
                // Pass both resting bearings, even when the two coincide.
                for t in [0., 3.6] {
                    let rest = seals(&rig.pose(t))[i];
                    let direction = if i % 2 == 0 { -1. } else { 1. };
                    let radial = rest.center.truncate().normalize();
                    let distance = radial.perp_dot(disc.center.truncate()) * direction;
                    assert!(distance > 2. * disc.radius, "{from:?} -> {to:?}, seal {i}");
                }
            }
        }
    }
}

#[test]
fn keep_moving_through_flattening_and_redirects() {
    let mut rig = Rig::new(Phase::Gibbous);
    rig.select(Phase::Quarter, 0.);
    // Use physical mounts, independent of spin, camera drift and beat labels.
    let anchors = |p: Pose| {
        let [(_, _, gate), (_, _, eclipse)] = pair(p.signets());
        let [(_, wing), (_, chalice)] = pair(p.orbits());
        [
            p.rings[2].point([0., p.rings[2].radius].into()),
            p.satellites[1].center,
            gate.center,
            eclipse.center,
            wing.center,
            chalice.center,
        ]
    };
    let moving = |a: Pose, b: Pose, c: Pose| {
        for ((x, y), z) in anchors(a).into_iter().zip(anchors(b)).zip(anchors(c)) {
            let incoming = (y - x) / 0.001;
            let outgoing = (z - y) / 0.001;
            assert!(
                incoming.length() > 0.05 && incoming.distance(outgoing) < 0.02,
                "{incoming:?} -> {outgoing:?}"
            );
        }
    };
    for t in [0.95, 2.25] {
        moving(rig.pose(t - 0.001), rig.pose(t), rig.pose(t + 0.001));
    }
    for t in [0.36, 0.90] {
        let mut rig = Rig::new(Phase::Gibbous);
        rig.select(Phase::Quarter, 0.);
        let before = rig.pose(t - 0.001);
        rig.select(Phase::Gibbous, t);
        moving(before, rig.pose(t), rig.pose(t + 0.001));
        for i in 0..=60 {
            assert!(rig.pose(t + i as f64 / 60.).extrude > 0.);
        }
        assert_eq!(rig.pose(t + 1.), Rig::new(Phase::Gibbous).pose(t + 1.));
    }

    let mut rig = Rig::new(Phase::Quarter);
    rig.select(Phase::New, 0.);
    let before = rig.pose(1.599);
    rig.select(Phase::Gibbous, 1.60);
    moving(before, rig.pose(1.6), rig.pose(1.601));
    assert_eq!(rig.pose(4.26), Rig::new(Phase::Gibbous).pose(4.26));
}

#[test]
fn eye_rims_and_glass_bowls_change_seats() {
    let quarter = Rig::new(Phase::Quarter);
    let q = quarter.pose(0.);
    let open = quarter.pose(std::f64::consts::FRAC_PI_2 / 2.4);
    assert!(open.satellites[1].radius > q.satellites[1].radius);
    assert!(open.iris.unwrap().radius < q.iris.unwrap().radius);
    assert!(q.bowl.unwrap().center.x < -0.5 && q.satellites[4].center.x > 0.5);
    for (band, _) in q.bands().take(2) {
        assert_eq!(band.center, q.satellites[1].center);
    }

    let full = Rig::new(Phase::Full).pose(0.);
    let glass = full.satellites[4];
    assert!(full.bowl.unwrap().center.y > 0.5 && glass.center.y < -0.5);
    assert!(link(&full, glass, full.bowl.unwrap()).weight > 0.);
    assert_eq!(link(&full, glass, full.satellites[1]).weight, 0.);
    let [upper, lower] = pair(full.bands().take(2));
    assert_eq!(upper.0.center, full.rings[2].center);
    assert_eq!(lower.0.center, full.rings[0].center);

    for phase in [Phase::New, Phase::Gibbous] {
        let p = Rig::new(phase).pose(1.);
        assert_eq!(p.bowl.unwrap(), p.satellites[4]);
        for (d, _) in p.bands() {
            assert!(p.rings.iter().any(|r| r.center == d.center
                && r.radius == d.radius
                && r.rotation.abs_diff_eq(d.rotation, 1e-5)));
        }
    }
}

#[test]
fn glass_engraving_slides_clear_before_tilting() {
    let mut rig = Rig::new(Phase::Gibbous);
    rig.select(Phase::Full, 0.);
    for frame in 1..=57 {
        let pose = rig.pose(frame as f64 / 60.);
        let lower = pose.satellites[4];
        let offset = lower.rotation.inverse() * (pose.bowl.unwrap().center - lower.center);
        if offset.length() < lower.radius {
            assert!(offset.z.abs() < 1e-6);
            assert!(
                lower
                    .rotation
                    .abs_diff_eq(pose.bowl.unwrap().rotation, 1e-6)
            );
        }
    }
}

#[test]
fn configured_mounts_follow_the_same_redirect() {
    let configured = |config: &serde_json::Value| {
        let formation = rig::Formation::parse(&serde_json::to_vec(config).unwrap()).unwrap();
        Rig::with_formation(Phase::New, formation)
    };
    let mut config: serde_json::Value = serde_json::from_slice(rig::DEFAULT_FORMATION).unwrap();
    config["rings"][0]["radius"][1] = 1.12.into();
    config["satellites"][3]["orbit"][1] = 1.31.into();
    config["links"][0]["to"] = "island".into();
    config["bands"][0]["tracks"][1] = "base".into();
    let mut rig = configured(&config);
    let new = rig.pose(0.);
    assert_eq!(new.bands().nth(3).unwrap().0.center, new.rings[1].center);
    rig.select(Phase::Full, 0.);
    let before = rig.pose(1.6);
    rig.select(Phase::Quarter, 1.6);
    assert!(rig.pose(1.6).links().eq(before.links()));
    assert!(rig.pose(1.6).bands().eq(before.bands()));

    let pose = rig.pose(4.3);
    assert_eq!(pose.beat, Beat::Still);
    assert_eq!(pose.rings[0].radius, 1.12);
    let island = pose.satellites[3];
    assert!((island.center.truncate().length() - 1.31).abs() < 1e-6);
    assert_eq!(pose.links().next().unwrap().end, island);
    assert_eq!(pose.bands().next().unwrap().0.radius, 1.12);

    // Redirect during opening, while the departing phase still has velocity.
    for group in ["rings", "satellites", "signets"] {
        config[group][0]["radius"] = serde_json::json!([1, 0.05, 0.05, 0.5]);
    }
    config["orbits"][0]["radius"] = serde_json::json!([0.74, 0.15, 0.15, 0.88]);
    config["orbits"][1]["radius"] = serde_json::json!([0.74, 0.15001, 0.15930492, 0.88]);
    config["bands"][0]["tracks"] = serde_json::json!(["meridian", "base", "base", "base"]);
    let mut rig = configured(&config);
    rig.select(Phase::Quarter, 0.);
    let before = rig.pose(3.);
    rig.select(Phase::Gibbous, 3.);
    assert!(rig.pose(3.).orbits().eq(before.orbits()));
    // The first orbit keeps contracting as the second used to hit zero at 4.5s.
    assert!(
        rig.pose(4.5).orbits().next().unwrap().0.radius
            > rig.pose(4.8).orbits().next().unwrap().0.radius
    );
    for step in 30..=66 {
        let t = step as f64 / 10.;
        let pose = rig.pose(t);
        let [(orbit, tip), (other, seal)] = pair(pose.orbits());
        for disc in [
            orbit,
            tip,
            other,
            seal,
            pose.rings[0],
            pose.satellites[0],
            pose.signets().next().unwrap().1,
            pose.bands().next().unwrap().0,
        ] {
            assert!(disc.radius.is_finite() && disc.radius > 0., "{t}: {disc:?}");
        }
    }
}

#[test]
fn reject_invalid_mounts_before_sampling() {
    for (path, invalid) in [
        ("/rings/0/offset", 1e40.into()),
        ("/tilt_deg/0", (-1e40).into()),
        ("/satellites/1/chain/angle", 1e40.into()),
        (
            "/orbits/0/radius",
            serde_json::json!([0.135, 0.135, 0.135, 0.135]),
        ),
        ("/links/0/to", "west".into()),
        ("/links/1/bend", (-0.1).into()),
        ("/links/0/to", "unknown".into()),
        ("/links/1/bend", 1.1.into()), // exceeds a semicircle when the globe opens
        ("/rings/2/radius/2", 0.into()),
        ("/bands/0/tracks", serde_json::json!(["eye"])),
    ] {
        let mut config: serde_json::Value = serde_json::from_slice(rig::DEFAULT_FORMATION).unwrap();
        *config.pointer_mut(path).unwrap() = invalid;
        assert!(
            rig::Formation::parse(&serde_json::to_vec(&config).unwrap()).is_err(),
            "{path}"
        );
    }
}

#[test]
fn nested_mounts_follow_the_moving_parent_and_reconnect() {
    let mut config: serde_json::Value =
        serde_json::from_slice(include_bytes!("../trine.json")).unwrap();
    config["children"][1]["speed"] = 0.5.into();
    config["links"][0]["to"] = "gate".into();
    let formation = rig::Formation::parse(&serde_json::to_vec(&config).unwrap()).unwrap();
    let mut rig = Rig::with_formation(Phase::New, formation);
    rig.select(Phase::Gibbous, 0.);
    for t in [0., 1.6, 2.9] {
        let pose = rig.pose(t);
        let west = pose.satellites[1];
        let gate = pose.satellites[3];
        let local = west.rotation.inverse() * (gate.center - west.center) / west.radius;
        let offset = Vec3::new(-0.18, 0.09, 0.09 * pose.extrude);
        let west_spin = pose.rings[0].spin + t as f32 * 0.5;
        assert_eq!(west.spin, west_spin);
        assert_eq!(gate.spin, west_spin + t as f32 * 0.14);
        let turn = bevy::math::Quat::from_rotation_z(west_spin);
        assert!(local.abs_diff_eq(turn * offset, 1e-5));
        assert_eq!(gate.radius, west.radius * 0.69);
        assert_eq!(gate.rotation, west.rotation);
        assert_eq!(pose.links().next().unwrap().end, gate);
        if pose.beat == Beat::Arrange {
            assert_eq!(gate.rotation, bevy::math::Quat::IDENTITY);
            assert_eq!(gate.center.z, 0.);
        }
    }
    let before = rig.pose(2.9);
    assert_eq!(before.beat, Beat::Open);
    rig.select(Phase::Full, 2.9);
    let after = rig.pose(2.9);
    assert_eq!(after.satellites, before.satellites);
    assert!(after.links().eq(before.links()));
}

#[test]
fn reject_unresolved_or_ambiguous_hierarchy() {
    for key in ["rings", "satellites", "bands", "orbits", "signets"] {
        let mut config: serde_json::Value = serde_json::from_slice(rig::DEFAULT_FORMATION).unwrap();
        let slots = config[key].as_array_mut().unwrap();
        slots.push(slots[0].clone());
        assert!(
            rig::Formation::parse(&serde_json::to_vec(&config).unwrap()).is_err(),
            "{key}"
        );
    }
    for (path, invalid) in [
        ("/rings", serde_json::json!([])),
        ("/children/1/parent", "gate".into()),
        ("/children/1/id", "frame".into()),
        ("/children/3/scale", 0.into()),
        ("/links/0/to", "bowl".into()),
        ("/bands/0/seat", "eye".into()),
    ] {
        let mut config: serde_json::Value =
            serde_json::from_slice(include_bytes!("../trine.json")).unwrap();
        *config.pointer_mut(path).unwrap() = invalid;
        assert!(
            rig::Formation::parse(&serde_json::to_vec(&config).unwrap()).is_err(),
            "{path}"
        );
    }
}

#[test]
fn local_orbit_carries_the_hinge_independently_of_spin() {
    let bytes = br#"{
        "tilt_deg":[0,0,0,0], "arc_turns":[0,0,0,0], "shell_xyz_deg":[0,0,0],
        "rings":[{"motif":"star","radius":[2,2,2,2],"depth":[0,0,0,0],"offset":0,
            "height":0,"fold_deg":[0,0,0,0],"axis_deg":0,"speed":0.25,"twist":0}],
        "children":[{"id":"orbiter","parent":"base","scale":0.3,"offset":[0.5,0,0],
            "orbit_speed":0.75,"speed":-0.5,"axis_deg":90,"fold_delta_deg":[0,90,0,0],
            "unfold":[[0,0,0],[0,0.25,0.1],[0,0,0],[0,0,0]]}]
    }"#;
    let mut rig = Rig::with_formation(Phase::Quarter, rig::Formation::parse(bytes).unwrap());
    let t = std::f64::consts::FRAC_PI_2;
    let disc = rig.pose(t).satellites[0];
    assert!(disc.center.abs_diff_eq(Vec3::new(-0.5, 1., 0.2), 1e-5));
    assert!((disc.rotation * Vec3::Z).abs_diff_eq(Vec3::Y, 1e-5));
    assert_eq!(disc.spin, -0.25 * t as f32);
    rig.select(Phase::New, t);
    let flat = rig.pose(t + 1.2).satellites[0];
    assert_eq!(flat.center.z, 0.);
    assert!((flat.center.length() - 1.).abs() < 1e-5);
    assert_eq!(flat.rotation * Vec3::Z, Vec3::Z);
}
