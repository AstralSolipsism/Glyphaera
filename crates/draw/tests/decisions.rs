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
fn failed_default_cast_reports_its_own_selection() -> Result<()> {
    let mut log = DecisionLog::default();
    FREE.cast(2078015, Some(1), Some(&mut log))?;
    let input = serde_json::from_value(json!({"split":{"tip":[0.95,0.85]}}))?;
    let error = Source::Plan(&input, None)
        .cast(15, None, Some(&mut log))
        .err()
        .unwrap();
    let report = json!(log);
    assert_eq!(report["seed"], 15);
    assert_eq!(log.winner, None);
    assert_eq!(report["attempts"][0]["rejection"], error.to_string());
    Ok(())
}

#[test]
fn default_cast_keeps_the_static_trials_and_updates_only_the_chosen_attempt() -> Result<()> {
    let mut log = DecisionLog::default();
    let still = FREE.select(2078015, None, Some(&mut log))?;
    let index = still.winner.index;
    let mut expected = json!(log);
    let exact = FREE.cast(2078015, Some(index), Some(&mut log))?;
    expected["attempts"][index] = json!(log)["attempts"][0].take();
    let cast = FREE.select_cast(2078015, None, Some(&mut log))?;
    assert_eq!(cast.trials, still.trials);
    assert_eq!(cast.winner.rejected, still.winner.rejected);
    assert!(cast.winner.config == exact.config);
    assert!(json!(log) == expected);
    Ok(())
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
fn directed_inputs_reserve_centers_on_the_original_variant_before_fitting() -> Result<()> {
    let intent = serde_json::from_value(json!({
        "eccentric": true, "multi_center": true, "intricate": true, "theme": "frost"
    }))?;
    let directed = Source::DirectV1(intent);
    for (seed, index) in [(2092403, 4), (2092402, 3), (2092404, 15), (12, 0)] {
        let variant = Some(index);
        let free = FREE.select(seed, variant, None)?.winner;
        let query = Source::Intent(intent).select(seed, variant, None);
        match seed {
            2092403 => assert!(
                query
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("intent mismatch: multi_center")
            ),
            12 => assert!(
                query
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("intent mismatch: eccentric")
            ),
            _ => assert_eq!(query?.winner.wire, free.wire),
        }
        let mut log = DecisionLog::default();
        let guided = directed.select(seed, variant, Some(&mut log))?.winner;
        let actual = guided.structure();
        assert!(actual.eccentric && actual.centers >= 2 && actual.depth >= 2);
        assert_eq!(guided.index, index);
        assert_ne!(guided.wire, free.wire);
        let log = json!(log);
        assert_eq!(log["source"]["direct_v1"], json!(intent));
        assert_eq!(log["attempts"].as_array().unwrap().len(), 1);
        let row = &log["attempts"][0];
        assert!(
            row["choices"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["source"] == "reserved")
        );
        assert_eq!(
            directed.select(seed, variant, None)?.winner.config,
            guided.config
        );
        assert_eq!(FREE.select(seed, variant, None)?.winner.config, free.config);
    }
    let rejected = one(directed, 2092405, 0);
    assert!(rejected["mismatch"].is_string());
    Ok(())
}

#[test]
fn a_single_structural_flag_changes_the_wire_but_a_theme_alone_does_not() -> Result<()> {
    let draw = |input| -> Result<_> {
        let source = Source::DirectV1(serde_json::from_value(input)?);
        Ok(source.select(2092403, Some(4), None)?.winner)
    };
    let free = FREE.select(2092403, Some(4), None)?.winner;
    let multi = draw(json!({"multi_center":true}))?;
    assert_eq!(multi.structure().centers, 2);
    assert_ne!(multi.wire, free.wire);
    let themed = draw(json!({"theme":"frost"}))?;
    assert_eq!(themed.wire, free.wire);
    assert_eq!(
        draw::Formation::parse(&themed.config)?.style(),
        Some(draw::Style::Frost)
    );
    assert_eq!(draw(json!({}))?.config, free.config);
    Ok(())
}

#[test]
fn eccentricity_moves_the_single_occupied_disc_in_a_group() -> Result<()> {
    for (off, radius) in [(true, 0.2), (false, 0.)] {
        let intent = serde_json::from_value(json!({"eccentric":off}))?;
        let sample = Source::DirectV1(intent).select(5, Some(5), None)?.winner;
        let structure = sample.structure();
        assert_eq!(structure.centers, 1);
        assert_eq!(structure.eccentric, off);
        let [x, y, _] = sample
            .wire
            .children()
            .iter()
            .find(|s| s.instance.is_some())
            .unwrap()
            .offset;
        assert!((x.hypot(y) - radius).abs() < 1e-5);
    }
    Ok(())
}

#[test]
fn a_directed_second_level_gets_a_fit_before_a_budget_stop() {
    let intent = serde_json::from_value(json!({"intricate":true})).unwrap();
    let row = one(Source::DirectV1(intent), 2078002, 3);
    let choice = at(&row["choices"], "2/north");
    assert!(choice["budget_px"].as_f64().unwrap() < 48.);
    assert_eq!(choice["source"], "reserved");
    let kept = at(&row["final"]["projection"]["seats"], "2/north");
    assert_eq!(kept["instance"], true);
    assert!(kept["px"].as_f64().unwrap() >= 48.);
    assert!(row["mismatch"].is_null());
}

#[test]
fn single_center_binds_both_seats_of_a_pair_and_keeps_the_inverted_focus() {
    let intent = serde_json::from_value(json!({"multi_center":false})).unwrap();
    for (seed, index, focus) in [(17, 4, "1"), (188, 4, "1"), (2078002, 3, "2")] {
        let row = one(Source::DirectV1(intent), seed, index);
        let choices = &row["choices"];
        assert_eq!(at(choices, focus)["selected"], "insert");
        assert!(
            choices
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["path"] == focus || s["selected"] == "blank")
        );
        assert!(row["final"]["structure"]["centers"].as_u64().unwrap() < 2);
        assert!(row["mismatch"].is_null());
    }
}

#[test]
fn a_flat_direction_stops_inherited_subdivision_without_losing_the_second_center() -> Result<()> {
    let intent = serde_json::from_value(json!({"intricate":false}))?;
    let flat = Source::DirectV1(intent).select(2, Some(15), None)?.winner;
    assert_eq!(flat.structure().depth, 1);
    assert_eq!(flat.structure().centers, 2);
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
    assert!((distance - 0.624).abs() < 0.001);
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
    assert_eq!(socket["conflict"]["link_index"], 4);
    assert_eq!(
        socket["conflict"]["link"],
        fitted["initial"]["plan"]["group"]["links"][4]
    );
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
    let old = &row["planning"].as_array().unwrap().last().unwrap()["allocation"]["radial"];
    let new = &fitted["radial"];
    assert_ne!(old["rim"], initial["radial"]["rim"]);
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
fn extra_depth_uses_the_carrier_without_spending_a_bridge_or_a_draw_stop() {
    let row = one(FREE, 2078001, 3);
    let path = "node0/relay/north";
    assert_eq!(at(&row["choices"], path)["source"], "below_minimum");
    assert_eq!(row["planning"][0]["request"]["path"], path);
    let kept = at(&row["final"]["projection"]["seats"], path);
    assert_eq!(kept["instance"], true);
    assert!(kept["px"].as_f64().unwrap() >= 48.);
    let original = &row["initial"]["plan"]["group"];
    let fitted = &row["fitted"]["plan"]["group"];
    assert_eq!(original["links"], fitted["links"]);
    assert_eq!(
        original["seats"][0]["rail"]["links"],
        fitted["seats"][0]["rail"]["links"]
    );
    assert_eq!(at(&row["choices"], "node1")["source"], "draw_stop");
    assert_eq!(fitted["seats"][1], "blank");
    assert_ne!(
        at(&row["initial"]["projection"]["seats"], "node0")["center_px"],
        at(&row["final"]["projection"]["seats"], "node0")["center_px"]
    );
}

fn shared_rim(hole: f32, arm: &str) -> Value {
    json!({"radial":{"hole":hole,"sectors":[
        {"frieze":{"seat":"blank"}},{"arm":{"mirror":false,"seat":arm}},
        null,{"pack":["blank",null]},{"arm":{"mirror":true,"seat":"blank"}}
    ]}})
}

#[test]
fn editing_reuses_seats_across_layout_passes() -> Result<()> {
    let check = |seed, index, first, next, visits: &[&str]| -> Result<()> {
        let first = serde_json::from_value(first)?;
        let next = serde_json::from_value(next)?;
        let mut scene = draw::Scene::editable(seed, index, &first)?;
        let roots: Vec<_> = visits.iter().copied().filter(|p| *p == "root").collect();
        for (plan, paths) in [(&first, roots.as_slice()), (&next, visits), (&next, &roots)] {
            scene.edit(plan)?;
            let editor = scene.editor().unwrap();
            assert_eq!(editor.visits(), paths, "{seed}/{index}");
            assert!(editor.sample().config == plan.select(seed, Some(index))?.winner.config);
        }
        Ok(())
    };
    let group = |seat| json!({"group":{"links":[],"seats":[seat,"blank","blank","blank"]}});
    check(
        2078006,
        2,
        group("blank"),
        group("insert"),
        &["root", "node0", "root", "node0"],
    )?;
    check(
        15,
        0,
        shared_rim(0.18, "blank"),
        shared_rim(0.18, "insert"),
        &["root", "2", "root", "0", "2"],
    )?;
    // A whole-branch hit must also keep the untouched grandchildren for a later edit.
    let nested = |seat| {
        json!({"split":{"tip":[-0.46,0.85],"north":{"rail":{}},
        "south":{"rail":{"start":{"rail":{"start":seat}}}}}})
    };
    check(
        15,
        0,
        nested(Value::Null),
        nested(json!("blank")),
        &["root", "south", "south/start", "south/start/start"].repeat(3),
    )
}

#[test]
fn shared_vertices_move_both_adjacent_joints_only_for_usable_ornaments() -> Result<()> {
    let mut plan = shared_rim(0.18, "blank");
    let sample = |input: &Value| -> Result<_> {
        let plan: Composition = serde_json::from_value(input.clone())?;
        Ok(plan.select(15, Some(0))?.winner)
    };
    let bare = sample(&plan)?;
    let rim = json!(bare.composition)["radial"]["rim"].take();
    plan["radial"]["sectors"][0]["frieze"]["ornament"] = json!({"stars":40});
    assert_eq!(sample(&plan)?.wire, bare.wire);
    plan["radial"]["sectors"][0]["frieze"]["ornament"] = json!({"stars":3});
    let marked = sample(&plan)?;
    let radial = &json!(marked.composition)["radial"];
    assert!(radial["sectors"][2].is_null());
    for i in 0..5 {
        assert_eq!(radial["rim"][i] != rim[i], i < 2);
    }
    let seat = |s: &draw::Sample, id: &str| {
        s.wire
            .children()
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .offset
    };
    for id in ["left2", "left8"] {
        assert_ne!(seat(&bare, id), seat(&marked, id));
    }
    assert_eq!(seat(&bare, "6"), seat(&marked, "6"));
    assert_eq!(
        bare.wire.initial_pose().links().len(),
        marked.wire.initial_pose().links().len()
    );
    plan["radial"]["rim"] = rim.clone();
    let locked = sample(&plan)?;
    assert_eq!(json!(locked.composition)["radial"]["rim"], rim);
    assert_eq!(seat(&bare, "left2"), seat(&locked, "left2"));
    Ok(())
}

#[test]
fn an_omitted_rim_can_grow_to_fit_a_required_arm() -> Result<()> {
    let wide: Composition = serde_json::from_value(shared_rim(0.75, "blank"))?;
    let sample = wide.select(15, Some(0))?.winner;
    let Some(Composition::Radial { rim, .. }) = sample.composition else {
        unreachable!()
    };
    assert!(rim.iter().all(|&r| r > 0.75 && r <= 1.));

    let mut input = shared_rim(0.38, "insert");
    let plan = serde_json::from_value(input.clone())?;
    let row = one(Source::Plan(&plan, None), 15, 0);
    assert!(
        at(&row["initial"]["projection"]["seats"], "2")["px"]
            .as_f64()
            .unwrap()
            < 48.
    );
    assert!(
        at(&row["final"]["projection"]["seats"], "2")["px"]
            .as_f64()
            .unwrap()
            >= 48.
    );
    input["radial"]["rim"] = row["initial"]["plan"]["radial"]["rim"].clone();
    let locked = serde_json::from_value(input)?;
    let failed = one(Source::Plan(&locked, None), 15, 0);
    assert_eq!(
        failed["adjustments"][0]["boundaries"][0]["boundary"],
        "locked_rim"
    );
    assert!(
        failed["rejection"]
            .as_str()
            .unwrap()
            .contains("no room for requested layer at 2")
    );
    Ok(())
}

#[test]
fn an_unaffordable_arm_exhausts_the_omitted_rim_on_fallback() -> Result<()> {
    let input = serde_json::from_value(shared_rim(0.55, "insert"))?;
    let row = one(Source::Plan(&input, None), 0, 0);
    assert!(row["planning"][0]["failure"].is_string());
    assert!(row["rejection"].is_string());
    let last = row["adjustments"].as_array().unwrap().last().unwrap();
    assert_eq!(last["boundaries"][0]["boundary"], "rim_limit");
    Ok(())
}

#[test]
fn equal_starting_discs_share_space_according_to_their_contents() -> Result<()> {
    let mut plan = json!({"group":{"seats":["blank","blank","blank","blank"],
        "links":[{"from":"node0","to":"node3","power":"always","route":{"beam":{"rim":[1,1],"gauge":0.035}}}]}});
    let mut radii = Vec::new();
    for content in [
        json!("blank"),
        json!({"etch":{"budget":12}}),
        json!("insert"),
        json!({"split":{"north":"insert","south":"blank"}}),
    ] {
        plan["group"]["seats"][0] = content;
        let input = serde_json::from_value(plan.clone())?;
        let row = one(Source::Plan(&input, None), 2078006, 2);
        let initial = at(&row["initial"]["projection"]["seats"], "node0");
        let installed = at(&row["final"]["projection"]["seats"], "node0");
        assert_eq!(
            row["fitted"]["plan"]["group"]["links"],
            plan["group"]["links"]
        );
        radii.push((initial["px"].clone(), installed["px"].as_f64().unwrap()));
    }
    assert!(
        radii
            .windows(2)
            .all(|w| w[0].0 == w[1].0 && w[0].1 < w[1].1)
    );
    Ok(())
}

#[test]
fn a_nested_frieze_reserves_room_on_its_parent_disc() -> Result<()> {
    let radius = |ornament: Value| -> Result<_> {
        let child = json!({"radial":{"hole":0.18, "rim":[0.9,0.9,0.9,0.9,0.9],
            "sectors":[{"frieze":{"seat":"blank","ornament":ornament}},null,null,null,null]}});
        let input: Composition = serde_json::from_value(json!({"group":{
            "links":[], "seats":[child,"blank","blank","blank"]
        }}))?;
        Ok(input.select(2078006, Some(2))?.winner.wire.children()[0].scale)
    };
    assert!(radius(json!({"stars":12}))? > radius(Value::Null)?);
    Ok(())
}

#[test]
fn a_failed_outline_trial_preserves_the_original_ring_bridge() -> Result<()> {
    let mut input = json!({"group":{"seats":["insert","blank","blank","blank","blank"],
        "links":[{"from":"meridian","to":"node0","power":"always","route":{"beam":{"gauge":0.035}}}]}});
    let plan = serde_json::from_value(input.clone())?;
    let row = one(Source::Plan(&plan, None), 358, 0);
    let reason = "invalid bridge endpoints or sweep";
    assert_eq!(row["planning"][0]["failure"], reason);
    assert!(row["planning"][0]["trial"].is_null());
    assert_eq!(row["variant"], 0);
    assert_eq!(row["fitted"]["plan"], input);
    let node = at(&row["final"]["projection"]["seats"], "node0");
    assert_eq!(node["instance"], true);

    input["group"]["links"][0]["from"] = json!("node8");
    let invalid = serde_json::from_value(input)?;
    let rejected = one(Source::Plan(&invalid, None), 358, 0);
    assert_eq!(rejected["rejection"], reason);
    assert!(rejected["initial"].is_null() && rejected["planning"].is_null());
    Ok(())
}

#[test]
fn a_degenerate_trial_strip_keeps_the_valid_initial_rim() -> Result<()> {
    let plan = serde_json::from_value(json!({"radial":{"hole":0.00002,
        "sectors":[{"frieze":{"seat":"blank"}},null,null,null,null]}}))?;
    let row = one(Source::Plan(&plan, None), 0, 0);
    assert_eq!(
        row["planning"][0]["failure"],
        "band requires a nondegenerate strip inside the unit disc"
    );
    assert_eq!(row["fitted"], row["initial"]);
    assert_eq!(row["final"]["projection"], row["initial"]["projection"]);
    Ok(())
}

#[test]
fn an_unaffordable_request_leaves_the_original_subtrees_free_to_share_space() {
    let row = one(FREE, 107, 3);
    assert_eq!(row["planning"][0]["request"]["path"], "node0/9");
    assert!(
        row["planning"][0]["failure"]
            .as_str()
            .unwrap()
            .contains("node0/9")
    );
    assert_eq!(row["planning"].as_array().unwrap().len(), 2);
    assert!(row["planning"][1]["failure"].is_null());
    let seats = &row["final"]["projection"]["seats"];
    assert_eq!(at(seats, "node0/9")["instance"], false);
    for id in ["node0/8", "node1/south"] {
        assert!(at(seats, id)["px"].as_f64().unwrap() >= 48.);
    }
    assert_eq!(
        row["initial"]["plan"]["group"]["links"],
        row["fitted"]["plan"]["group"]["links"]
    );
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
