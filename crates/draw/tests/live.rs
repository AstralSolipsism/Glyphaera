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
        s.set_forms(Forms::cast(&s.pose().formation)?)?;
        s.set_rotation(Some(Rotation {
            period: 6.,
            primary: 1,
            others: -1,
        }))?;
        s.select_form("rise")?;
        s.advance(0.5);
        Ok(s)
    };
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
