use anyhow::Result;
use draw::{DecisionLog, Formation, Playback, Scene, Source, Spatial, Spine};
use serde_json::{Value, json};

fn view(start: f32, end: f32) -> Spatial {
    Spatial {
        yaw_deg: [start, end],
        spine: None,
    }
}

#[test]
fn axial_rise_changes_the_support_graph_and_surface_normals() -> Result<()> {
    let make = |rise| -> Result<_> {
        let request = Spatial {
            spine: Some(Spine {
                count: 5,
                sweep_deg: 245.,
                rise,
                apex: 0.3,
                incline_deg: -18.,
            }),
            ..view(0., 38.)
        };
        let s = Source::Spatial(request).select(15, Some(0), None)?.winner;
        let saved = Formation::parse(&s.config)?;
        request.inspect(&saved)?;
        assert_eq!(
            s.wire.initial_pose().satellites,
            saved.initial_pose().satellites
        );
        Ok(saved)
    };
    let fan = make(0.)?;
    let coil = make(0.8)?;
    assert_eq!(fan.link_seats().nth(2), Some([Some(2), Some(3)]));
    assert_eq!(coil.link_seats().nth(2), Some([Some(0), Some(3)]));
    let a = &fan.initial_pose().satellites[3];
    let b = &coil.initial_pose().satellites[3];
    // The middle mount stays put, but the tangent and available room change.
    assert!(a.center.distance(b.center) < 1e-5);
    assert_ne!(a.rotation, b.rotation);
    assert_ne!(a.radius, b.radius);
    Ok(())
}

#[test]
fn only_requested_views_gate_a_static_pick() -> Result<()> {
    let seed = 2078006;
    let front = view(0., 0.);
    let turn = view(0., 38.);
    let s = Source::Spatial(front).select(seed, Some(2), None)?.winner;
    let saved = Formation::parse(&s.config)?;
    front.inspect(&saved)?;
    assert_eq!(
        turn.inspect(&saved).unwrap_err().to_string(),
        "reversed socket beam"
    );
    let mut log = DecisionLog::default();
    let rejected = Source::Spatial(turn).select(seed, Some(2), Some(&mut log));
    assert!(
        rejected
            .err()
            .unwrap()
            .to_string()
            .contains("reversed socket beam")
    );
    assert_eq!(log.winner, None);
    let report = serde_json::to_value(log)?;
    let attempts = report["attempts"].as_array().unwrap();
    assert_eq!(attempts.len(), 1);
    assert!(attempts[0]["conflict"]["yaw"].as_f64().unwrap() > 0.);
    Ok(())
}

#[test]
fn a_saved_side_view_keeps_its_raw_variant_and_clock() -> Result<()> {
    let request = view(38., 38.);
    let source = Source::Spatial(request);
    assert!(source.select_cast(2078001, None, None).is_err());
    let mut log = DecisionLog::default();
    let pick = source.select(2078001, None, Some(&mut log))?;
    assert_eq!(pick.trials.iter().filter(|t| t.is_ok()).count(), 3);
    assert_eq!(Some(pick.winner.index), log.winner);
    let exact = source.select(2078001, log.winner, None)?.winner;
    assert_eq!(exact.config, pick.winner.config);
    let saved = Formation::parse(&exact.config)?;
    assert_eq!(saved.playback(), Playback::Static);
    let mut scene = Scene::from_formation(&saved);
    assert!(!scene.is_animating());
    scene.advance(5.);
    assert_eq!(scene.pose().yaw, 38_f32.to_radians());
    assert_eq!(scene.pose(), &saved.initial_pose());
    assert!(
        Source::Spatial(view(0., f32::NAN))
            .select(0, None, None)
            .is_err()
    );
    assert!(source.select(0, Some(128), None).is_err());
    Ok(())
}

#[test]
fn turning_checks_interior_angles_and_keeps_physical_sockets() -> Result<()> {
    let sample = Source::Spatial(view(0., 38.))
        .select(2078000, Some(0), None)?
        .winner;
    let mut v: Value = serde_json::from_slice(&sample.config)?;
    let ring = v["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["face"]["annulus"].is_object())
        .unwrap()["id"]
        .clone();
    let link = v["links"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|e| e["to"] == ring)
        .unwrap();
    link["route"]["beam"]["rim"][1] = json!(0.5);
    let check =
        |v: &Value, range: Spatial| range.inspect(&Formation::parse(&serde_json::to_vec(v)?)?);
    assert_eq!(
        check(&v, view(0., 0.)).unwrap_err().to_string(),
        "socket inside bore"
    );

    // An isolated seat to the right fits both end frames and clips in transit.
    v["links"] = json!([]);
    v["children"] =
        json!([{"id":"side","parent":"base","offset":[1.66,0,0],"scale":0.1,"face":"plate"}]);
    for yaw in [-60., 60.] {
        check(&v, view(yaw, yaw))?;
    }
    assert_eq!(
        check(&v, view(60., -60.)).unwrap_err().to_string(),
        "clipped seat"
    );
    Ok(())
}

#[test]
fn cast_holds_only_obstructed_seats_and_rechecks_the_selected_interval() -> Result<()> {
    let turn = view(0., 38.);
    let sample = Source::Spatial(turn).select(2078001, Some(4), None)?.winner;
    let asset = Formation::parse(&sample.config)?;
    let mut front = view(0., 0.).scene(&asset)?;
    let front_cast = front.set_cast()?;
    let mut side = view(38., 38.).scene(&asset)?;
    assert!(side.set_forms(front_cast).is_err());
    assert_eq!(side.form_target(), None);
    let still = side.pose().clone();
    let fitted = side.set_cast()?;
    side.select_form("rise")?;
    side.advance(0.5);
    let now = side.pose().clone();
    assert_eq!(now.yaw, 38_f32.to_radians());
    assert_eq!(now.satellites[0], still.satellites[0]);
    assert_ne!(now.satellites, still.satellites);
    side.select_form("fan")?;
    assert_eq!(*side.pose(), now);
    let mut replay = view(38., 38.).scene(&asset)?;
    replay.set_forms(serde_json::from_slice(&serde_json::to_vec(&fitted)?)?)?;
    replay.select_form("rise")?;
    replay.advance(0.5);
    replay.select_form("fan")?;
    replay.advance(0.3);
    side.advance(0.3);
    assert_eq!(side.pose(), replay.pose());
    side.clear_forms();
    assert_eq!(*side.pose(), still);
    Ok(())
}

#[test]
fn a_plate_can_pass_through_the_bore_but_cannot_sweep_through_the_wall() -> Result<()> {
    let front = view(0., 0.);
    let sample = Source::Spatial(front)
        .select(2078000, Some(0), None)?
        .winner;
    let mut asset: Value = serde_json::from_slice(&sample.config)?;
    asset["links"] = json!([]);
    asset["children"] = json!([
        {"id":"outer","parent":"base","offset":[0,0,0],"scale":0.55,"face":{"annulus":{"inner":0.75}}},
        {"id":"inset","parent":"base","offset":[0,0,-0.3],"scale":0.18,"face":"plate"}
    ]);
    let mut scene = front.scene(&Formation::parse(&serde_json::to_vec(&asset)?)?)?;
    let graph = |x: f32| {
        serde_json::from_value(json!({
            "initial":"a","seconds":1.,"redirect":"target",
            "forms":{"a":{"to":["b"]},"b":{"offsets":{"inset":[x,0,0.6,0]}}}
        }))
    };
    scene.set_forms(graph(0.)?)?;
    scene.select_form("b")?;
    scene.advance(0.5);
    let before = scene.pose().clone();
    let err = scene.set_forms(graph(0.70)?).unwrap_err();
    let why = format!("{err:#}");
    assert!(
        why.contains("a -> b at 12/24") && why.contains("intersecting annulus"),
        "{why}"
    );
    assert_eq!(scene.pose(), &before);
    Ok(())
}
