use anyhow::Result;
use draw::{Composition, Formation, Playback, Pose, Scene, inspect};
use rig::Relation;
use serde_json::{Value, json};

#[test]
fn seeded_layers_replay_from_the_saved_choices() -> Result<()> {
    for seed in [15, 320, 227, 1] {
        let auto = draw::sample_for(seed, Playback::Static)?;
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
    let pair = pose(1)?;
    assert!(matches!(&pair.instances[..], [(0, a), (3, b)] if a.formation != b.formation));

    let nested = pose(227)?;
    let north = &nested.instances[0].1;
    assert!(split(&nested) && rail(north));
    assert!(matches!(&north.instances[..], [(2, a), (3, b)] if split(a) && split(b)));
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
