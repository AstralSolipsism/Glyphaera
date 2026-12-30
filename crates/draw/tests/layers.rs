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
