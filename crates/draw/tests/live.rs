use anyhow::Result;
use draw::{Composition, Formation, Forms, Playback, Rotation, Scene, Source};
use serde_json::{Value, json};

fn cells(x: f32, chord: f32, linked: bool) -> Result<Composition> {
    let mut links = Vec::new();
    if linked {
        links.push(json!({"from":"north","to":"south","power":"always","route":{"beam":{"gauge":0.035,"rim":[1,1]}}}));
    }
    Ok(serde_json::from_value(
        json!({"split":{"tip":[x,0.85],"north":{"rail":{}},"south":{"rail":{"sweep":-245}}, "chord_deg":chord,"links":links}}),
    )?)
}

#[test]
fn cell_visits_follow_walls_and_bridge_endpoints() -> Result<()> {
    let mut live = Scene::editable(15, 0, &cells(-0.46, 0., false)?)?;
    for (x, angle, bridge, south) in [
        (0.36, 0., false, false),
        (0.36, 15., false, true),
        // Reuse the whole south rail, then change only its bridge endpoint.
        (-0.46, 15., false, false),
        (-0.46, 15., true, true),
        (0.36, 15., true, true),
    ] {
        let plan = cells(x, angle, bridge)?;
        live.edit(&plan)?;
        let editor = live.editor().unwrap();
        assert_eq!(
            editor.sample().config,
            plan.select(15, Some(0))?.winner.config
        );
        let visits = editor.visits();
        assert_eq!(
            visits.iter().any(|p| p.starts_with("south")),
            south,
            "{visits:?}"
        );
        assert!(visits.iter().any(|p| p == "north"));
        if bridge {
            assert!(
                !visits.iter().any(|p| p.starts_with("south/")),
                "{visits:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn north_edits_reuse_every_fitting_pass_of_the_south_rail() -> Result<()> {
    let plan = |x: f32| {
        serde_json::from_value::<Composition>(json!({"split": {
            "tip": [x, 0.85], "north": {"rail": {}},
            "south": {"rail": {"start": "insert", "end": "insert"}}
        }}))
    };
    let mut scene = Scene::editable(15, 0, &plan(-0.46)?)?;
    let visits = scene.editor().unwrap().visits();
    assert!(visits.iter().filter(|p| *p == "south").count() > 1);
    for x in [0.36, -0.46] {
        let next = plan(x)?;
        scene.edit(&next)?;
        let editor = scene.editor().unwrap();
        let visits = editor.visits();
        assert!(!visits.iter().any(|p| p.starts_with("south")), "{visits:?}");
        assert!(visits.iter().any(|p| p == "north"));
        assert_eq!(
            editor.sample().config,
            next.select(15, Some(0))?.winner.config
        );
    }
    Ok(())
}

#[test]
fn surviving_arms_keep_their_local_spin_and_flight_across_index_changes() -> Result<()> {
    let arms = |first: Value| {
        serde_json::from_value::<Composition>(json!({"orbit":{"seats":[first,"insert","insert"]}}))
    };
    let two = arms(Value::Null)?;
    let three = arms(json!("insert"))?;
    let open = || -> Result<_> {
        let mut s = Scene::editable(15, 0, &two)?;
        let mut forms = serde_json::to_value(Forms::cast(&s.pose().formation)?)?;
        forms["front_of"] = json!([["1", "2"]]);
        s.set_forms(serde_json::from_value(forms)?)?;
        s.set_rotation(Some(Rotation {
            period: 6.,
            primary: 1,
            others: -1,
        }))?;
        s.select_form("rise")?;
        s.advance(0.5);
        Ok(s)
    };
    let removed = serde_json::from_value(json!({"orbit":{"seats":["insert",null,"insert"]}}))?;
    let mut control = open()?;
    let mut scene = open()?;
    let mut replay = open()?;
    for plan in [&three, &two] {
        for s in [&mut scene, &mut replay] {
            s.edit(plan)?;
            assert_eq!(
                s.editor().unwrap().sample().config,
                plan.select(15, Some(0))?.winner.config
            );
            if let Some(i) = s.pose().formation.seat_index("0") {
                assert_eq!(
                    s.pose().satellites[i],
                    s.pose().formation.initial_pose().satellites[i]
                );
            }
        }
        for step in 0..=4 {
            for name in ["1", "2"] {
                let disc =
                    |s: &Scene| s.pose().satellites[s.pose().formation.seat_index(name).unwrap()];
                assert_eq!(disc(&scene), disc(&control));
            }
            assert_eq!(scene.pose(), replay.pose());
            if step == 2 && scene.form_target() == Some("rise") {
                for s in [&mut scene, &mut control, &mut replay] {
                    s.select_form("fan")?;
                }
            }
            if step == 1 {
                let previous = scene.pose().clone();
                assert!(scene.edit(&cells(0.95, 0., false)?).is_err());
                let error = scene.edit(&removed).unwrap_err();
                assert_eq!(error.to_string(), "missing layer endpoint");
                assert_eq!(scene.pose(), &previous);
            }
            for s in [&mut scene, &mut control, &mut replay] {
                s.advance(0.0625);
            }
        }
    }
    assert_eq!(scene.pose(), control.pose());
    Ok(())
}

#[test]
fn motion_reserves_the_same_variant_without_spending_links_or_freezing_a_carrier() -> Result<()> {
    let source = Source::Free(Playback::Static);
    for (seed, index) in [(2078015, 1), (2092400, 47)] {
        let still = source.select(seed, Some(index), None)?.winner;
        let planned = source.cast(seed, Some(index), None)?;
        let config = |s: &draw::Sample| serde_json::from_slice::<Value>(&s.config).unwrap();
        assert_eq!(planned.index, index);
        assert_eq!(config(&still)["links"], config(&planned)["links"]);
        assert_eq!(planned.structure().depth, still.structure().depth);
        let formation = Formation::parse(&planned.config)?;
        let mut scene = Scene::from_formation(&formation);
        scene.set_forms(Forms::cast(&formation)?)?;
        for (target, time, sign) in [("rise", 0.75, 1.), ("fan", 1.5, -1.)] {
            scene.select_form(target)?;
            scene.advance(time);
            for id in ["node0", "node2"] {
                let i = formation.seat_index(id).unwrap();
                let travel =
                    scene.pose().satellites[i].center.z - formation.children()[i].offset[2];
                assert!(
                    travel * sign > 0.02,
                    "{seed}/{index} {target} {id} {travel}"
                );
            }
        }
        if let Some(plan) = &still.composition {
            let locked = Source::Plan(plan, None).cast(seed, Some(index), None);
            assert!(locked.err().unwrap().to_string().contains("locked sweep"));
            let mut altered = plan.clone();
            let Composition::Group { mounts, .. } = &mut altered else {
                unreachable!()
            };
            let mut neighbor = mounts[4].unwrap();
            neighbor[0] += 0.04;
            mounts.fill(None);
            mounts[4] = Some(neighbor);
            let fixed = Source::Plan(&altered, None).cast(seed, Some(index), None)?;
            let other = Formation::parse(&fixed.config)?;
            assert_eq!(&other.children()[4].offset[..2], &neighbor[..2]);
            assert_ne!(other.children()[0].offset, formation.children()[0].offset);
            Scene::from_formation(&other).set_forms(Forms::cast(&other)?)?;
        }
    }
    Ok(())
}

#[test]
fn a_valid_still_that_would_send_the_running_tip_outside_its_cell_is_atomic() -> Result<()> {
    let plan = |x: f32| serde_json::from_value::<Composition>(json!({"split":{"tip":[x,0.85]}}));
    let mut scene = Scene::editable(15, 0, &plan(-0.46)?)?;
    scene.set_forms(Forms::cast(&scene.pose().formation)?)?;
    scene.select_form("rise")?;
    scene.advance(0.5);
    let before = scene.pose().clone();
    let other = plan(0.46)?;
    other.select(15, Some(0))?;
    let err = scene.edit(&other).unwrap_err();
    assert!(err.to_string().contains("edited tip"), "{err:#}");
    assert_eq!(&before, scene.pose());
    assert_eq!(
        scene.editor().unwrap().sample().config,
        plan(-0.46)?.select(15, Some(0))?.winner.config
    );
    scene.advance(0.125);
    assert_ne!(&before, scene.pose());
    Ok(())
}

#[test]
fn hinges_are_reserved_only_for_the_requested_cast() -> Result<()> {
    let source = Source::Free(Playback::Static);
    for (seed, i) in [(2078000, 3), (2078009, 0)] {
        let still = source.select(seed, Some(i), None)?.winner;
        let archive = Formation::parse(&still.config)?;
        assert!(Forms::cast(&archive).is_err());
        let moving = source.cast(seed, Some(i), None)?;
        assert_eq!(moving.distribution, still.distribution);
        let mut scene = Scene::from_formation(&Formation::parse(&moving.config)?);
        let before = scene.pose().satellites.clone();
        scene.set_forms(Forms::cast(&scene.pose().formation)?)?;
        scene.select_form("rise")?;
        scene.advance(0.75);
        assert_ne!(scene.pose().satellites, before);
        assert_eq!(
            source.select(seed, Some(i), None)?.winner.config,
            still.config
        );
    }
    Ok(())
}

#[test]
fn a_moving_plate_cannot_sweep_through_an_earlier_fixed_neighbor() -> Result<()> {
    let group = |plate: Value| {
        serde_json::from_value::<Composition>(json!({"group": {
            "seats":[null,plate,null],
            "links":[{"from":"node1","to":"node2","power":"always","bend":0.12}],
            "mounts":[[-0.5,0,0.25],[-0.08,0,0.2],[0.65,0,0.2]]
        }}))
    };
    let mut scene = Scene::editable(2078005, 2, &group(Value::Null)?)?;
    let plan = group(json!("insert"))?;
    scene.edit(&plan)?;
    assert_eq!(
        scene.editor().unwrap().visits(),
        &["root", "node1", "node2"]
    );
    let mut log = draw::DecisionLog::default();
    let err = Source::Plan(&plan, None)
        .cast(2078005, Some(2), Some(&mut log))
        .err()
        .unwrap();
    assert!(
        err.to_string().contains("node1/node0: locked sweep"),
        "{err:#}"
    );
    assert_eq!(json!(log)["attempts"][0]["rejection"], err.to_string());
    Ok(())
}

#[test]
fn cast_reopens_the_inner_rail_before_growing_its_carrier() -> Result<()> {
    let source = Source::Free(Playback::Static);
    let still = source.select(2078001, Some(1), None)?.winner;
    let adjusted = source.cast(2078001, Some(1), None)?;
    let sweep = |s: &draw::Sample| -> Result<f64> {
        let f: Value = serde_json::from_slice(&s.config)?;
        Ok(f["formations"]["node4"]["relations"][0]["on_arc"]["sweep"]
            .as_f64()
            .unwrap())
    };
    assert!(sweep(&adjusted)? < sweep(&still)?);
    Ok(())
}

#[test]
fn edited_rail_keeps_its_flight_on_the_new_arc() -> Result<()> {
    let rail = |sweep, seat: Value| {
        serde_json::from_value::<Composition>(json!({"rail":{
            "sweep":sweep,"start":seat,"links":[{"from":"start","to":"relay","power":"always","bend":0.12}]
        }}))
    };
    let mut live = Scene::editable(15, 0, &rail(197, Value::Null)?)?;
    live.edit(&rail(197, json!("insert"))?)?;
    assert_eq!(live.editor().unwrap().visits(), &["root", "start", "relay"]);
    let initial = live.pose().formation.clone();
    let next = rail(230, json!("insert"))?;
    let mut fresh =
        Scene::from_formation(&Formation::parse(&next.select(15, Some(0))?.winner.config)?);
    for s in [&mut live, &mut fresh] {
        s.set_forms(Forms::cast(&initial)?)?;
        s.select_form("rise")?;
        s.advance(0.5);
    }
    live.edit(&next)?;
    assert_eq!(live.pose(), fresh.pose());
    Ok(())
}
