use bevy::math::{Quat, Vec2, Vec3};
use draw::{Bridge, Camera, GAUGE, POSTER_SIZE};
use rig::{Disc, Phase, Rig};

#[test]
fn rails_follow_discs() {
    let a = Disc {
        center: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        radius: 0.28,
        spin: 0.,
        opacity: 1.,
    };
    // A half-turn about the bridge takes the two radial offsets through
    // antipodes. Check the whole cross section before, at and after inversion.
    let mut middle = Vec3::Y;
    for degrees in 0..=181 {
        let b = Disc {
            center: Vec3::X,
            rotation: Quat::from_rotation_x((degrees as f32).to_radians()),
            ..a
        };
        let bridge = Bridge::new(a, b);
        check_seats(a, b, &bridge);
        let mut last = Vec3::Y;
        for i in 0..=32 {
            let [l, r] = bridge.rails(i as f32 / 32.);
            let side = (r - l) / GAUGE;
            assert!((side.length() - 1.).abs() < 1e-5);
            assert!(
                side.dot(last) > 0.98,
                "abrupt twist at {degrees}°, step {i}"
            );
            last = side;
            if i == 16 {
                assert!(side.dot(middle) > 0.99);
                middle = side;
            }
        }
    }
    let mut previous = [Vec3::Y; 33];
    for frame in 0..=120 {
        let f = 1. - (frame as f32 / 60. - 1.).abs();
        let b = Disc {
            center: Vec3::new(1., 0., 0.4 * f),
            rotation: Quat::from_rotation_x(1.02 * f) * Quat::from_rotation_y(-0.3 * f),
            radius: 0.16,
            ..a
        };
        let bridge = Bridge::new(a, b);
        for (i, side) in previous.iter_mut().enumerate() {
            let t = i as f32 / 32.;
            let [l, r] = bridge.rails(t);
            assert!(((r - l).length() - GAUGE).abs() < 1e-6);
            assert!((r - l).dot(*side) > 0.);
            *side = r - l;
            if f == 0. {
                let line = bridge.rails(0.)[0].lerp(bridge.rails(1.)[0], t);
                assert!(line.distance(l) < 1e-6);
            }
        }
        check_seats(a, b, &bridge);
        assert!((bridge.rails(0.0005)[0] - bridge.rails(0.)[0]).x > 0.00025);
    }

    // Equal radii and a half-circle sweep put both anchors on the X axis.
    let b = Disc {
        center: Vec3::X,
        ..a
    };
    let arc = Bridge::arc(a, b, std::f32::consts::FRAC_PI_2);
    check_seats(a, b, &arc);
    let [l, r] = arc.rails(0.5);
    assert!(((l + r) * 0.5).distance(Vec3::new(0.5, 0.5 + a.radius, 0.)) < 1e-6);

    for config in [
        rig::DEFAULT_FORMATION,
        include_bytes!("../../rig/trine.json"),
    ] {
        check_routes(rig::Formation::parse(config).unwrap());
    }
}

fn check_routes(formation: rig::Formation) {
    for from in Phase::ALL {
        for to in Phase::ALL.into_iter().filter(|&id| id != from) {
            let mut rig = Rig::with_formation(from, formation.clone());
            rig.select(to, 0.);
            let mut prior = vec![Vec3::ZERO; rig.pose(0.).links().len()];
            for frame in 0..=108 {
                let pose = rig.pose(frame as f64 / 30.);
                for (link, side) in pose.links().zip(&mut prior) {
                    assert!((0.0..=1.0).contains(&link.weight));
                    if link.weight == 0. {
                        continue;
                    }
                    let bridge = Bridge::arc(link.start, link.end, link.bend);
                    check_seats(link.start, link.end, &bridge);
                    let [l, r] = bridge.rails(0.5);
                    // Even with unequal radii, the flat chord is perpendicular
                    // to the radial direction halfway around the shared arc.
                    if pose.extrude == 0. && link.bend > 0. {
                        let chord = bridge.rails(1.)[0] - bridge.rails(0.)[0];
                        assert!(chord.dot((r - l) / GAUGE).abs() < 1e-5);
                    }
                    assert!(((r - l).length() - GAUGE).abs() < 1e-6);
                    assert!((r - l).dot(*side) >= 0.);
                    *side = r - l;
                }
            }
        }
    }
}

fn check_seats(a: Disc, b: Disc, bridge: &Bridge) {
    for (disc, t, dt) in [(a, 0., 0.002), (b, 1., -0.002)] {
        for rail in 0..2 {
            let p = bridge.rails(t)[rail];
            let inv = disc.rotation.inverse();
            let radial = inv * (p - disc.center);
            let near = bridge.rails(t + dt)[rail] - p;
            let far = bridge.rails(t + 2. * dt)[rail] - p;
            let tangent = inv * ((4. * near - far) / (2. * dt));
            assert!(radial.z.abs() < 1e-6);
            assert!((radial.length() - disc.radius - (rail as f32 - 0.5) * GAUGE).abs() < 1e-6);
            assert!(tangent.z.abs() < 0.002 && tangent.dot(radial).abs() < 0.001);
            assert!(tangent.cross(radial).z > 0.);
        }
    }
}

#[test]
fn gibbous_letter_band_crosses_lower_crest() {
    let mut pose = Rig::new(Phase::Gibbous).pose(7.75);
    let ring = pose.rings[1];
    for yaw in [-0.14, pose.yaw, 0.14, 38_f32.to_radians()] {
        pose.yaw = yaw;
        let camera = Camera::new(&pose, POSTER_SIZE);
        // Intersect the band with the vertical centerline of the image.
        let x = |axis| camera.clip(ring.point(axis)).x;
        let radial = Vec2::new(x(Vec2::X), x(Vec2::Y)).perp().normalize();
        let project = |sign| camera.clip(ring.point(radial * ring.radius * 0.945 * sign));
        let (front, back) = (project(1.), project(-1.));
        let center = camera.clip(pose.rings[5].center);
        let center = center / center.w;
        assert!(front.z / front.w < center.z && back.z / back.w > center.z);
        let down = center.y - front.y / front.w;
        let up = back.y / back.w - center.y;
        assert!((0.07..0.20).contains(&down), "yaw {yaw}, near {down}");
        assert!((0.04..0.20).contains(&up), "yaw {yaw}, far {up}");
    }
}

#[test]
fn gibbous_seals_keep_clear_of_the_moon_and_frame() {
    let mut rig = Rig::new(Phase::Gibbous);
    rig.select(Phase::Quarter, 0.);
    let [tip, iris, _, island, glass] = rig.pose(0.).satellites[..] else {
        panic!("expected five satellites")
    };
    assert!(iris.radius > glass.radius && glass.radius > tip.radius);
    assert!(iris.radius > 3. * island.radius);

    // The polar watch used to fold into the moon. Unrolling all the way
    // to the equator instead would crop the enlarged iris at the top.
    for n in 0..=57 {
        let pose = rig.pose(n as f64 / 60.);
        let camera = Camera::new(&pose, POSTER_SIZE);
        for disc in pose.satellites {
            let moon = disc.rotation.inverse() * (pose.rings[5].center - disc.center);
            let gap = (moon.truncate().length() - disc.radius).max(0.);
            assert!(gap.hypot(moon.z) > 0.285, "moon at frame {n}");
            for k in 0..32 {
                let radial = Vec2::from_angle(std::f32::consts::TAU * k as f32 / 32.);
                let p = camera.clip(disc.point(radial * disc.radius));
                assert!(p.x.abs().max(p.y.abs()) < p.w, "cropped at frame {n}");
            }
        }
    }
}

#[test]
fn shared_arc_clears_moon_as_globe_flattens() {
    let mut rig = Rig::new(Phase::Gibbous);
    rig.select(Phase::Quarter, 0.);
    for frame in 0..=30 {
        let pose = rig.pose(frame as f64 / 30.);
        let link = pose.links().find(|l| l.bend > 0.).unwrap();
        let arc = Bridge::arc(link.start, link.end, link.bend);
        for i in 0..=40 {
            for point in arc.rails(i as f32 / 40.) {
                assert!(point.distance(pose.rings[5].center) > 0.285);
            }
        }
    }
}

#[test]
fn furnace_stays_in_frame() {
    let mut rig = Rig::new(Phase::New);
    rig.select(Phase::Full, 0.);
    for frame in 0..=108 {
        let pose = rig.pose(frame as f64 / 30.);
        let camera = Camera::new(&pose, POSTER_SIZE);
        for dial in [pose.rings[0], pose.rings[2]] {
            for i in 0..64 {
                let point = dial
                    .point(Vec2::from_angle(std::f32::consts::TAU * i as f32 / 64.) * dial.radius);
                let p = camera.clip(point);
                assert!(p.y.abs() < p.w, "cropped at frame {frame}");
            }
        }
    }
}

#[test]
fn bowls_stay_in_frame_when_they_split() {
    for from in Phase::ALL {
        for to in Phase::ALL.into_iter().filter(|&id| id != from) {
            // Sample the swing near both extrema of the camera yaw.
            for t0 in [0., 2., 14.] {
                let mut rig = Rig::new(from);
                rig.select(to, t0);
                for frame in 0..=108 {
                    let pose = rig.pose(t0 + frame as f64 / 30.);
                    let camera = Camera::new(&pose, POSTER_SIZE);
                    for d in [pose.bowl.unwrap(), pose.satellites[4]] {
                        assert!(
                            bowl_fits(camera, d),
                            "{from:?} -> {to:?} from {t0}s at {frame}"
                        );
                    }
                }
            }
        }
    }
}

fn bowl_fits(camera: Camera, d: Disc) -> bool {
    // Reserve the terminal seal's reach (0.049), including the outer rail (0.032).
    (0..32).all(|k| {
        let radial = Vec2::from_angle(k as f32 * std::f32::consts::TAU / 32.);
        let p = camera.clip(d.point(radial * (d.radius + 0.05)));
        p.x.abs().max(p.y.abs()) < p.w
    })
}

#[test]
fn trine_loads_with_compatible_art_and_restores_its_own_ring_count() {
    let load = |config: &[u8]| {
        draw::Pack::with_formation(
            include_bytes!("fixture/atlas.json"),
            include_bytes!("fixture/atlas.png"),
            config,
        )
    };
    let trine = include_bytes!("../../rig/trine.json");
    let pack = load(trine).unwrap();
    let scene = draw::Scene::with_formation(Phase::New, 2.75, &pack.formation);
    let poster = scene.poster(&pack.release_id);
    assert_eq!(poster.spin.len(), 4);
    let restored = poster
        .restore_with(&pack.release_id, &pack.formation)
        .unwrap();
    assert_eq!(restored.pose().satellites.len(), 9);
    assert_eq!(restored.pose().links().len(), 7);
    assert_eq!(restored.pose(), scene.pose());

    // These are real sprites. Even a valid MSDF isn't interchangeable across roles.
    for (path, key) in [
        ("/rings/2/motif/slice", "wing"),
        ("/children/0/seal", "L"),
        ("/children/0/finial/sprite", "oracle"),
        ("/children/1/tile", "rosette"),
    ] {
        let mut config: serde_json::Value = serde_json::from_slice(trine).unwrap();
        *config.pointer_mut(path).unwrap() = key.into();
        assert!(
            load(&serde_json::to_vec(&config).unwrap()).is_err(),
            "{path}"
        );
    }
}

#[test]
fn standalone_score_roundtrips_without_a_clock_or_selection() -> anyhow::Result<()> {
    // This composition retains both nested inserts at poster size.
    let sample = draw::select(30, draw::Playback::Static, Some(2))?.winner;
    let pack = draw::Pack::with_formation(
        include_bytes!("fixture/atlas.json"),
        include_bytes!("fixture/atlas.png"),
        &sample.config,
    )?;
    let mut scene = draw::Scene::from_formation(&pack.formation);
    let frame = scene.pose().clone();
    assert_eq!(frame.satellites, sample.wire.initial_pose().satellites);
    assert_eq!(frame.instances[0].1.instances.len(), 2);
    scene.advance(23.);
    scene.select(Phase::Full);
    scene.advance(1.);
    assert_eq!(scene.pose(), &frame);
    Ok(())
}

#[test]
fn seeded_scores_replay_and_keep_inscriptions_clear() -> anyhow::Result<()> {
    use std::collections::BTreeSet;
    let mut shapes = BTreeSet::new();
    let mut seals = BTreeSet::new();
    // Keep the full corpus and exercise seed isolation across concurrent callers.
    let workers = [0, 1, 2, 3].map(|lane| {
        std::thread::spawn(move || {
            (lane..100)
                .step_by(4)
                .chain((lane == 0).then_some(u64::MAX))
                .map(|seed| {
                    let config = draw::generate(seed).unwrap();
                    assert_eq!(config, draw::generate(seed).unwrap());
                    (seed, config)
                })
                .collect::<Vec<_>>()
        })
    });
    for (seed, config) in workers.into_iter().flat_map(|w| w.join().unwrap()) {
        let pack = draw::Pack::with_formation(
            include_bytes!("fixture/atlas.json"),
            include_bytes!("fixture/atlas.png"),
            &config,
        )?;
        let children = pack.formation.children();
        let direct = children.iter().filter(|c| c.parent == "base").count();
        seals.insert(children.iter().find_map(|c| c.seal.clone()).unwrap());
        for (id, time) in Phase::ALL.into_iter().zip([2.75, 5.25, 7.75, 10.25]) {
            let pose = Rig::with_formation(id, pack.formation.clone()).pose(time);
            shapes.insert((
                pose.rings.len(),
                direct,
                children.len(),
                pose.links().count(),
            ));
            let cam = Camera::new(&pose, POSTER_SIZE);
            let half = Vec2::from(POSTER_SIZE.map(|v| v as f32)) * 0.5;
            let project = |p| {
                let q = cam.clip(p);
                q.truncate().truncate() * half / q.w
            };
            let mut marks: Vec<(Vec2, [Vec2; 32])> = Vec::new();
            for (child, disc) in children.iter().zip(&pose.satellites) {
                let center = project(disc.center);
                let mut ink = [Vec2::ZERO; 32];
                for (k, point) in ink.iter_mut().enumerate() {
                    let dir = Vec2::from_angle(k as f32 * std::f32::consts::TAU / 32.);
                    let edge = project(disc.point(dir * disc.radius));
                    assert!(edge.abs().cmplt(half).all(), "{seed} {id:?} {}", child.id);
                    *point = project(disc.point(dir * disc.radius * 0.68));
                }
                // Independent polygon check on the projected engraving. The
                // bounding circle also covers empty space beside a tilted disc.
                for (c, other) in &marks {
                    let axis: Vec2 = center - *c;
                    let low = ink
                        .iter()
                        .map(|p| p.dot(axis))
                        .fold(f32::INFINITY, f32::min);
                    assert!(other.iter().all(|p| p.dot(axis) < low), "{seed} {id:?}");
                }
                marks.push((center, ink));
            }
            for (link, route) in pose.routes() {
                if link.weight == 0. || !matches!(route, rig::Route::Tangent) {
                    continue;
                }
                let bridge = Bridge::arc(link.start, link.end, link.bend);
                for k in 0..=40 {
                    for p in bridge.rails(k as f32 / 40.) {
                        let point = project(p);
                        assert!(point.abs().cmplt(half).all(), "{seed} {id:?}");
                        assert!(
                            marks.iter().all(|(_, ink)| (0..ink.len()).any(|i| {
                                let edge = ink[(i + 1) % ink.len()] - ink[i];
                                edge.perp_dot(point - ink[i]) < 0.
                            })),
                            "{seed} {id:?}"
                        );
                    }
                }
            }
        }
    }
    assert!(shapes.len() > 1 && seals.len() > 1);
    Ok(())
}

#[test]
fn screening_and_near_matches_do_not_rewrite_seeds() -> anyhow::Result<()> {
    // Keep comparing the original radius and span controls when earlier candidates pass.
    let candidate = |seed, index| {
        draw::candidates(seed, draw::Playback::Lunar)
            .map(Result::unwrap)
            .find(|s| s.index == index)
            .unwrap()
    };
    let [a, b, c, d] = [
        candidate(2, 5),
        candidate(3, 14),
        candidate(1, 0),
        candidate(38, 6),
    ];
    assert_eq!(a.rejected.first(), Some(&"clipped seat"));
    assert_ne!(a.first_rejected.as_ref().unwrap(), &a.wire);
    assert_eq!(a.distribution, b.distribution);
    let pose =
        |sample: &draw::Sample| Rig::with_formation(Phase::New, sample.wire.clone()).pose(2.75);
    let first = pose(&a);
    assert_ne!(first.links().len(), pose(&b).links().len());
    // A full spin at the gibbous tilt also takes seed 22 below the detail
    // threshold (47.70 px at 299 s). Seed 10 keeps both nested instances.
    let group = &first.instances[0].1;
    assert_eq!(group.satellites.len(), 3);
    assert_eq!(group.instances.len(), 1);
    assert_eq!(pose(&candidate(22, 13)).instances[0].1.instances.len(), 1);
    assert!(
        pose(&candidate(10, 2))
            .instances
            .iter()
            .any(|(_, p)| p.instances.len() >= 2)
    );
    assert!(c.skeleton.near(&d.skeleton) && d.skeleton.near(&c.skeleton));
    let seven = candidate(7, 21);
    for (left, right) in [
        (&a, &b),     // Only the radius difference exceeds the limit.
        (&b, &seven), // Only the mean span difference exceeds the limit.
        (&c, &seven), // Different counts must reject in both directions.
        (&a, &d),
    ] {
        assert!(!left.skeleton.near(&right.skeleton));
        assert!(!right.skeleton.near(&left.skeleton));
    }
    for (seed, sample) in [(38, d), (1, c), (3, b), (2, a)] {
        assert_eq!(candidate(seed, sample.index).config, sample.config);
    }
    Ok(())
}

#[test]
fn accepted_candidates_replay_independently_of_request_order() -> anyhow::Result<()> {
    use draw::Playback;
    for playback in [Playback::Static, Playback::Lunar] {
        let ordered = [30, 16].map(|seed| draw::sample_for(seed, playback).unwrap());
        for (seed, original) in [16, 30].into_iter().zip(ordered.iter().rev()) {
            let selection = draw::compare(seed, playback)?;
            assert_eq!(original.config, selection.winner.config);
            assert_eq!(original.config, draw::sample_for(seed, playback)?.config);
            for rating in selection.trials.iter().flatten() {
                assert_eq!(rating.change.is_some(), playback == Playback::Lunar);
            }
        }
        // Independent variant key chooses slot 0 for 30 and slot 1 for 16.
        assert_eq!(
            ordered[0].config,
            draw::candidates(30, playback).next().unwrap()?.config
        );
        assert_eq!(
            ordered[1].config,
            draw::candidates(16, playback).nth(1).unwrap()?.config
        );
    }
    Ok(())
}

#[test]
fn static_seeds_build_from_boundaries_paths_and_rims() -> anyhow::Result<()> {
    for (seed, index, name, count) in [
        (15, 0, "split", 2),
        (29, 0, "rail", 4),
        (4, 1, "strand", 0),
        (36, 1, "shell", 1),
    ] {
        let sample = draw::select(seed, draw::Playback::Static, Some(index))?.winner;
        assert_eq!(sample.distribution, name);
        let f = draw::Formation::parse(&sample.config)?;
        draw::inspect(&f).unwrap();
        assert_eq!(f.children().len(), count);
        assert_eq!(sample.wire.relations(), f.relations());
    }

    // Equal seats can still repeat the same insert even with independent choices.
    let pair = draw::select(375, draw::Playback::Static, Some(2))?.winner;
    let f = draw::Formation::parse(&pair.config)?;
    assert_eq!(f.children()[0].scale, f.children()[1].scale);
    let mut defs = f.definitions();
    assert_eq!(defs.next().unwrap(), defs.next().unwrap());
    Ok(())
}

#[test]
fn decoration_and_tied_ratings_leave_every_variant_reachable() -> anyhow::Result<()> {
    use draw::{Formation, Rating};
    use rig::Playback::Static;
    for (seed, indices, selected) in [(9, [1, 2, 3], 2), (10, [2, 3, 4], 4)] {
        let original = draw::select(seed, Static, None)?;
        let report = draw::compare(seed, Static)?;
        assert_eq!(original.winner.index, selected);
        assert_eq!(original.winner.config, report.winner.config);
        assert_eq!(original.trials.len(), report.trials.len());
        for (trial, measured) in original.trials.iter().zip(&report.trials) {
            assert_eq!(trial.as_ref().err(), measured.as_ref().err());
        }
        let mut plain = Vec::new();
        for (entry, index) in draw::candidates(seed, Static).zip(indices) {
            let candidate = entry?;
            assert_eq!(candidate.index, index);
            let exact = draw::select(seed, Static, Some(index))?;
            assert_eq!(exact.trials, [Ok(())]);
            assert_eq!(exact.winner.index, index);
            if index != selected {
                assert_ne!(exact.winner.config, original.winner.config);
            }
            assert_eq!(exact.winner.config, candidate.config);
            let mut config: serde_json::Value = serde_json::from_slice(&candidate.config)?;
            config["assembled"] = false.into();
            let pose = serde_json::from_value::<Formation>(config)?.initial_pose();
            assert_eq!(pose.satellites, candidate.wire.initial_pose().satellites);
            plain.push(Rating::measure(&pose, []).points);
        }
        let points = indices.map(|i| report.trials[i].as_ref().unwrap().points);
        if seed == 9 {
            assert_ne!(points[0].cmp(&points[2]), plain[0].cmp(&plain[2]));
        } else {
            assert_eq!(points, [points[0]; 3]);
        }
    }
    Ok(())
}

#[test]
fn an_explicit_variant_never_substitutes_a_neighbor() -> anyhow::Result<()> {
    use rig::Playback::Static;
    // Direct access extends beyond the default three.
    let later = draw::select(30, Static, Some(4))?;
    assert_eq!(
        later.winner.config,
        draw::candidates(30, Static).nth(3).unwrap()?.config
    );
    for (index, reason) in [(0, "bridge through center"), (128, "out of range")] {
        let error = draw::select(30, Static, Some(index)).err().unwrap();
        assert!(format!("{error:#}").contains(reason), "{error:#}");
    }
    Ok(())
}

#[test]
fn a_live_bridge_supports_an_outlying_seal() -> anyhow::Result<()> {
    use draw::{Formation, Playback, Rating};
    let sample = draw::select(0, Playback::Static, Some(3))?.winner;
    let original = Formation::parse(&sample.config)?;
    let isolated = Rating::measure(&original.initial_pose(), []);
    assert!(isolated.detached > 0.);

    // Keep the closed frame and the seal fixed. Only connect its seat.
    let mut config: serde_json::Value = serde_json::from_slice(&sample.config)?;
    config["links"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "from": "node3", "to": "node4", "power": "always"
        }));
    let linked: Formation = serde_json::from_value(config)?;
    draw::inspect(&linked).unwrap();
    let supported = Rating::measure(&linked.initial_pose(), []);
    assert_eq!(supported.detached, 0.);
    assert!(supported.points > isolated.points);
    Ok(())
}
