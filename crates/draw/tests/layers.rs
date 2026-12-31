use anyhow::Result;
use bevy::math::Vec2;
use draw::{Camera, Composition, Formation, POSTER_SIZE, Playback, Pose, Scene, inspect};
use rig::Relation;
use serde_json::{Value, json};

fn check_cluster(
    plan: Composition,
    seed: u64,
    accepted: [usize; 3],
    missing: &[usize],
) -> Result<()> {
    let selection = plan.select(seed, None)?;
    let passed: Vec<_> = selection
        .trials
        .iter()
        .enumerate()
        .filter_map(|(i, trial)| trial.is_ok().then_some(i))
        .collect();
    assert_eq!(passed, accepted);
    for &i in missing {
        assert_eq!(
            selection.trials[i].as_ref().unwrap_err(),
            "missing cluster mount"
        );
        let exact = plan.select(seed, Some(i)).err().unwrap();
        assert_eq!(
            exact.to_string(),
            format!("seed {seed} variant {i} rejected: missing cluster mount")
        );
    }
    Ok(())
}

#[test]
fn explicit_cluster_skips_only_variants_missing_its_anchors() -> Result<()> {
    // Original 40/16 sockets, independent of the current free root.
    let plan = Composition::Cluster {
        links: [(0, 1), (0, 2), (1, 2), (1, 3), (0, 4), (2, 4)]
            .map(|(from, to)| {
                json!({
                    "from":format!("node{from}"),"to":format!("node{to}"),"power":"always",
                    "route":{"beam":{"gauge":0.035,"rim":[1,1]}}
                })
            })
            .into(),
    };
    check_cluster(plan, 40, [1, 6, 16], &[3])?;
    // 28/1 starts with one ring. On 28/2 the fitted outline removes the second.
    check_cluster(bridge("node0", 0.035), 28, [0, 15, 19], &[1, 2])
}

fn bridge(to: &str, gauge: f32) -> Composition {
    Composition::Cluster {
        links: vec![json!({
            "from":"meridian", "to":to, "power":"always", "route":{"beam":{"gauge":gauge}}
        })],
    }
}

#[test]
fn legacy_bridge_edits_report_every_rebuilt_plate() -> Result<()> {
    let mut scene = Scene::editable(28, 0, &bridge("node0", 0.035))?;
    let next = bridge("node0", 0.03);
    scene.edit(&next)?;
    let editor = scene.editor().unwrap();
    let rebuilt = next.select(28, Some(0))?.winner;
    let paths: Vec<_> = std::iter::once("root")
        .chain(rebuilt.wire.children().iter().map(|seat| seat.id.as_str()))
        .collect();
    assert_eq!(editor.visits(), paths);
    assert!(editor.sample().config == rebuilt.config);
    Ok(())
}

#[test]
fn invalid_cluster_links_fail_even_when_the_ring_is_absent() {
    for plan in [bridge("node7", 0.035), bridge("node0", -1.)] {
        let error = plan.select(28, Some(1)).err().unwrap();
        assert_eq!(error.to_string(), "invalid bridge endpoints or sweep");
    }
}

#[test]
fn free_variants_can_change_roots_and_edit_one_nested_partition() -> Result<()> {
    let mut stream = draw::candidates(139, Playback::Static);
    let first = stream.next().unwrap()?;
    let group = stream.next().unwrap()?;
    let last = stream.next().unwrap()?;
    assert_eq!(
        [first.distribution, group.distribution, last.distribution],
        ["mixed", "flanks", "strand"]
    );
    assert_eq!(
        draw::sample_for(139, Playback::Static)?.config,
        group.config
    );
    assert_eq!(
        draw::select(139, Playback::Static, Some(first.index))?
            .winner
            .config,
        first.config
    );
    let region = |path| group.regions.iter().find(|r| r.path == path).unwrap();
    for path in ["node2", "node3"] {
        let seat = region(path);
        assert!(seat.available.contains(&"orbit") && !seat.available.contains(&"inherit"));
        assert_eq!(seat.selected, "mixed");
    }
    assert!(group.wire.children()[6].instance.is_some());
    let mut plan = json!(group.composition);
    plan["group"]["seats"][2] = json!("blank");
    let edited = serde_json::from_value::<Composition>(plan)?
        .select(139, Some(group.index))?
        .winner;
    let before = group.wire.initial_pose();
    let after = edited.wire.initial_pose();
    for index in [2, 3] {
        assert!(before.instances.iter().any(|(i, _)| *i == index));
    }
    assert_eq!(after.satellites, before.satellites);
    assert_eq!(
        after.instances,
        before
            .instances
            .into_iter()
            .filter(|(i, _)| *i != 2)
            .collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn changing_theme_keeps_the_free_draw_and_its_mounts() -> Result<()> {
    let intent: draw::Intent = serde_json::from_value(json!({"theme":"amber"}))?;
    let free = draw::select(12, Playback::Static, None)?;
    let themed = intent.select(12, None)?;
    assert_eq!(themed.trials, free.trials);
    assert_eq!(themed.winner.index, 2);
    assert_eq!(themed.winner.wire, free.winner.wire);
    let saved = Formation::parse(&themed.winner.config)?;
    assert_eq!(saved.style(), Some(draw::Style::Amber));
    assert_eq!(
        Formation::parse(&free.winner.config)?.style(),
        Some(draw::Style::Frost)
    );
    assert_eq!(
        draw::sample_for(12, Playback::Static)?.config,
        free.winner.config
    );
    Ok(())
}

#[test]
fn intent_checks_fitted_subarrays_and_never_replaces_a_requested_index() -> Result<()> {
    let intent: draw::Intent = serde_json::from_value(json!({
        "eccentric":true,"multi_center":true,"intricate":true
    }))?;
    let reject = |seed, index| intent.select(seed, Some(index)).err().unwrap().to_string();
    assert!(reject(30, 0).contains("bridge through center"));
    assert!(reject(13, 4).contains("intent mismatch: eccentric"));
    assert!(reject(12, 3).contains("intent mismatch: multi_center"));
    assert!(reject(2078008, 2).contains("intent mismatch: intricate"));
    let selection = intent.select(12, None)?;
    assert_eq!(
        selection.trials[1],
        Err("intent mismatch: intricate".into())
    );
    assert_eq!(selection.trials[2], Ok(()));
    assert_eq!(selection.trials[7], Err("bridge through center".into()));
    let sample = selection.winner;
    assert_eq!(sample.index, 15);
    let pose = Formation::parse(&sample.config)?.initial_pose();
    assert!(pose.instances.len() >= 2);
    assert!(pose.instances.iter().any(|(_, p)| !p.instances.is_empty()));
    assert_eq!(
        intent.select(12, Some(sample.index))?.winner.config,
        sample.config
    );
    Ok(())
}

#[test]
fn exploration_keeps_the_default_repeats_and_failed_raw_indices() -> Result<()> {
    let free = draw::sample_for(12, Playback::Static)?;
    let page = draw::explore(12, 6)?;
    assert_eq!(page.initial, free.index);
    assert_eq!(page.discoveries, [3, 4, 5, 6, 8, 11]);
    assert_eq!(page.trials.len(), 12);
    assert_eq!(page.trials[3], page.trials[9]);
    assert_eq!(page.trials[10], Err("bridge through center"));
    assert_eq!(
        page.samples.iter().map(|s| s.index).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5, 6, 8, 9, 11]
    );
    assert_eq!(page.samples[2].config, free.config);
    for sample in page.samples.iter().rev() {
        let exact = draw::select(12, Playback::Static, Some(sample.index))?;
        assert_eq!(exact.winner.config, sample.config);
        let saved = Formation::parse(&sample.config)?;
        assert_eq!(Scene::from_formation(&saved).pose(), &saved.initial_pose());
    }
    assert_eq!(draw::sample_for(12, Playback::Static)?.config, free.config);
    Ok(())
}

#[test]
fn exhaustion_reports_unmet_conditions_and_keeps_the_exploration_tail() -> Result<()> {
    let intent: draw::Intent =
        serde_json::from_value(json!({"multi_center":false,"intricate":true,"eccentric":false}))?;
    let error = intent.select(12, None).err().unwrap().to_string();
    assert!(
        error.contains("107 intent mismatches, 21 engineering rejections"),
        "{error}"
    );
    let page = draw::explore(13, 128)?;
    assert_eq!(page.trials.len(), 128);
    assert_eq!(page.trials[127], Err("clipped seat"));
    assert_eq!(page.initial, 3);
    Ok(())
}

#[test]
fn seeded_layers_replay_from_the_saved_choices() -> Result<()> {
    for (seed, variant) in [15, 320, 227, 29, 7, 19, 40, 44, 46, 59, 64, 80, 26, 60]
        .into_iter()
        .map(|s| (s, None))
        .chain([(163, Some(5))])
    {
        let auto = draw::select(seed, Playback::Static, variant)?.winner;
        let plan: Composition = serde_json::from_value(json!(auto.composition))?;
        let exact = draw::select(seed, Playback::Static, Some(auto.index))?.winner;
        assert_eq!(auto.config, exact.config);
        assert_eq!(
            auto.config,
            plan.select(seed, Some(auto.index))?.winner.config
        );
        let saved = Formation::parse(&auto.config)?;
        inspect(&saved).unwrap();
        assert_eq!(Scene::from_formation(&saved).pose(), &saved.initial_pose());
    }
    Ok(())
}

// Freeze the common eight-sector input for the wall and inversion tests.
fn open_band() -> Result<draw::Sample> {
    let mut seats = vec![json!(["insert", null]); 8];
    seats[6] = Value::Null;
    let plan: Composition = serde_json::from_value(json!({"band":{
        "hole":0.235, "tiled":false, "seats":seats,
        "rim":[0.909,0.987,0.862,0.876,0.954,0.758,0.792,0.969]
    }}))?;
    Ok(plan.select(218, Some(2))?.winner)
}

#[test]
fn packing_and_tiling_share_the_opening_and_local_boundary() -> Result<()> {
    let auto = open_band()?;
    assert_eq!(auto.distribution, "packing");
    let mut plan = json!(auto.composition);
    let build = |plan: &Value| -> Result<Pose> {
        let input: Composition = serde_json::from_value(plan.clone())?;
        Ok(input
            .select(218, Some(auto.index))?
            .winner
            .wire
            .initial_pose())
    };
    for tiled in [false, true] {
        plan["band"]["tiled"] = tiled.into();
        let before = build(&plan)?;
        let mut edit = plan.clone();
        edit["band"]["rim"][0] = 0.71.into();
        let after = build(&edit)?;
        assert_eq!(before.instances, after.instances);
        for pose in [&before, &after] {
            assert_eq!(pose.satellites.len(), 14);
            for id in ["12", "13"] {
                assert!(pose.formation.seat_index(id).is_none());
            }
            if tiled {
                let walls = |id: &str| {
                    pose.formation
                        .relations()
                        .iter()
                        .find_map(|r| match r {
                            Relation::Cell { seat, walls } if seat == id => Some(*walls),
                            _ => None,
                        })
                        .unwrap()
                };
                assert_eq!(walls("0")[2], walls("1")[2]); // diagonal
                assert_eq!(walls("14")[1], walls("1")[1]); // seam
            } else {
                for [a, b] in pose.satellites.as_chunks::<2>().0 {
                    assert!(a.radius > b.radius);
                    assert!((a.center.distance(b.center) - a.radius - b.radius).abs() < 1e-6);
                    let hole = 0.235 * (std::f32::consts::PI / 8.).cos();
                    assert!((b.center.length() - b.radius - hole).abs() < 1e-6);
                }
            }
        }
        for (i, seat) in before.formation.children().iter().enumerate() {
            let touches = matches!(seat.id.as_str(), "0" | "1" | "14") || !tiled && seat.id == "15";
            assert_eq!(before.satellites[i] != after.satellites[i], touches);
        }
    }
    Ok(())
}

#[test]
fn a_small_hole_leaves_the_radial_walls_in_control() -> Result<()> {
    let mut band = json!({"band":{"tiled":false, "hole":0.08, "rim":vec![1.;12],
        "seats":vec![[Value::Null,Value::Null];12]}});
    let plan: Composition = serde_json::from_value(band.clone())?;
    let pose = plan.select(218, Some(2))?.winner.wire.initial_pose();
    let discs = &pose.satellites;
    for (i, a) in discs.iter().enumerate() {
        let b = discs[(i + 2) % discs.len()];
        assert!((a.center.distance(b.center) - a.radius - b.radius).abs() < 1e-6);
    }
    band["band"]["rim"][0] = 0.08.into();
    let pinched: Composition = serde_json::from_value(band)?;
    assert!(pinched.select(218, Some(2)).is_err());
    Ok(())
}

#[test]
fn a_tight_band_expands_only_automatic_boundaries() -> Result<()> {
    let sample = draw::select(60, Playback::Static, Some(2))?.winner;
    assert_eq!(sample.distribution, "tiling");
    let mut plan = json!(sample.composition);
    let seats = &mut plan["band"]["seats"];
    assert_eq!(seats[0][0], "insert");
    assert_eq!(seats[1][0], "local");
    assert!(seats[6].is_null());
    assert!(sample.adjustments[0].starts_with("2:"));
    // Reapply the original tight edge as an explicit constraint.
    plan["band"]["rim"][1] = json!(0.853);
    plan["band"]["rim"][2] = json!(0.754);
    let requested: Composition = serde_json::from_value(plan)?;
    let err = requested.select(60, Some(sample.index)).err().unwrap();
    assert!(
        err.to_string()
            .contains("no room for requested layer at 2:")
    );
    Ok(())
}

#[test]
fn mirrored_orbit_moves_only_the_selected_plate_and_its_two_bridge_ends() -> Result<()> {
    let input: Composition = serde_json::from_value(json!({"orbit":{
        "gaps":true,"mirror":true,"inset":4,"seats":vec!["insert";7]
    }}))?;
    let sample = input.select(80, Some(2))?.winner;
    let moved = sample.wire.initial_pose();
    let mut plan = json!(sample.composition);
    assert_eq!(plan["orbit"]["inset"], 4);
    let build = |plan: &Value| -> Result<Pose> {
        let input: Composition = serde_json::from_value(plan.clone())?;
        Ok(input
            .select(80, Some(sample.index))?
            .winner
            .wire
            .initial_pose())
    };
    plan["orbit"]["inset"] = Value::Null;
    let full = build(&plan)?;
    let at = |id| {
        full.satellites[full.formation.seat_index(id).unwrap()]
            .center
            .truncate()
    };
    let step = Vec2::from_angle(std::f32::consts::TAU / 7.);
    assert!(step.rotate(at("3")).distance(at("4")) < 1e-6);
    let axis = at("4").normalize();
    let left = at("left4");
    assert!((2. * left.dot(axis) * axis - left).distance(at("right4")) < 1e-6);
    let i = full.formation.seat_index("4").unwrap();
    assert!(moved.satellites[i].center.length() < at("4").length());
    assert_eq!(full.instances, moved.instances);
    // Two circles per seam, following the hub and seven plate outlines.
    let gaps = &drawing(&full).regions[10..];
    let shifted = &drawing(&moved).regions[10..];
    assert_eq!(gaps.len(), 14);
    assert_eq!(&gaps[..6], &shifted[..6]);
    assert_ne!(&gaps[6..10], &shifted[6..10]);
    assert_eq!(&gaps[10..], &shifted[10..]);
    let mut changes = 0;
    for (a, b) in full.links().zip(moved.links()) {
        if a != b {
            assert_eq!(a.start, b.start);
            assert_eq!(a.end, full.satellites[i]);
            assert_eq!(b.end, moved.satellites[i]);
            changes += 1;
        }
    }
    assert_eq!(changes, 2);

    plan["orbit"]["seats"][4] = Value::Null;
    let open = build(&plan)?;
    assert_eq!(open.links().len(), full.links().len() - 4);
    let kept = &drawing(&open).regions[9..];
    assert_eq!(&kept[..6], &gaps[..6]);
    assert_eq!(&kept[6..], &gaps[10..]);
    for (seat, disc) in full.formation.children().iter().zip(&full.satellites) {
        let index = open.formation.seat_index(&seat.id);
        if matches!(seat.id.as_str(), "4" | "left4" | "right4") {
            assert!(index.is_none());
        } else {
            assert_eq!(&open.satellites[index.unwrap()], disc);
        }
    }
    plan["orbit"]["inset"] = 4.into();
    assert!(
        build(&plan)
            .unwrap_err()
            .to_string()
            .contains("occupied sector")
    );
    Ok(())
}

#[test]
fn each_seat_can_subdivide_or_stop() -> Result<()> {
    let pose = |seed| -> Result<Pose> {
        Ok(Formation::parse(&draw::sample_for(seed, Playback::Static)?.config)?.initial_pose())
    };
    let split = |p: &Pose| {
        matches!(
            p.formation.relations(),
            [Relation::Cell { .. }, Relation::Cell { .. }]
        )
    };
    let rail = |p: &Pose| matches!(p.formation.relations(), [Relation::OnArc { .. }]);

    let cells = pose(15)?;
    assert!(split(&cells));
    assert!(matches!(&cells.instances[..], [(0, a), (1, b)] if rail(a) && split(b)));
    let south = cells.instances[1].1.formation.children();
    assert!(south[0].seal.is_some());
    assert!(south[1].instance.is_none() && south[1].seal.is_none());

    let arc = pose(320)?;
    assert!(rail(&arc));
    assert!(matches!(&arc.instances[..], [(0, a), (2, _), (3, b)] if split(a) && split(b)));

    // Two local drawings on the same rail use different seat keys.
    let pair = pose(29)?;
    assert!(matches!(&pair.instances[..], [(0, a), (3, b)] if a.formation != b.formation));

    let plan: Composition = serde_json::from_value(json!({"split":{"north":{
        "rail":{"start":"blank","relay":{"split":{}},"end":{"split":{}}}
    }}}))?;
    let nested = plan.select(227, Some(2))?.winner.wire.initial_pose();
    let north = &nested.instances[0].1;
    assert!(split(&nested) && rail(north));
    assert!(matches!(&north.instances[..], [(2, a), (3, b)] if split(a) && split(b)));
    Ok(())
}

fn assert_nested_visible(pose: &Pose, branch: usize) {
    // Measure both projected diameters independently of the admission check.
    let camera = Camera::new(pose, POSTER_SIZE);
    let (index, parent) = &pose.instances[branch];
    let outer = pose.satellites[*index];
    for (i, _) in &parent.instances {
        let seat = parent.satellites[*i];
        let rim = |axis: Vec2| {
            let local = seat.point(axis * seat.radius).truncate();
            let p = camera.clip(outer.point(local * outer.radius));
            p.truncate().truncate() * Vec2::from(POSTER_SIZE.map(|n| n as f32)) / (2. * p.w)
        };
        let diameter = |axis: Vec2| rim(axis) - rim(-axis);
        assert!(diameter(Vec2::X).perp_dot(diameter(Vec2::Y)).abs() >= 96. * 96.);
    }
}

#[test]
fn inherited_cells_repeat_the_parent_maps_until_a_mount_is_too_small() -> Result<()> {
    let sample = draw::sample_for(46, Playback::Static)?;
    let root = sample.wire.initial_pose();
    let north = &root.instances[0].1;
    let south = &root.instances[1].1;
    assert_eq!(north.instances.len(), 2);
    assert_eq!(south.instances.len(), 2);
    assert_nested_visible(&root, 0);
    assert_nested_visible(&root, 1);
    // Compare both similarities, including the turn from incenter to vertex.
    let wall = |p: &Pose| {
        let Some(rig::Motif::Drawing(d)) = p.motifs().next() else {
            panic!()
        };
        let rig::Shape::Fold(points) = &d.paths[0].shape else {
            panic!()
        };
        (Vec2::from(points[1]), Vec2::from(points[2]))
    };
    for (parent, child) in [(&root, north), (north, &north.instances[0].1)] {
        let center = parent.satellites[0].center.truncate();
        let (tip, chord) = wall(parent);
        let axis = (tip - center).normalize();
        assert!(axis.distance(wall(child).1) < 1e-6);
        let turn = Vec2::from_angle(axis.to_angle() - chord.to_angle());
        for (a, b) in parent.satellites.iter().zip(&child.satellites) {
            assert_eq!(a.radius, b.radius);
            assert!(
                turn.rotate(a.center.truncate())
                    .distance(b.center.truncate())
                    < 1e-6
            );
        }
    }
    let mut plan = json!(sample.composition);
    assert!(plan["split"]["south"]["inherit"]["south"]["inherit"].is_object());
    assert!(sample.adjustments[0].contains("south/south"));
    // Restore the original seeded lower vertex, with the upper vertex locked.
    plan["split"]["bottom"] = Value::Null;
    let locked: Composition = serde_json::from_value(plan)?;
    let err = locked.select(46, Some(sample.index)).err().unwrap();
    assert!(err.to_string().contains("south/south"));
    Ok(())
}

#[test]
fn refitting_an_inherited_mount_preserves_the_other_branch() -> Result<()> {
    let mut plan = json!(
        draw::select(46, Playback::Static, Some(0))?
            .winner
            .composition
    );
    // Both inputs must inherit the same pair of root vertices.
    plan["split"]["bottom"] = Value::Null;
    plan["split"]["south"]["inherit"]["south"] = json!("blank");
    let base = serde_json::from_value::<Composition>(plan.clone())?
        .select(46, Some(0))?
        .winner;
    plan["split"]["south"] = json!({"split":{"north":{"inherit":{}},"south":"blank"}});
    let free: Composition = serde_json::from_value(plan.clone())?;
    let fitted = free.select(46, Some(0))?.winner;
    assert!(fitted.adjustments[0].contains("south/tip"));
    let config = |data: &[u8]| serde_json::from_slice::<Value>(data).unwrap();
    assert_eq!(
        config(&base.config)["formations"]["north"],
        config(&fitted.config)["formations"]["north"]
    );
    assert_nested_visible(&fitted.wire.initial_pose(), 1);

    plan["split"]["south"] = json!({"rail":{"relay":{"inherit":{}}}});
    let orphan: Composition = serde_json::from_value(plan)?;
    let err = orphan.select(46, Some(0)).err().unwrap();
    assert!(err.to_string().contains("parent split"));
    Ok(())
}

#[test]
fn nested_rail_gets_room_without_changing_the_opposite_cell() -> Result<()> {
    let plan: Composition =
        serde_json::from_value(json!({"split":{"north":{"split":{"north":{"rail":{}}}}}}))?;
    let sample = plan.select(15, Some(0))?.winner;
    let pose = Formation::parse(&sample.config)?.initial_pose();
    let inner = &pose.instances[0].1.instances[0].1;
    assert!(matches!(
        inner.formation.relations(),
        [Relation::OnArc { .. }]
    ));
    assert_nested_visible(&pose, 0);
    let plain: Composition = serde_json::from_value(json!({"split":{}}))?;
    let original = plain.select(15, Some(0))?.winner.wire.initial_pose();
    assert_eq!(pose.satellites[1], original.satellites[1]);
    let replay = sample.composition.unwrap().select(15, Some(0))?;
    assert_eq!(replay.winner.config, sample.config);
    Ok(())
}

#[test]
fn two_inserts_can_request_more_room_from_the_same_ancestor() -> Result<()> {
    let input = json!({"split":{"north":{"split":{
        "tip":[0,0.8], "north":"insert", "south":"insert"
    }}}});
    let plan: Composition = serde_json::from_value(input)?;
    let sample = plan.select(15, Some(3))?.winner;
    let fitted = json!(sample.composition);
    assert_eq!(fitted["split"]["north"], json!(plan)["split"]["north"]);
    assert_eq!(sample.wire.initial_pose().instances[0].1.instances.len(), 2);
    Ok(())
}

#[test]
fn only_an_automatic_insert_can_yield_its_seat() -> Result<()> {
    // Even the outer rim allowance on both rails is too small for this insert.
    let auto = draw::select(10073, Playback::Static, Some(0))?.winner;
    let mut plan = json!(auto.composition);
    assert_eq!(plan["rail"]["sweep"], Value::Null);
    assert!(plan["rail"]["relay"]["orbit"]["inset"].is_number());
    let start = &plan["rail"]["start"]["rail"];
    assert_eq!(start["end"], "blank");
    assert_eq!(start["start"], "blank");
    assert_eq!(start["relay"], "blank");
    assert!(auto.adjustments.iter().any(|s| s.contains("start/end")));
    let replay: Composition = serde_json::from_value(plan.clone())?;
    assert_eq!(replay.select(10073, Some(0))?.winner.config, auto.config);

    plan["rail"]["start"]["rail"]["end"] = json!("insert");
    let locked: Composition = serde_json::from_value(plan)?;
    let error = locked.select(10073, Some(0)).err().unwrap();
    assert!(error.to_string().contains("start/end"));
    Ok(())
}

#[test]
fn a_full_size_plate_can_turn_toward_the_camera() -> Result<()> {
    for (seed, seat, original) in [(542272, "start", 236.6), (532895, "relay", 275.76)] {
        let input: Composition = serde_json::from_value(json!({"split":{
            "north":"insert", "south":{"rail":{(seat):{"rail":{}}}}
        }}))?;
        let auto = input.select(seed, Some(0))?.winner;
        assert_nested_visible(&auto.wire.initial_pose(), 1);
        let mut plan = json!(auto.composition);
        let rail = &mut plan["split"]["south"]["rail"];
        assert!(rail[seat]["rail"].is_object());
        assert!(rail["sweep"].take().is_number());
        let free: Composition = serde_json::from_value(plan.clone())?;
        assert_eq!(free.select(seed, Some(0))?.winner.config, auto.config);

        plan["split"]["south"]["rail"]["sweep"] = json!(original);
        let locked: Composition = serde_json::from_value(plan)?;
        let error = locked.select(seed, Some(0)).err().unwrap();
        assert!(error.to_string().contains(&format!("south/{seat}: 47.")));
    }
    Ok(())
}

#[test]
fn a_shared_sweep_keeps_all_three_plates_visible() -> Result<()> {
    // At either end of the full-size interval one plate falls below 48 px.
    let input = json!({"split":{"tip":[-0.25,0.90125],"north":{"rail":{
        "start":"insert","relay":"insert","end":"insert"
    }}}});
    let plan: Composition = serde_json::from_value(input)?;
    let sample = plan.select(15, Some(0))?.winner;
    let pose = sample.wire.initial_pose();
    assert_eq!(pose.instances[0].1.instances.len(), 3);
    assert_nested_visible(&pose, 0);
    Ok(())
}

#[test]
fn arc_can_spread_around_a_locked_cell_but_must_respect_a_fixed_sweep() -> Result<()> {
    let mut input = json!({"rail":{"start":{"split":{"tip":[0,0.95],"north":"insert"}}}});
    let free: Composition = serde_json::from_value(input.clone())?;
    let sample = free.select(10073, Some(0))?.winner;
    let adjusted = json!(sample.composition);
    assert!(adjusted["rail"]["sweep"].as_f64().unwrap() > 175.);
    assert_eq!(adjusted["rail"]["start"], json!(free)["rail"]["start"]);
    inspect(&Formation::parse(&sample.config)?).unwrap();
    input["rail"]["sweep"] = 175.into();
    let fixed: Composition = serde_json::from_value(input)?;
    let error = fixed.select(10073, Some(0)).err().unwrap();
    assert!(error.to_string().contains("below detail threshold"));
    Ok(())
}

#[test]
fn an_edited_vertex_moves_only_its_cell_and_rail() -> Result<()> {
    let build = |x: f32| -> Result<Value> {
        let plan: Composition = serde_json::from_value(json!({
            "split":{"tip":[x,0.85],"north":{"rail":{}},"south":{"rail":{"sweep":-245}}}
        }))?;
        let sample = plan.select(15, Some(0))?.winner;
        inspect(&Formation::parse(&sample.config)?).unwrap();
        Ok(serde_json::from_slice(&sample.config)?)
    };
    let a = build(-0.46)?;
    let mut b = build(0.36)?;
    assert_ne!(a["children"][0]["offset"], b["children"][0]["offset"]);
    assert_ne!(a["children"][0]["scale"], b["children"][0]["scale"]);
    assert_ne!(
        a["formations"]["north"]["children"],
        b["formations"]["north"]["children"]
    );
    assert_eq!(a["children"][1], b["children"][1]);
    assert_eq!(a["formations"]["south"], b["formations"]["south"]);

    // Graft the old seat onto the new wall, then dislodge a nested anchor.
    let seat = b["children"][0].take();
    b["children"][0] = a["children"][0].clone();
    assert_eq!(
        inspect(&serde_json::from_value(b.clone())?).err(),
        Some("outside cell")
    );
    b["children"][0] = seat;
    b["formations"]["north"]["children"][1]["offset"] = json!([0, 0, 0]);
    assert_eq!(inspect(&serde_json::from_value(b)?).err(), Some("off arc"));
    Ok(())
}

#[test]
fn rejected_edits_keep_the_current_scene() -> Result<()> {
    let plan: Composition = serde_json::from_value(json!({"rail":{"relay":{"split":{}}}}))?;
    let sample = plan.select(30, Some(0))?.winner;
    let mut scene = Scene::from_formation(&Formation::parse(&sample.config)?);
    let forms = |name: &str, offsets: Value| {
        serde_json::from_value(json!({
            "initial":name,"seconds":1,"redirect":"target","forms":{(name):{"offsets":offsets}}
        }))
    };
    scene.set_forms(forms("still", json!({}))?)?;
    let pose = scene.pose().clone();
    let off = forms("drift", json!({"traveller":[0.12,0,0,0]}))?;
    let error = scene.set_forms(off).unwrap_err();
    assert!(format!("{error:#}").contains("off arc"));
    assert_eq!(scene.form_target(), Some("still"));
    assert_eq!(scene.pose(), &pose);

    // An explicit layer cannot be silently simplified to a seal.
    let thin: Composition =
        serde_json::from_value(json!({"split":{"tip":[0,0.1],"north":{"rail":{}}}}))?;
    let error = thin.select(30, Some(0)).err().unwrap();
    assert!(error.to_string().contains("below detail threshold"));
    Ok(())
}

#[test]
fn a_short_arc_releases_its_seals_without_changing_the_other_cell() -> Result<()> {
    let build = |sweep| -> Result<Value> {
        let plan: Composition = serde_json::from_value(json!({
            "split":{"north":{"rail":{"sweep":sweep}},"south":{"rail":{"sweep":-245}}}
        }))?;
        let sample = plan
            .select_with(15, Some(0), Some(draw::Emphasis::Echo))?
            .winner;
        Ok(serde_json::from_slice(&sample.config)?)
    };
    let wide = build(240)?;
    // The first plate still clears 0.06 locally, but the projected
    // engraving would be smaller than 8 px inside this cell.
    let short = build(55)?;
    assert!(
        short["formations"]["north"]["children"][0]["scale"]
            .as_f64()
            .unwrap()
            > 0.06
    );
    let north = |v: &Value| {
        v["formations"]["north"]["children"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s.get("seal").is_some())
            .count()
    };
    assert_eq!(north(&wide), 2);
    assert_eq!(north(&short), 0);
    assert_eq!(wide["formations"]["south"], short["formations"]["south"]);
    Ok(())
}

fn reject_binding(layout: Value, forms: Value, reason: &str) -> Result<()> {
    let score: Formation = serde_json::from_value(layout)?;
    inspect(&score).unwrap();
    let mut scene = Scene::from_formation(&score);
    let graph = json!({"initial":"a","seconds":1,"redirect":"target","forms":forms});
    let err = scene.set_forms(serde_json::from_value(graph)?).unwrap_err();
    assert!(format!("{err:#}").contains(reason), "{err:#}");
    Ok(())
}

#[test]
fn cast_follows_the_resolved_sector_instead_of_the_seat_number() -> Result<()> {
    let sample = draw::select(12, Playback::Static, Some(0))?.winner;
    let cast = |score: &Formation| -> Result<Value> {
        Ok(json!(draw::Forms::cast(score)?)["forms"].take())
    };
    let graph = cast(&Formation::parse(&sample.config)?)?;
    let rise = &graph["rise"];
    let time = |form: &Value, id: &str| form["arrive"][id].as_f64().unwrap();
    // Tiled pair closes from outside in. The tangent pair folds in opposition.
    assert!(time(rise, "0") < time(rise, "1"));
    assert!(time(rise, "2") > time(rise, "3"));
    assert!(time(&graph["fan"], "2") < time(&graph["fan"], "3"));
    let fold = |id: &str| rise["tangent_fold"][id].as_f64().unwrap();
    assert!(fold("0") > 0. && fold("0") < fold("1"));
    assert!(fold("2") > 0. && fold("3") < 0.);
    assert!(time(rise, "left4") < time(rise, "4"));
    let mut input = json!(sample.composition);
    input["radial"]["sectors"][2]["arm"]["mirror"] = false.into();
    let plan: Composition = serde_json::from_value(input)?;
    let single = cast(&plan.select(12, Some(0))?.winner.wire)?;
    assert!(fold("4") > 0. && single["rise"]["tangent_fold"]["4"].as_f64().unwrap() < 0.);
    assert!(time(&single["rise"], "4") < time(rise, "4"));
    for state in ["rise", "fan"] {
        for field in ["tangent_fold", "arrive"] {
            assert_eq!(single[state][field]["6"], graph[state][field]["6"]);
        }
    }

    let inverted = draw::select(33, Playback::Static, Some(2))?.winner;
    let reversed = cast(&inverted.wire)?;
    assert!(reversed["rise"]["tangent_fold"]["0"].as_f64().unwrap() < 0.);
    assert!(reversed["rise"]["tangent_fold"]["1"].as_f64().unwrap() > 0.);
    Ok(())
}

#[test]
fn cast_replays_early_release_and_stops_on_the_original_frame() -> Result<()> {
    for (seed, variant) in [(1, 0), (15, 0)] {
        let sample = draw::select(seed, Playback::Static, Some(variant))?.winner;
        let score = Formation::parse(&sample.config)?;
        let start = score.initial_pose();
        let graph = draw::Forms::cast(&score)?;
        let saved = serde_json::to_vec(&graph)?;
        let mut live = Scene::from_formation(&score);
        let mut replay = Scene::from_formation(&score);
        live.set_forms(graph)?;
        replay.set_forms(serde_json::from_slice(&saved)?)?;
        for scene in [&mut live, &mut replay] {
            scene.select_form("rise")?;
            scene.advance(0.75);
            let pose = scene.pose().clone();
            if seed == 1 {
                assert_ne!(pose.satellites[1].center, start.satellites[1].center);
            } else {
                assert!(pose.boundary.is_some());
                assert_ne!(pose.satellites[0].radius, start.satellites[0].radius);
            }
            scene.select_form("fan")?;
            assert_eq!(*scene.pose(), pose);
        }
        for dt in [0.01, 0.79, 0.12] {
            live.advance(dt);
            replay.advance(dt);
            assert_eq!(live.pose(), replay.pose());
        }
        live.clear_forms()?;
        assert_eq!(*live.pose(), start);
        assert!(!live.is_animating());
        assert!(live.form_target().is_none());
    }
    Ok(())
}

#[test]
fn early_arrival_holds_the_target_and_changes_the_reversal_extremum() -> Result<()> {
    let plan: Composition = serde_json::from_value(json!({"rail":{"sweep":197}}))?;
    let score = plan.select(1, Some(1))?.winner.wire;
    // With the full second this reversal would leave the arc (see regression below).
    let mut graph = json!({"initial":"a","seconds":1,"redirect":"target","forms":{
        "a":{"along_arc":{"start":[0.1,0]},"to":["b"]},
        "b":{"to":["c"]},
        "c":{"along_arc":{"start":[0.07,0]},"arrive":{"start":0.5}}
    }});
    let mut scene = Scene::from_formation(&score);
    scene.set_forms(serde_json::from_value(graph.clone())?)?;
    scene.select_form("b")?;
    scene.advance(0.98);
    scene.select_form("c")?;
    scene.advance(0.5);
    let done = scene.pose().clone();
    scene.advance(0.5);
    assert_eq!(*scene.pose(), done);
    for invalid in [0., 1.1] {
        graph["forms"]["c"]["arrive"]["start"] = invalid.into();
        assert!(
            scene
                .set_forms(serde_json::from_value(graph.clone())?)
                .is_err()
        );
        assert_eq!(scene.form_target(), Some("c"));
    }
    Ok(())
}

#[test]
fn cast_preserves_declared_cover_while_the_other_cell_moves() -> Result<()> {
    let plan: Composition = serde_json::from_value(json!({"split":{}}))?;
    let mut layout: Value = serde_json::from_slice(&plan.select(15, Some(0))?.winner.config)?;
    let mut inset = layout["children"][0].clone();
    inset["id"] = "inset".into();
    inset["offset"][2] = 0.1.into();
    inset["scale"] = 0.1.into();
    layout["children"].as_array_mut().unwrap().push(inset);
    layout["relations"]
        .as_array_mut()
        .unwrap()
        .push(json!({"cover":["inset","north"]}));
    let score: Formation = serde_json::from_value(layout)?;
    let mut scene = Scene::from_formation(&score);
    let start = scene.pose().satellites.clone();
    scene.set_forms(draw::Forms::cast(&score)?)?;
    scene.select_form("rise")?;
    scene.advance(0.75);
    let current = &scene.pose().satellites;
    assert_eq!(current[0], start[0]);
    assert_eq!(current[2], start[2]);
    assert_ne!(current[1], start[1]);
    Ok(())
}

#[test]
fn tiled_seat_folds_about_its_own_tangent_without_moving_the_shared_wall() -> Result<()> {
    let sample = draw::select(60, Playback::Static, Some(2))?.winner;
    let score = Formation::parse(&sample.config)?;
    let mut scene = Scene::from_formation(&score);
    let base = scene.pose().clone();
    let graph = json!({"initial":"a","seconds":1,"redirect":"target","forms":{
        "a":{"to":["b"]},"b":{"tangent_fold":{"0":14}}
    }});
    scene.set_forms(serde_json::from_value(graph)?)?;
    scene.select_form("b")?;
    scene.advance(1.);
    let pose = scene.pose();
    assert_eq!(pose.hinges, [0]);
    assert_eq!(pose.satellites[1..], base.satellites[1..]);
    assert_eq!(pose.instances, base.instances);
    assert_eq!(pose.boundary, None);
    let seat = pose.satellites[0];
    assert_eq!(seat.center, base.satellites[0].center);
    let radial = seat.center.truncate().normalize();
    let rim = seat.point(radial * seat.radius);
    assert!((rim.z + seat.radius * 14_f32.to_radians().sin()).abs() < 1e-6);
    assert!(seat.point(radial.perp()).z.abs() < 1e-6);

    let mut layout: Value = serde_json::from_slice(&sample.config)?;
    layout["children"][0]["offset"] = json!([0, 0, 0]);
    layout["relations"] = json!([]);
    reject_binding(
        layout,
        json!({"a":{"tangent_fold":{"0":14}}}),
        "radial direction",
    )
}

#[test]
fn cell_motion_requires_an_incircle_and_a_diameter() -> Result<()> {
    let plan: Composition = serde_json::from_value(json!({"split":{}}))?;
    let layout: Value = serde_json::from_slice(&plan.select(15, Some(0))?.winner.config)?;
    let forms = json!({"a":{"to":["b"]},"b":{"cell_tip":{"north":[0,0.8,0]}}});
    let mut smaller = layout.clone();
    smaller["children"][0]["scale"] = json!(0.2);
    reject_binding(smaller, forms.clone(), "requires an incircle")?;

    // Same triangle, but the first pair now includes the fixed chord.
    let mut reordered = layout.clone();
    reordered["relations"][0]["cell"]["walls"] = json!([[0, 1], [1, 0], [0, 0]]);
    reject_binding(
        reordered,
        forms,
        "requires two adjacent walls on a diameter",
    )?;

    let outside = json!({"a":{"cell_tip":{"north":[0.8,0.8,0]}}});
    reject_binding(layout, outside, "tip outside upper half-disc")
}

#[test]
fn arc_motion_requires_a_direct_pin_and_one_motion_per_seat() -> Result<()> {
    let plan: Composition = serde_json::from_value(json!({"rail":{"sweep":197}}))?;
    let layout: Value = serde_json::from_slice(&plan.select(1, Some(1))?.winner.config)?;
    let mut forms = json!({"a":{"to":["b"]},"b":{"along_arc":{"start":[0.02,0]}}});
    let mut orbit = layout.clone();
    orbit["children"][0]["orbit_speed"] = json!(0.05);
    reject_binding(orbit, forms.clone(), "requires a direct drawing mount")?;

    let mut other = layout.clone();
    other["rings"] = json!([layout["rings"][0], layout["rings"][0]]);
    other["children"][0]["parent"] = json!("meridian");
    reject_binding(other, forms.clone(), "requires a direct drawing mount")?;

    forms["a"]["offsets"] = json!({"start":[0,0,0,0]});
    reject_binding(layout, forms, "conflicting motion for start")
}

fn reject_reversal(config: &[u8], forms: Value, at: f64, reason: &str) -> Result<()> {
    let mut scene = Scene::from_formation(&Formation::parse(config)?);
    let graph = json!({"initial":"a","seconds":1,"redirect":"target","forms":forms});
    scene.set_forms(serde_json::from_value(graph)?)?;
    scene.select_form("b")?;
    scene.advance(at);
    let before = scene.pose().clone();
    let err = scene.select_form("c").unwrap_err();
    assert!(err.to_string().contains("at reversal"), "{err:#}");
    assert_eq!(err.root_cause().to_string(), reason);
    assert_eq!(scene.pose(), &before);
    assert_eq!(scene.form_target(), Some("b"));
    Ok(())
}

#[test]
fn inherited_velocity_cannot_reverse_a_cell_through_the_chord() -> Result<()> {
    let plan: Composition = serde_json::from_value(json!({"split":{}}))?;
    let sample = plan.select(15, Some(0))?.winner;
    // Hold x fixed so only the height has a turning point.
    let forms = json!({
        "a":{"cell_tip":{"north":[0,0.8,0]},"to":["b"]},
        "b":{"cell_tip":{"north":[0,0.01,0]},"to":["c"]},
        "c":{"cell_tip":{"north":[0,0.02,0]}}
    });
    reject_reversal(&sample.config, forms, 0.8, "inverted cell")
}

#[test]
fn inherited_velocity_cannot_leave_an_open_arc_between_samples() -> Result<()> {
    let plan: Composition = serde_json::from_value(json!({"rail":{"sweep":197}}))?;
    let sample = plan.select(1, Some(1))?.winner;
    // Travel dips to -0.000032 at 0.026 s, then returns above zero by 1/24 s.
    let forms = json!({
        "a":{"along_arc":{"start":[0.1,0]},"to":["b"]},
        "b":{"to":["c"]},
        "c":{"along_arc":{"start":[0.07,0]}}
    });
    reject_reversal(&sample.config, forms, 0.98, "off arc")
}

#[test]
fn moving_cell_keeps_its_dial_tangent_to_all_three_walls() -> Result<()> {
    let plan: Composition =
        serde_json::from_value(json!({"split":{"north":"insert","south":"insert"}}))?;
    let sample = plan.select(15, Some(0))?.winner;
    let mut scene = Scene::from_formation(&Formation::parse(&sample.config)?);
    let base = scene.pose().clone();
    scene.set_forms(serde_json::from_value(json!({
        "initial":"rest","seconds":1.5,"redirect":"target","forms":{
            "rest":{"to":["rise"]},
            "rise":{"cell_tip":{"north":[0.,0.50,30]},"to":["fan"]},
            "fan":{"cell_tip":{"north":[-0.52,0.85,-42]},"to":["lean"]},
            "lean":{}
        }
    }))?)?;
    scene.select_form("rise")?;
    scene.advance(0.75);
    let midway = scene.pose().clone();
    scene.select_form("fan")?;
    assert_eq!(&midway, scene.pose());
    for _ in 0..36 {
        scene.advance(1. / 24.);
        let pose = scene.pose();
        let Some(rig::Motif::Drawing(drawing)) = pose.motifs().next() else {
            panic!()
        };
        let rig::Shape::Fold(points) = &drawing.paths[0].shape else {
            panic!()
        };
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| bevy::math::Vec2::from(points[i]));
        assert_eq!(pose.satellites[1], base.satellites[1]);
        for (i, corners) in [[a, b, c], [c, d, a]].into_iter().enumerate() {
            let plate = pose.satellites[i];
            for j in 0..3 {
                let p = corners[j];
                let q = corners[(j + 1) % 3];
                let gap = (q - p).normalize().perp_dot(p - plate.center.truncate());
                assert!((gap - plate.radius).abs() < 1e-5);
            }
        }
        assert_eq!(pose.instances, base.instances);
    }
    assert!(midway.satellites[0].radius < 0.31);
    let dial = scene.pose().satellites[0];
    assert!(dial.center.x < -0.15 && dial.rotation.mul_vec3([0., 0., 1.].into()).z < 0.9);
    scene.select_form("lean")?;
    scene.advance(1.5);
    assert_eq!(&base, scene.pose());
    Ok(())
}

#[test]
fn seeded_bridges_replay_as_edges_between_existing_mounts() -> Result<()> {
    let sample = draw::select(54, Playback::Static, Some(6))?.winner;
    let formation = Formation::parse(&sample.config)?;
    let mut degrees = vec![0; formation.children().len()];
    for [from, to] in formation.link_seats() {
        degrees[from.unwrap()] += 1;
        degrees[to.unwrap()] += 1;
    }
    assert_eq!(degrees, [2, 2, 1, 3, 2]);
    for (seed, index) in [(265, 2), (44, 4), (14, 2)] {
        let sample = draw::select(seed, Playback::Static, Some(index))?.winner;
        let pose = sample.wire.initial_pose();
        assert!(pose.routes().any(|(_, route)| match route {
            rig::Route::Beam { branches, .. } => matches!(seed, 265 | 14) && !branches.is_empty(),
            rig::Route::Arc { .. } => seed == 44,
            _ => false,
        }));
    }
    Ok(())
}

#[test]
fn rerouting_one_socket_preserves_the_track_and_both_subarrays() -> Result<()> {
    let sample = draw::select(320, Playback::Static, Some(0))?.winner;
    let mut input = json!(sample.composition);
    let mut original: Value = serde_json::from_slice(&sample.config)?;
    input["rail"]["links"][3]["from"] = json!("relay");
    let plan: Composition = serde_json::from_value(input)?;
    let result = plan.select(320, Some(0))?.winner;
    original["links"][3]["from"] = json!("relay");
    assert_eq!(serde_json::from_slice::<Value>(&result.config)?, original);
    let redirected = result.wire.initial_pose();
    let link = redirected.links().nth(3).unwrap();
    assert_eq!(link.start, redirected.satellites[2]);
    assert_eq!(link.end, redirected.satellites[3]);
    assert_eq!(redirected.satellites, sample.wire.initial_pose().satellites);
    Ok(())
}

#[test]
fn imprints_share_the_drawing_but_nested_orbits_still_need_space() -> Result<()> {
    let orbit = |seat: Value| json!({"orbit":{"mirror":true,"seats":vec![seat;5]}});
    let select =
        |plan: Value| serde_json::from_value::<Composition>(plan)?.select(2072005, Some(2));
    let base = orbit(json!("insert"));
    let error = select(orbit(base.clone())).err().unwrap();
    let reason = error.to_string();
    assert!(reason.contains("at 0/0: 12.") && reason.ends_with(" < 48 px"));
    let before = select(base)?.winner.wire.initial_pose();
    let mut plan = orbit(json!({"imprint":{"sectors":5}}));
    let sample = select(plan.clone())?.winner;
    let pose = Formation::parse(&sample.config)?.initial_pose();
    assert_eq!(pose.satellites, before.satellites);
    assert!(pose.links().eq(before.links()));
    assert_eq!(pose.instances.len(), 5);
    for (_, child) in &pose.instances {
        assert!(child.satellites.is_empty());
        let Some(rig::Motif::Drawing(d)) = child.motifs().next() else {
            unreachable!()
        };
        // The five largest off-centre circles contain smaller marks.
        let mut rims: Vec<_> = d
            .regions
            .iter()
            .map(|r| &r.outer)
            .filter(|r| r.x[0] != 0. || r.y[0] != 0.)
            .map(|r| r.radius[0])
            .collect();
        rims.sort_by(|a, b| b.total_cmp(a));
        assert_eq!(rims.iter().take_while(|&&r| r == rims[0]).count(), 5);
        assert!(rims.len() > 5);
    }
    plan["orbit"]["seats"][0]["imprint"]["gap"] = 2.into();
    let edit = select(plan)?.winner.wire.initial_pose();
    let wire = sample.wire.initial_pose();
    assert_ne!(edit.instances[0], wire.instances[0]);
    assert_eq!(edit.instances[1..], wire.instances[1..]);
    Ok(())
}

#[test]
fn a_plate_can_inherit_the_cell_below_instance_size_or_ask_for_more_room() -> Result<()> {
    let sample = draw::sample_for(42, Playback::Static)?;
    assert_eq!(sample.index, 2);
    let north = "node1/north/ink";
    let region = |path| sample.regions.iter().find(|r| r.path == path).unwrap();
    assert_eq!(region(north).selected, "inherit");
    assert!(region(north).budget_px < 48.);
    let star = region("node1/north/ink/1");
    assert_eq!(star.selected, "star");
    let tiny = region("node1/south/ink/0/0");
    assert!(tiny.budget_px < 8. && tiny.budget_strokes.unwrap() > 0);
    assert_eq!(tiny.available, ["stop"]);
    let before: Value = serde_json::from_slice(&sample.config)?;
    let cell = &before["formations"]["node1"];
    assert!(cell["formations"].is_null());
    let ink = &cell["children"][0]["etch"];
    assert_eq!(ink.as_array().unwrap().len(), 2);
    assert!(ink[0]["shape"]["fold"].is_array() && ink[1]["shape"]["star"].is_object());
    // Each stroke disappears at 8 px in its own region, measured on the same plate.
    assert_eq!(ink[0]["min_radius_px"], 8.0);
    let star_scale = f64::from(star.budget_px / region(north).budget_px);
    let cutoff = ink[1]["min_radius_px"].as_f64().unwrap();
    assert!((cutoff * star_scale - 8.).abs() < 1e-5);

    let mut plan = json!(sample.composition);
    let mut edit = |value| -> Result<draw::Sample> {
        plan["group"]["seats"][1]["split"]["north"] = value;
        Ok(serde_json::from_value::<Composition>(plan.clone())?
            .select(42, Some(2))?
            .winner)
    };
    let reduced = edit(json!({"etch":{"budget":1}}))?;
    let mut expected = before.clone();
    expected["formations"]["node1"]["children"][0]["etch"] = json!([ink[0]]);
    assert_eq!(serde_json::from_slice::<Value>(&reduced.config)?, expected);
    assert!(reduced.regions.iter().any(|r| r.path == "node1/north/ink/1"
        && r.budget_strokes == Some(0)
        && r.available == ["stop"]
        && r.budget_px > 8.));
    assert_eq!(
        edit(json!({"etch":{"budget":0}}))?.config,
        edit(json!("blank"))?.config
    );

    let enlarged = edit(json!("insert"))?;
    let after: Value = serde_json::from_slice(&enlarged.config)?;
    assert!(enlarged.adjustments[0].contains("try node1/tip"));
    assert_nested_visible(&enlarged.wire.initial_pose(), 1);
    assert_eq!(after["links"], before["links"]);
    assert_eq!(after["children"], before["children"]);
    for id in ["node0", "node2"] {
        assert_eq!(after["formations"][id], before["formations"][id]);
    }
    assert_eq!(
        after["formations"]["node1"]["children"][1],
        cell["children"][1]
    );
    Ok(())
}

#[test]
fn etch_budgets_are_local_and_never_fill_an_open_plate() -> Result<()> {
    let sample = draw::sample_for(80, Playback::Static)?;
    assert!(
        sample
            .regions
            .iter()
            .any(|r| r.path == "start/ink/0/0" && r.selected == "turn")
    );
    let mut plan = json!(sample.composition);
    let original: Value = serde_json::from_slice(&sample.config)?;
    for budget in [2, 3, 12] {
        plan["rail"]["start"]["etch"]["budget"] = budget.into();
        let rebuilt = serde_json::from_value::<Composition>(plan.clone())?
            .select(80, Some(2))?
            .winner;
        let current: Value = serde_json::from_slice(&rebuilt.config)?;
        let paths = current["children"][0]["etch"].as_array().unwrap();
        assert_eq!(paths.len(), budget.min(5));
        assert_eq!(current["children"][2], original["children"][2]);
        assert_eq!(paths[0], original["children"][0]["etch"][0]);
        if budget == 12 {
            assert_eq!(rebuilt.config, sample.config);
        }
    }
    let root: Composition = serde_json::from_value(json!({"etch":{"budget":12}}))?;
    let error = root.select(80, Some(2)).err().unwrap();
    assert_eq!(error.to_string(), "etch requires a parent seat");
    let mut invalid = original;
    invalid["children"][0]["face"] = json!({"annulus":{"inner":0.3}});
    assert!(serde_json::from_value::<Formation>(invalid).is_err());
    Ok(())
}

#[test]
fn a_shared_radial_vertex_refits_only_the_adjacent_arm_and_cell() -> Result<()> {
    let mut input = json!({"radial":{"hole":0.22,"rim":[1,0.94,0.84,1,0.86],"sectors":[
        {"arm":{"mirror":true,"seat":{"imprint":{"sectors":5}}}},
        {"tile":["insert",null]},
        {"pack":["insert",null]},
        {"arm":{"mirror":false,"seat":"insert"}},
        null
    ]}});
    let build = |plan: &Value| -> Result<Pose> {
        let plan: Composition = serde_json::from_value(plan.clone())?;
        Ok(plan.select(2072005, Some(2))?.winner.wire.initial_pose())
    };
    let before = build(&input)?;
    input["radial"]["rim"][1] = 0.64.into();
    let after = build(&input)?;
    assert_eq!(before.instances.len(), 4);
    assert_eq!(before.instances[1..], after.instances[1..]);
    let disc = |pose: &Pose, id: &str| pose.satellites[pose.formation.seat_index(id).unwrap()];
    for id in ["0", "left0", "right0", "2", "3"] {
        assert_ne!(disc(&before, id), disc(&after, id), "{id}");
    }
    let outer = disc(&after, "0");
    assert!(outer.radius < disc(&before, "0").radius);
    let axis = outer.center.normalize();
    assert!(axis.cross(disc(&before, "0").center).length() > 0.01);
    let left = disc(&after, "left0").center;
    let right = disc(&after, "right0").center;
    assert!((2. * axis.dot(left) * axis - left).distance(right) < 1e-6);
    for id in ["4", "5", "6", "left6"] {
        assert_eq!(disc(&before, id), disc(&after, id), "{id}");
    }
    assert_eq!(
        before
            .links()
            .zip(after.links())
            .filter(|(a, b)| a != b)
            .count(),
        4
    );
    let [a, b] = ["4", "5"].map(|id| disc(&after, id));
    assert!((a.center.distance(b.center) - a.radius - b.radius).abs() < 1e-6);
    input["radial"]["sectors"][0]["arm"]["mirror"] = false.into();
    let single = build(&input)?;
    assert!(single.formation.seat_index("right0").is_none());
    assert_eq!(single.links().len(), after.links().len() - 2);
    for seat in single.formation.children() {
        assert_eq!(disc(&single, &seat.id), disc(&after, &seat.id));
    }
    Ok(())
}

#[test]
fn mixed_sectors_grow_and_stop_at_their_own_projected_sizes() -> Result<()> {
    let sample = |seed| draw::select(seed, Playback::Static, Some(0));
    let a = sample(12)?.winner;
    let b = draw::sample_for(18, Playback::Static)?;
    assert_eq!(b.index, 0);
    let nested = draw::select(216, Playback::Static, Some(0))?.winner;
    assert!(json!(&nested.composition)["split"]["north"]["radial"].is_object());
    let pose = a.wire.initial_pose();
    assert_eq!(pose.links().len(), 8);
    assert_eq!(pose.formation.relations().len(), 2);
    assert!(matches!(
        pose.instances[1].1.formation.relations(),
        [Relation::OnArc { .. }]
    ));
    assert!(b.adjustments[0].starts_with("6:"));
    assert_eq!(sample(12)?.winner.config, a.config);
    for (seed, saved) in [(216, &nested), (18, &b), (12, &a)] {
        let plan: Composition = serde_json::from_value(json!(&saved.composition))?;
        assert_eq!(
            plan.select(seed, Some(saved.index))?.winner.config,
            saved.config
        );
        let score = Formation::parse(&saved.config)?;
        inspect(&score).unwrap();
        assert_eq!(Scene::from_formation(&score).pose(), &score.initial_pose());
    }
    let mut plan = json!(b.composition);
    let seats = &mut plan["radial"]["sectors"];
    assert!(seats[2]["tile"][0]["imprint"].is_object());
    assert_eq!(seats[3]["tile"][0], seats[2]["tile"][0]);
    plan["radial"]["rim"][3] = json!(0.776);
    plan["radial"]["rim"][4] = json!(0.6384);
    let locked: Composition = serde_json::from_value(plan)?;
    let err = locked.select(18, Some(0)).err().unwrap();
    assert!(err.to_string().contains("at 6: 45."));
    Ok(())
}

fn drawing(pose: &Pose) -> &rig::Drawing {
    let Some(rig::Motif::Drawing(d)) = pose.motifs().next() else {
        panic!()
    };
    d
}

fn engraving_count(d: &rig::Drawing) -> usize {
    d.paths.iter().filter(|p| d.engraving(p).is_some()).count()
}

#[test]
fn a_frieze_reserves_only_its_own_arc_before_dressing() -> Result<()> {
    let select = |request: Value, emphasis| -> Result<draw::Sample> {
        let plan: Composition = serde_json::from_value(json!({"radial":{
            "hole":0.21, "rim":[1.,0.98,0.97,0.94,1.], "sectors":[
                {"frieze":{"ornament":request,"seat":"insert"}},
                {"pack":["blank",null]}, null, {"frieze":{"seat":"blank"}}, null
            ]
        }}))?;
        Ok(plan.select_with(15, Some(0), Some(emphasis))?.winner)
    };
    let build = |request| select(request, draw::Emphasis::Echo);
    let bare = build(Value::Null)?;
    let rest = bare.wire.initial_pose();
    // Trace keeps the neighboring pack rim alongside the new script arc.
    let rim = drawing(&rest).paths.iter().find(|p| p.engrave).unwrap();
    let traced = select(json!("script"), draw::Emphasis::Trace)?;
    let pose = Formation::parse(&traced.config)?.initial_pose();
    let traced = drawing(&pose);
    assert!(traced.edging.is_some());
    assert!(traced.paths.contains(rim));
    assert_eq!(engraving_count(traced), 2);

    let short = build(json!({"stars":40}))?;
    assert_eq!(short.config, bare.config);
    assert!(short.adjustments[0].contains("below detail budget"));
    assert!(
        build(json!({"braid":0}))
            .err()
            .unwrap()
            .to_string()
            .contains("positive repeat count")
    );
    let narrow: Composition = serde_json::from_value(json!({"radial":{
        "hole":0.8, "rim":[1.,1.,1.],
        "sectors":[{"frieze":{"ornament":"script","seat":"blank"}},null,null]
    }}))?;
    let strip = narrow.select(15, Some(0))?.winner;
    assert!(strip.adjustments[0].contains("too narrow"));
    let plate = strip.wire.initial_pose().satellites[0];
    let reach = plate.center.truncate().length();
    assert!(reach - plate.radius >= 0.8);
    assert!(reach + plate.radius <= 1.);
    let narrow_pose = Formation::parse(&strip.config)?.initial_pose();
    assert_eq!(engraving_count(drawing(&narrow_pose)), 0);

    for request in [json!("script"), json!({"stars":3}), json!({"braid":4})] {
        let sample = build(request.clone())?;
        let wire = sample.wire.initial_pose();
        let full = Formation::parse(&sample.config)?.initial_pose();
        let plate = wire.satellites[0];
        assert!(plate.center.truncate().length() - plate.radius >= 0.21);
        assert!(plate.radius < rest.satellites[0].radius);
        assert!(plate.center.length() < rest.satellites[0].center.length());
        assert_eq!(wire.satellites[1..], rest.satellites[1..]);
        assert_eq!(wire.satellites, full.satellites);
        assert_eq!(drawing(&wire).paths.len(), drawing(&rest).paths.len());
        assert_eq!(drawing(&wire).regions, drawing(&rest).regions);
        let d = drawing(&full);
        assert!(d.edging.is_none());
        assert!(d.paths.contains(rim));
        let engraved = engraving_count(d);
        if request == "script" {
            assert_eq!(engraved, 1);
            assert_eq!(d.paths.len(), drawing(&wire).paths.len());
        } else if request.get("stars").is_some() {
            assert_eq!(engraved, 3);
            for p in d.paths.iter().filter(|p| d.engraving(p).is_some()) {
                let rig::Shape::Star { center, .. } = p.shape else {
                    panic!()
                };
                assert!(
                    Vec2::from(center).distance(plate.center.truncate())
                        > plate.radius + p.scale[0]
                );
            }
        } else {
            assert_eq!(
                d.paths.last().unwrap().weave.as_ref().unwrap().with,
                d.paths.len() - 2
            );
        }
    }
    Ok(())
}

#[test]
fn undersized_frieze_reports_its_local_fallback() -> Result<()> {
    let sample = draw::sample_for(2089003, Playback::Static)?;
    assert_eq!(sample.index, 1);
    let mount = sample.regions.iter().find(|r| r.path == "6").unwrap();
    assert_eq!(mount.selected, "mixed");
    assert!(mount.available.contains(&"mixed"));
    assert!(!mount.available.contains(&"frieze"));
    let mut fallback = sample
        .adjustments
        .iter()
        .filter(|s| s.starts_with("6: frieze"));
    let reason = fallback.next().unwrap();
    assert!(reason.contains("below detail budget") && reason.contains("mixed"));
    assert!(fallback.next().is_none());
    Ok(())
}

#[test]
fn ornament_led_draws_replay_at_the_root_and_on_a_nested_plate() -> Result<()> {
    for (seed, variant, path, engraved) in [
        (20, 1, "", 5),
        (31, 1, "", 9),
        (35, 4, "", 0),
        (40, 5, "4", 5),
    ] {
        let sample = draw::select(seed, Playback::Static, Some(variant))?.winner;
        let region = sample.regions.iter().find(|r| r.path == path).unwrap();
        assert_eq!(region.selected, "frieze");
        assert!(region.available.contains(&"frieze"));
        let formation = Formation::parse(&sample.config)?;
        let root = formation.initial_pose();
        let local = if path.is_empty() {
            assert_eq!(
                draw::sample_for(seed, Playback::Static)?.config,
                sample.config
            );
            &root
        } else {
            let seat = root.formation.seat_index(path).unwrap();
            &root.instances.iter().find(|(i, _)| *i == seat).unwrap().1
        };
        let d = drawing(local);
        assert_eq!(engraving_count(d), engraved, "{seed}/{variant}");
        let plan: Composition = serde_json::from_value(json!(sample.composition))?;
        assert_eq!(
            plan.select(seed, Some(variant))?.winner.config,
            sample.config
        );
        inspect(&formation).unwrap();
    }
    Ok(())
}

#[test]
fn mixed_gap_follows_two_seats_and_reuses_the_tiled_wall() -> Result<()> {
    let sample = draw::select(2077001, Playback::Static, Some(0))?.winner;
    let mut input = json!(&sample.composition);
    let build = |input: &Value| -> Result<Pose> {
        let plan: Composition = serde_json::from_value(input.clone())?;
        Ok(plan.select(2077001, Some(0))?.winner.wire.initial_pose())
    };
    assert_eq!(build(&input)?, sample.wire.initial_pose());
    // Reuse the original six vertices for the two-circle contact regression.
    input["radial"]["rim"] = json!([0.6528, 0.7776, 0.71360004, 0.8976, 0.62880003, 0.9408]);
    let full = build(&input)?;
    input["radial"]["gaps"] = false.into();
    let bare = build(&input)?;
    assert_eq!(full.satellites, bare.satellites);
    assert_eq!(full.instances, bare.instances);
    assert!(full.links().eq(bare.links()));
    let old = drawing(&bare);
    let new = drawing(&full);
    assert!(new.paths.starts_with(&old.paths));
    // Seam zero is the shared spoke of the last tile and the first arm.
    // Its two incircles touch opposite sides of the very same segment.
    let rig::Shape::Fold(spoke) = &old.paths[0].shape else {
        panic!()
    };
    let rig::Shape::Fold(border) = &new.paths[old.paths.len() + 2].shape else {
        panic!()
    };
    let regions = &new.regions[old.regions.len()..];
    for (k, sign) in [(0, -1.), (1, 1.)] {
        let rim = &regions[k].outer;
        let p = Vec2::new(rim.x[0], rim.y[0]);
        // Both circles lie on the outer side of the common tangent.
        // Each contact must land on the segment, not its extension.
        for (edge, side) in [(spoke, sign), (border, -1.)] {
            let start = Vec2::from(edge[0]);
            let span = Vec2::from(edge[1]) - start;
            let axis = span.normalize();
            let along = axis.dot(p - start);
            assert!(along > 0. && along < span.length());
            assert!((axis.perp_dot(p - start) - side * rim.radius[0]).abs() < 1e-6);
        }
    }
    input["radial"]["gaps"] = true.into();
    input["radial"]["rim"][1] = 0.45.into();
    let edited = build(&input)?;
    let after = &drawing(&edited).regions[old.regions.len()..];
    assert_eq!(regions.len(), after.len() + 2);
    assert_ne!(regions[0], after[0]);
    assert!(after.ends_with(&regions[regions.len() - 4..]));
    Ok(())
}

#[test]
fn inversion_preserves_contacts_and_turns_the_hole_into_the_outer_arc() -> Result<()> {
    let source = open_band()?;
    let mut input = json!(source.composition);
    let original = source.wire.initial_pose();
    for pair in input["band"]["seats"].as_array_mut().unwrap() {
        if let Some(slots) = pair.as_array_mut() {
            slots.reverse();
        }
    }
    input["band"]["seats"][0][1] = json!({"split":{}});
    for pole in [Vec2::ZERO, Vec2::new(0.018, 0.014)] {
        input["band"]["inversion"] = json!({"pole":pole.to_array(), "radius":0.42});
        let plan: Composition = serde_json::from_value(input.clone())?;
        let sample = plan.select(218, Some(2))?.winner;
        let pose = sample.wire.initial_pose();
        assert_eq!(pose.instances.len(), 7);
        assert_eq!(pose.satellites.len(), 14);
        assert!(pose.formation.seat_index("12").is_none());
        for [a, b] in pose.satellites.as_chunks::<2>().0 {
            assert!(a.radius < b.radius);
            assert!((a.center.distance(b.center) - a.radius - b.radius).abs() < 1e-6);
        }
        // The split diameter points at the mapped rim point of seat 1.
        let back = |v: Vec2| pole + (v - pole) * (0.42_f32.powi(2) / v.distance_squared(pole));
        let rig::Shape::Fold(diameter) = &drawing(&pose.instances[0].1).paths[1].shape else {
            panic!()
        };
        let old = original.satellites[1];
        let center = old.center.truncate();
        let tip = back(center + center.normalize() * old.radius);
        let axis = (tip - pose.satellites[1].center.truncate()).normalize();
        assert!(axis.distance(diameter[1].into()) < 1e-5);

        for (old, new) in original.satellites.iter().zip(&pose.satellites) {
            for dir in [Vec2::X, Vec2::Y, -Vec2::X] {
                let point = back(new.center.truncate() + dir * new.radius);
                assert!((point.distance(old.center.truncate()) - old.radius).abs() < 1e-6);
            }
        }
        let mut arcs = 0;
        assert_eq!(drawing(&original).paths.len(), drawing(&pose).paths.len());
        for (old, path) in drawing(&original).paths.iter().zip(&drawing(&pose).paths) {
            let (rig::Shape::Fold(edge), rig::Shape::Fold(points)) = (&old.shape, &path.shape)
            else {
                panic!()
            };
            let [a, b] = [edge[0], edge[1]].map(Vec2::from);
            assert!(back(points[0].into()).distance(a) < 1e-6);
            assert!(back((*points.last().unwrap()).into()).distance(b) < 1e-6);
            let axis = (b - a).normalize();
            for &point in points {
                let v = Vec2::from(point);
                assert!(v.length() <= 1.);
                assert!(axis.perp_dot(back(v) - a).abs() < 1e-5);
            }
            if a.length().max(b.length()) < 0.24 {
                assert!(points.len() > 2);
                arcs += 1;
            }
        }
        assert_eq!(arcs, 8);
    }
    Ok(())
}

#[test]
fn inversion_checks_arc_interiors_and_excludes_the_pole_before_projection() -> Result<()> {
    let source = open_band()?;
    let mut input = json!(source.composition);
    let first = source.wire.initial_pose().satellites[0];
    let pole = first.center.truncate() + first.radius * Vec2::X;
    // R² / 0.235 fits at every vertex, but exceeds one at the edge midpoint.
    for (pole, radius, reason) in [
        ([0., 0.], 0.48, "outside unit disc"),
        ([0.045, 0.035], 0.40, "outside unit disc"),
        (pole.to_array(), 0.42, "inside the hole"),
        ([0., 0.], 0., "degenerate inversion radius"),
        ([0., 0.], 0.42, "no room for requested layer at 0:"),
    ] {
        input["band"]["inversion"] = json!({"pole":pole,"radius":radius});
        let plan: Composition = serde_json::from_value(input.clone())?;
        let err = plan.select(218, Some(2)).err().unwrap();
        assert!(err.to_string().contains(reason), "{err}");
    }

    // The pole is only 0.00001611 from the actual hole edge of sector 6.
    // Its rotated endpoints put the radius limit just below 0.003551326.
    let near = |radius: f32| -> Result<Pose> {
        let plan: Composition = serde_json::from_value(json!({"band":{
            "hole":0.235, "rim":vec![0.9;8], "tiled":false,
            "seats":[["blank","blank"],null,null,null,null,null,null,null],
            "inversion":{"pole":[0.009139369,-0.2169031],"radius":radius}
        }}))?;
        Ok(plan.select(218, Some(2))?.winner.wire.initial_pose())
    };
    for radius in [0.003_553_589, 0.003551326] {
        let err = near(radius).unwrap_err().to_string();
        assert!(err.contains("inverted boundary outside unit disc"), "{err}");
    }
    let inside = near(0.0035513)?;
    let mut reach = 0.0_f64;
    for path in &drawing(&inside).paths {
        let rig::Shape::Fold(points) = &path.shape else {
            panic!()
        };
        for &pt in points {
            let r = Vec2::from(pt).as_dvec2().length();
            assert!(r <= 1., "outside unit disc: {r}");
            reach = reach.max(r);
        }
    }
    assert!(reach > 0.9999);
    Ok(())
}

#[test]
fn seeded_inversion_reaches_nested_bands_and_replays_after_expansion() -> Result<()> {
    let nested = draw::select(47, Playback::Static, Some(0))?.winner;
    assert!(json!(nested.composition)["split"]["south"]["band"]["inversion"].is_object());
    let sample = draw::select(381, Playback::Static, Some(0))?.winner;
    let plan: Composition = serde_json::from_value(json!(sample.composition))?;
    assert!(matches!(
        &plan,
        Composition::Band {
            tiled: true,
            inversion: Some(_),
            ..
        }
    ));
    assert!(sample.wire.relations().is_empty());
    assert!(
        sample
            .adjustments
            .iter()
            .any(|s| s.contains("inversion radius"))
    );
    assert_eq!(sample.wire.initial_pose().instances.len(), 4);
    assert_eq!(plan.select(381, Some(0))?.winner.config, sample.config);
    Ok(())
}
