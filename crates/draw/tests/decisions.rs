use anyhow::Result;
use draw::{Composition, DecisionLog, Playback, Source, explore_with_log, select};
use serde_json::{Value, json};

const FREE: Source = Source::Free(Playback::Static);

fn at<'a>(rows: &'a Value, path: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r["path"] == path)
        .unwrap()
}

fn one(source: Source, seed: u64, variant: usize) -> Value {
    let mut log = DecisionLog::default();
    let plain = source.select(seed, Some(variant), None);
    let traced = source.select(seed, Some(variant), Some(&mut log));
    assert_eq!(
        plain.map(|s| s.winner.config).map_err(|e| e.to_string()),
        traced.map(|s| s.winner.config).map_err(|e| e.to_string())
    );
    let mut rows = json!(log)["attempts"].take();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    rows[0].take()
}

#[test]
fn free_prefix_is_identical_in_isolation_and_in_reverse() -> Result<()> {
    let mut log = DecisionLog::default();
    for seed in (2078000..2078016).chain(2092400..2092406) {
        let plain = select(seed, Playback::Static, None)?;
        let traced = FREE.select(seed, None, Some(&mut log))?;
        assert_eq!(traced.winner.config, plain.winner.config);
        assert_eq!(traced.trials, plain.trials);
        let batch = json!(log);
        let page = explore_with_log(seed, 0, Some(&mut log))?;
        assert_eq!(json!(log), batch);
        assert_eq!(log.winner, Some(plain.winner.index));
        assert_eq!(page.initial, plain.winner.index);
        let rows = json!(log)["attempts"].take();
        assert_eq!(rows.as_array().unwrap().len(), plain.trials.len());
        for (index, trial) in plain.trials.iter().enumerate().rev() {
            let exact = FREE.select(seed, Some(index), Some(&mut log));
            assert_eq!(
                json!(log)["attempts"],
                json!([rows[index]]),
                "{seed}/{index}"
            );
            match trial {
                Ok(()) => {
                    let sample = page.samples.iter().find(|s| s.index == index).unwrap();
                    let replay = exact?.winner;
                    assert_eq!(sample.config, replay.config);
                    assert_eq!(sample.wire, replay.wire);
                    if let Some(plan) = &sample.composition {
                        let fixed = plan.select(seed, Some(index))?.winner;
                        assert_eq!(fixed.config, sample.config);
                    }
                    if index == plain.winner.index {
                        assert_eq!(sample.config, plain.winner.config);
                    }
                }
                Err(reason) => {
                    assert_eq!(&rows[index]["rejection"], reason);
                    assert_eq!(
                        exact.err().unwrap().to_string(),
                        format!("seed {seed} variant {index} rejected: {reason}")
                    );
                    assert!(rows[index]["final"].is_null());
                }
            }
        }
    }
    Ok(())
}

#[test]
fn same_variant_moves_the_beam_clear_without_losing_a_single_socket() -> Result<()> {
    let row = one(FREE, 2078006, 2);
    let sample = select(2078006, Playback::Static, Some(2))?.winner;
    let before = &row["initial"]["plan"]["group"];
    let saved: Value = serde_json::from_slice(&sample.config)?;
    assert_eq!(saved["links"], before["links"]);
    assert_eq!(
        saved["formations"]["node0"]["links"],
        before["seats"][0]["rail"]["links"]
    );
    assert_eq!(row["final"]["structure"]["depth"], 2);
    assert!(
        at(&row["final"]["projection"]["seats"], "node0/relay")["px"]
            .as_f64()
            .unwrap()
            >= 48.
    );
    assert_eq!(
        row["initial"]["plan"]["group"]["seats"],
        row["fitted"]["plan"]["group"]["seats"]
    );
    assert_ne!(row["initial"]["projection"], row["final"]["projection"]);
    assert_eq!(row["fitted"]["projection"], row["final"]["projection"]);
    assert!(row["rejection"].is_null());
    draw::inspect(&draw::Formation::parse(&sample.config)?).unwrap();
    assert_eq!(
        sample
            .composition
            .unwrap()
            .select(2078006, Some(2))?
            .winner
            .config,
        sample.config
    );
    Ok(())
}

#[test]
fn pinned_endpoints_leave_only_the_carrier_free() -> Result<()> {
    let mut input = one(FREE, 2078006, 2)["initial"]["plan"].take();
    for (sign, radius) in [(1., 0.22), (-1., 0.18)] {
        input["group"]["mounts"] = json!([
            [-0.082, 0.028, 0.57],
            [-1.06 * sign, -0.3, radius],
            [0.97 * sign, -0.3, radius],
            [-0.7 * sign, 0.89, 0.13]
        ]);
        let locked = serde_json::from_value(input.clone())?;
        let failed = one(Source::Plan(&locked, None), 2078006, 2);
        assert_eq!(failed["rejection"], "bridge through center");
        assert_eq!(failed["placement"][0]["action"], "reset");
        input["group"]["mounts"][0] = Value::Null;
        let partial = serde_json::from_value(input.clone())?;
        let row = one(Source::Plan(&partial, None), 2078006, 2);
        assert_eq!(row["placement"][0]["reason"], "bridge through center");
        assert_eq!(row["final"]["structure"]["depth"], 2);
        let fixed = &row["fitted"]["plan"]["group"];
        assert_eq!(fixed["links"], row["initial"]["plan"]["group"]["links"]);
        for i in 1..4 {
            assert_eq!(
                fixed["mounts"][i],
                row["initial"]["plan"]["group"]["mounts"][i]
            );
        }
    }
    Ok(())
}

#[test]
fn the_arc_keeps_its_guide_when_clearing_the_frame() {
    let row = one(FREE, 2092402, 2);
    let steps = row["placement"].as_array().unwrap();
    assert!(steps.iter().any(|s| s["reason"] == "clipped bridge"));
    assert_eq!(steps.last().unwrap()["action"], "accept");
    assert_eq!(
        row["fitted"]["plan"]["group"]["links"],
        row["initial"]["plan"]["group"]["links"]
    );
    let node = at(&row["final"]["projection"]["seats"], "node6");
    assert_eq!(node["instance"], true);
    assert!(node["px"].as_f64().unwrap() >= 48.);
}

#[test]
fn first_conflict_names_the_real_insert_and_bridge() {
    let row = one(FREE, 2078006, 2);
    let first = &row["placement"][0];
    assert_eq!(first["reason"], "bridge through center");
    let hit = &first["conflict"];
    assert_eq!(hit["path"], "");
    assert_eq!(hit["link_index"], 0);
    assert_eq!(hit.get("branch"), Some(&Value::Null));
    assert_eq!(hit["link"]["from"], "node1");
    assert_eq!(hit["link"]["to"], "node2");
    assert_eq!(hit["seats"], json!(["node0/end"]));
    let distance = hit["distance_in_radii"].as_f64().unwrap();
    assert!((distance - 0.412).abs() < 0.001);
    assert!(distance < hit["protected_fraction"].as_f64().unwrap());
    assert!(hit.get("projection").is_none() && hit.get("phase").is_none());
    // A spur starting inside node1 hits that plate before the trunk is screened.
    let mut plan = row["initial"]["plan"].clone();
    plan["group"]["links"][0]["route"]["beam"] = json!({"branches":[{"at":0.01,"to":"node3"}]});
    let plan = serde_json::from_value(plan).unwrap();
    let spur = one(Source::Plan(&plan, None), 2078006, 2);
    assert_eq!(spur["conflict"]["branch"], 0);
    assert_eq!(spur["conflict"]["seats"], json!(["node1"]));
    // During closure the bridge and the obstructed plate are at different depths.
    let folded = one(Source::Free(Playback::Lunar), 1, 6);
    let hit = &folded["conflict"];
    assert_eq!(hit["seats"], json!(["node3"]));
    assert!((hit["distance_in_radii"].as_f64().unwrap() - 0.6796).abs() < 0.001);
    let fitted = one(FREE, 2078007, 3);
    let socket = fitted["placement"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["reason"] == "occluded socket beam")
        .unwrap();
    assert_eq!(socket["conflict"]["link_index"], 1);
    assert_eq!(socket["conflict"]["seats"], json!(["node0"]));
    for path in ["node0/10", "node0/12"] {
        let kept = at(&fitted["final"]["projection"]["seats"], path);
        assert_eq!(kept["instance"], true);
        assert!(kept["px"].as_f64().unwrap() >= 48.);
    }
}

#[test]
fn seeded_rim_can_lend_room_but_a_supplied_rim_stays_fixed() -> Result<()> {
    let row = one(FREE, 2078002, 1);
    let initial = &row["initial"]["plan"];
    let fitted = &row["fitted"]["plan"];
    let old = &initial["radial"];
    let new = &fitted["radial"];
    assert_eq!(old["sectors"], new["sectors"]);
    assert_eq!(old["hole"], new["hole"]);
    for i in 0..6 {
        assert_eq!(old["rim"][i] != new["rim"][i], i == 2 || i == 3);
    }
    assert!(
        at(&row["final"]["projection"]["seats"], "4")["px"]
            .as_f64()
            .unwrap()
            >= 48.
    );
    let locked = serde_json::from_value(initial.clone())?;
    let refused = one(Source::Plan(&locked, None), 2078002, 1);
    assert_eq!(refused["adjustments"][0]["action"], "reject");
    assert_eq!(refused["adjustments"][0]["path"], "4");
    Ok(())
}

#[test]
fn inherited_shortfall_reaches_the_south_wall_without_unlocking_the_north() {
    let row = one(FREE, 2092403, 4);
    let reserved = at(&row["choices"], "north/south");
    assert_eq!(reserved["source"], "reserved");
    assert!(reserved["draw_px"].is_null());
    assert!((reserved["budget_px"].as_f64().unwrap() - 51.45).abs() < 0.01);
    let step = &row["adjustments"][0];
    assert_eq!(step["path"], "north/south");
    assert!((step["px"].as_f64().unwrap() - 42.04).abs() < 0.01);
    assert_eq!(step["boundaries"][0]["boundary"], "inherited");
    assert_eq!(step["boundaries"][1]["boundary"], "bottom");
    assert_eq!(step["trial"], row["fitted"]);
    let before = &row["initial"];
    let after = &row["fitted"];
    let plan = &after["plan"]["split"];
    assert_eq!(plan["tip"], before["plan"]["split"]["tip"]);
    assert_eq!(plan["north"], before["plan"]["split"]["north"]);
    assert_eq!(plan["south"], "blank");
    assert!(plan["bottom"].is_array());
    let seats = &after["projection"]["seats"];
    for path in ["north", "north/north"] {
        assert_eq!(at(seats, path), at(&before["projection"]["seats"], path));
    }
    assert_eq!(at(seats, "north/south")["instance"], true);
    assert!(at(seats, "north/south")["px"].as_f64().unwrap() >= 48.);
    assert_eq!(row["final"]["projection"], after["projection"]);
    assert!(at(&row["choices"], "north/south/south")["withdrawn_by"].is_null());
}

#[test]
fn an_inherited_vertex_can_be_requested_from_either_parent() -> Result<()> {
    for (outer, inner, x, y) in [
        ("north", "south", 0.1, -0.72),
        ("south", "north", -0.1, -0.75),
    ] {
        let input = serde_json::from_value(json!({"split":{
            "bottom":[x,y],outer:{"inherit":{inner:{"inherit":{}}}}
        }}))?;
        let row = one(Source::Plan(&input, None), 46, 0);
        let path = format!("{outer}/{inner}");
        assert_eq!(row["adjustments"][0]["path"], path);
        assert!(row["adjustments"][0]["px"].as_f64().unwrap() < 48.);
        let split = &row["fitted"]["plan"]["split"];
        assert_eq!(split["bottom"], row["initial"]["plan"]["split"]["bottom"]);
        assert!(split["tip"].is_array());
        let seat = at(&row["final"]["projection"]["seats"], &path);
        assert_eq!(seat["instance"], true);
        assert!(seat["px"].as_f64().unwrap() >= 48.);
    }
    Ok(())
}

#[test]
fn withdrawn_choices_survive_and_replaying_the_input_cannot_silently_drop_them() -> Result<()> {
    let row = one(FREE, 2092403, 4);
    let fallback = one(FREE, 2078006, 70);
    let step = &fallback["adjustments"][5];
    assert_eq!(step["path"], "end/relay");
    assert_eq!(step["action"], "blank");
    assert!(step["removed"]["rail"].is_object());
    assert_eq!(fallback["fitted"], step["trial"]);
    for path in [
        "end/relay",
        "end/relay/end",
        "end/relay/relay",
        "end/relay/start",
    ] {
        assert_eq!(at(&fallback["choices"], path)["withdrawn_by"], "end/relay");
    }
    assert_eq!(
        at(&fallback["choices"], "end/start").get("withdrawn_by"),
        Some(&Value::Null)
    );
    assert_eq!(
        at(&fallback["fitted"]["projection"]["seats"], "end/relay")["instance"],
        false
    );
    let plan: Composition = serde_json::from_value(row["initial"]["plan"].clone())?;
    let fixed = one(Source::Plan(&plan, None), 2092403, 4);
    assert_eq!(fixed["adjustments"][0]["action"], "reject");
    assert_eq!(
        fixed["adjustments"][0]["boundaries"][1]["boundary"],
        "locked_tip"
    );
    assert_eq!(fixed["initial"], row["initial"]);
    assert!(fixed["fitted"].is_null() && fixed["final"].is_null());
    let early = one(FREE, 2092403, 0);
    let drawn = at(&early["choices"], "south/start");
    assert_eq!(drawn["source"], "draw_stop");
    assert_eq!(drawn["selected"], "etch");
    assert!((drawn["draw_px"].as_f64().unwrap() - 11.24).abs() < 0.01);
    Ok(())
}

#[test]
fn recovered_tip_and_late_pruning_have_separate_histories() -> Result<()> {
    let plan = serde_json::from_value(json!({"split":{"north":{"split":{"north":{"rail":{}}}}}}))?;
    let recovered = one(Source::Plan(&plan, None), 15, 0);
    let radius = |projection: &Value| {
        at(&projection["seats"], "north/north")["px"]
            .as_f64()
            .unwrap()
    };
    let steps = &recovered["adjustments"];
    assert!((radius(&recovered["initial"]["projection"]) - 46.23).abs() < 0.01);
    assert!((radius(&steps[0]["trial"]["projection"]) - 48.99).abs() < 0.01);
    for (step, px, x, y) in [
        (&steps[1], 44.12, 172.72, 51.75),
        (&steps[2], 52.24, 71.72, 102.33),
    ] {
        let sweep = &step["swept_trial"];
        let center = &at(&sweep["seats"], "north/north")["center_px"];
        assert!((radius(sweep) - px).abs() < 0.01);
        assert!((center[0].as_f64().unwrap() - x).abs() < 0.01);
        assert!((center[1].as_f64().unwrap() - y).abs() < 0.01);
    }
    assert_eq!(recovered["fitted"], steps[2]["trial"]);
    assert_eq!(
        recovered["fitted"]["projection"],
        recovered["final"]["projection"]
    );
    assert!((radius(&recovered["final"]["projection"]) - 61.46).abs() < 0.01);
    let moving = one(Source::Free(Playback::Lunar), 91, 0);
    assert_eq!(moving["rejection"], "clipped seat");
    let hit = &moving["conflict"];
    assert_eq!(hit["phase"], "Full");
    assert_eq!(hit["seats"], json!(["node5"]));
    let clipped = at(&hit["projection"]["seats"], "node5");
    assert!((clipped["px"].as_f64().unwrap() - 47.77).abs() < 0.01);
    assert_ne!(hit["projection"], moving["initial"]["projection"]);
    let old = one(FREE, 2078000, 1);
    assert!(old["fitted"].is_null());
    assert_eq!(old["pruned"][0]["path"], "node0/core");
    assert_eq!(
        at(&old["initial"]["projection"]["seats"], "node0/core")["instance"],
        true
    );
    assert_eq!(
        at(&old["final"]["projection"]["seats"], "node0/core")["instance"],
        false
    );
    Ok(())
}

#[test]
fn a_failed_side_trial_keeps_the_repaired_static_layout() {
    let row = one(FREE, 2078007, 4);
    let step = &row["adjustments"][0];
    assert_eq!(step["action"], "keep_static");
    assert_eq!(step["reason"], "occluded center");
    assert_eq!(step["conflict"]["seats"], json!(["node1", "node3"]));
    assert!(step["swept_trial"].is_null());
    assert_ne!(step["trial"]["plan"], row["fitted"]["plan"]);
    assert_eq!(row["placement"][0]["reason"], "occluded center");
    assert_eq!(row["placement"][0]["trial"], row["fitted"]["projection"]);
    assert_eq!(row["fitted"]["projection"], row["final"]["projection"]);
    assert!(row["rejection"].is_null());
}

#[test]
fn missing_mount_and_intent_mismatch_do_not_invent_a_projection_or_an_error() {
    let plan = Composition::Cluster {
        links: vec![
            json!({"from":"meridian","to":"node0","power":"always","route":{"beam":{"gauge":0.035}}}),
        ],
    };
    let missing = one(Source::Plan(&plan, None), 28, 2);
    assert_eq!(missing["rejection"], "missing cluster mount");
    assert_eq!(missing["conflict"]["rings"], json!(["base"]));
    assert!(missing["initial"].is_null());
    let group = Composition::Group {
        seats: vec![],
        links: vec![],
        mounts: vec![],
    };
    let count = one(Source::Plan(&group, None), 2078006, 2);
    assert_eq!(count["rejection"], "group seat count mismatch");
    assert_eq!(
        count["conflict"],
        json!({"path":"", "expected":4, "actual":0})
    );
    assert!(count["initial"].is_null());
    let intent = draw::Intent {
        multi_center: Some(true),
        ..Default::default()
    };
    let mismatch = one(Source::Intent(intent), 2092403, 4);
    assert_eq!(mismatch["mismatch"], "intent mismatch: multi_center");
    assert!(mismatch["rejection"].is_null());
    assert_eq!(mismatch["final"], one(FREE, 2092403, 4)["final"]);
}
