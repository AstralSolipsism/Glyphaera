use anyhow::Result;
use draw::{Planar, PlanarPlan};
use serde_json::{Value, json};

#[test]
fn planar_selection_keeps_raw_addresses_and_the_first_three() -> Result<()> {
    let seeds = [2078000, 2078003, 2078008, 2078014];
    let target = [96, 72];
    let picks = seeds.map(|seed| Planar::select(seed, target, None, None).unwrap());
    // Two narrow cells fail before the first accepted raw index.
    assert!(picks[0].trials[..2].iter().all(Result::is_err));
    assert_eq!(picks[0].winner.index(), 2);
    assert!(Planar::select(seeds[0], target, Some(0), None).is_err());
    for (&seed, pick) in seeds.iter().zip(picks).rev() {
        assert_eq!(pick.trials.iter().filter(|t| t.is_ok()).count(), 3);
        let index = pick.winner.index();
        assert!(pick.trials[index].is_ok());
        let exact = Planar::select(seed, target, Some(index), None)?;
        let saved = serde_json::to_vec(&pick.winner)?;
        assert_eq!(serde_json::to_vec(&exact.winner)?, saved);
        assert_eq!(serde_json::to_vec(&Planar::parse(&saved)?)?, saved);
    }
    assert!(Planar::select(1, target, Some(128), None).is_err());
    Ok(())
}

#[test]
fn nested_rail_uses_the_inscribed_radius_without_side_view_refits() -> Result<()> {
    // OL-2101 recovered.json, with the two tips and sweep left to the key.
    let plan = serde_json::from_value(json!({"split":{"north":{"split":{"north":{"rail":{}}}}}}))?;
    let sample = Planar::select(15, [1344, 960], Some(0), Some(&plan))?;
    let sheet = serde_json::to_value(sample.winner)?;
    let layers = sheet["layers"].as_array().unwrap();
    assert!(layers[1..].iter().all(|layer| layer["cover"] == true));
    let rail = layers
        .iter()
        .find(|l| l["address"] == "north/north")
        .unwrap();
    assert!((rail["radius"].as_f64().unwrap() - 53.227).abs() < 0.001);
    assert!(
        layers
            .iter()
            .any(|l| l["address"] == "north/north/traveller" && l["radius"].as_f64().unwrap() < 5.)
    );
    // The same prescribed seats cannot hold their outlines at quarter size.
    assert!(Planar::select(15, [336, 240], Some(0), Some(&plan)).is_err());
    Ok(())
}

#[test]
fn print_size_controls_strokes_and_script_while_preserving_the_lobes() -> Result<()> {
    let render = |size| -> Result<Value> {
        let plan = PlanarPlan::Knot { knot: 5 };
        Ok(serde_json::to_value(
            Planar::select(2078008, size, Some(5), Some(&plan))?.winner,
        )?)
    };
    let large = render([1344, 960])?;
    let small = render([336, 240])?;
    let band = "/layers/0/drawing/paths/0";
    let path = |v: &Value| v.pointer(band).unwrap()["width"].as_f64().unwrap();
    assert_eq!(path(&large), 4. * path(&small));
    for (sheet, border) in [(&large, true), (&small, false)] {
        let eye = sheet["layers"].as_array().unwrap().last().unwrap();
        assert_eq!(eye["address"], "eye");
        assert_eq!(eye["drawing"]["border"], border);
        assert_eq!(sheet.pointer(band).unwrap()["shape"]["knot"]["lobes"], 5);
    }
    Ok(())
}

#[test]
fn shallow_knot_keeps_its_raw_index_and_rejects_the_old_closed_gap() -> Result<()> {
    let plan = PlanarPlan::Knot { knot: 31 };
    let print = Planar::select(2078012, [1344, 960], Some(5), Some(&plan))?.winner;
    assert_eq!(Planar::parse(&serde_json::to_vec(&print)?)?.index(), 5);
    assert!(Planar::select(2078012, [96, 72], Some(5), Some(&plan)).is_err());
    let mut sheet = serde_json::to_value(print)?;
    // The old 15.852 px cut puts a round tip only 5.84 px from the
    // other strand. The two half-widths alone take up 11.04 px.
    // A cut wider than a half-wave would swallow the next crossing.
    for gap in [0.035896737, 0.8] {
        sheet["layers"][0]["drawing"]["paths"][0]["shape"]["knot"]["gap"] = json!(gap);
        assert!(Planar::parse(&serde_json::to_vec(&sheet)?).is_err());
    }
    Ok(())
}

#[test]
fn underpasses_need_clearance_between_the_two_ink_edges() -> Result<()> {
    let cross = |end: [f32; 2], gap: f32, width: f32| {
        let mut under = json!({"shape":{"fold":[[-end[0],-end[1]],end]},"scale":1,"width":width});
        if gap > 0. {
            under["weave"] = json!({"with":0,"gap":gap});
        }
        let sheet = json!({"size":[256,256],"index":0,"style":"frost","layers":[{
            "address":"","center":[0,0],"radius":100,"cover":false,"drawing":{"paths":[
                {"shape":{"fold":[[-1,0],[1,0]]},"scale":1,"width":8}, under
            ]}
        }]});
        Planar::parse(&serde_json::to_vec(&sheet).unwrap())
    };
    // Two 4 px radii consume a 6 px setback. At a shallow crossing,
    // even 12 px measured along the strand leaves less than 6 px across it.
    assert!(cross([0., 1.], 0.06, 8.).is_err());
    assert!(cross([0., 1.], 1., 8.).is_err());
    cross([0., 1.], 0.12, 8.)?;
    assert!(cross([0.9, 0.4], 0.12, 8.).is_err());
    cross([0.9, 0.4], 0., 8.)?;
    cross([0., 1.], 0.08, 2.)?;
    assert!(cross([0., 1.], 0.08, 10.).is_err());
    Ok(())
}

#[test]
fn masks_and_crossings_are_local_to_the_saved_drawing() -> Result<()> {
    let line = json!({"shape":{"fold":[[-0.9,0],[0.9,0]]},"scale":1,"width":3,"behind":[0]});
    let cross = json!({"shape":{"fold":[[0.7,-0.6],[0.7,0.6]]},"scale":1,"width":3,"weave":{"with":0,"gap":0.06}});
    let drawing = json!({"paths":[line,cross],"regions":[{"outer":{"radius":0.56},
        "cut":{"radius":0.33},"reverse":true,"seals":["iris"]}]});
    // Only the painted geometry fits here. A full cover would clip its rim.
    let print = json!({"size":[480,480],"index":0,"style":"frost","layers":[
        {"address":"","center":[0,0],"radius":240,"cover":false,"drawing":drawing}
    ]});
    Planar::parse(&serde_json::to_vec(&print)?)?;
    for (field, value) in [
        ("/cover", json!(true)),
        ("/drawing/regions/0/outer/radius", json!(1.1)),
        ("/drawing/regions/0/cut/radius", json!(0.5)),
        ("/drawing/paths/0/width", json!(0)),
        ("/drawing/paths/0/behind/0", json!(1)),
        ("/drawing/paths/1/weave/with", json!(1)),
        ("/drawing/paths/1/weave/gap", json!(0.001)),
        ("/drawing/regions/0/seals/0", json!("wing")),
        ("/drawing/paths/0/scale", json!(2)),
    ] {
        let mut invalid = print.clone();
        *invalid["layers"][0].pointer_mut(field).unwrap() = value;
        assert!(
            Planar::parse(&serde_json::to_vec(&invalid)?).is_err(),
            "{field}"
        );
    }
    Ok(())
}

#[test]
fn a_flat_show_releases_from_the_moving_region_and_replays_without_spatial_mounts() -> Result<()> {
    use std::time::Duration;
    let mut print = Planar::select(2078000, [1344, 960], Some(0), None)?.winner;
    let bytes = serde_json::to_vec(&print)?;
    let centers = |p: &Planar| p.placements().map(|(_, pt, a)| (pt, a)).collect::<Vec<_>>();
    let still = centers(&print);
    let cast = print.set_cast()?;
    let mut replay = Planar::parse(&bytes)?;
    replay.set_forms(serde_json::from_slice(&serde_json::to_vec(&cast)?)?)?;
    let mut show: draw::Show = serde_json::from_value(json!({"cues":[
        {"when":{"event":"charge"},"target":"rise"},
        {"when":{"event":"release"},"target":"fan"},
        {"when":{"after_ms":2000},"target":"lean"}]}))?;
    assert!(!show.tick(&mut print, Duration::ZERO, Some("release"))?);
    show.tick(&mut print, Duration::ZERO, Some("charge"))?;
    show.tick(&mut print, Duration::from_millis(400), None)?;
    assert!(print.is_animating());
    let moving = centers(&print);
    assert_ne!(moving[1].0, still[1].0);
    assert_eq!(moving[0], still[0]);
    assert!(print.select_form("lean").is_err());
    show.tick(&mut print, Duration::ZERO, Some("release"))?;
    assert_eq!(centers(&print), moving);
    replay.select_form("rise")?;
    replay.advance(0.4);
    replay.select_form("fan")?;
    replay.advance(0.25);
    show.tick(&mut print, Duration::from_millis(250), None)?;
    assert_eq!(centers(&print), centers(&replay));
    show.tick(&mut print, Duration::from_secs(4), None)?;
    assert_eq!(centers(&print), still);
    assert!(!print.is_animating());
    assert_eq!(serde_json::to_vec(&print)?, bytes);
    Ok(())
}

#[test]
fn a_region_carries_its_children_and_rejects_only_reachable_bad_paths() -> Result<()> {
    let mut print = Planar::select(2078000, [1344, 960], Some(0), None)?.winner;
    let position =
        |p: &Planar, id: &str| p.placements().find(|(name, _, _)| *name == id).unwrap().1;
    let before = position(&print, "relay/eye");
    let mut graph = json!({"initial":"a","seconds":1.,"redirect":"target","forms":{
        "a":{"to":["b"]},"b":{"regions":{"relay":[8,-10,0,0]}},
        "unused":{"offsets":{"north":[0,0,0,90]}}
    }});
    print.set_forms(serde_json::from_value(graph.clone())?)?;
    print.select_form("b")?;
    print.advance(1.);
    let after = [before[0] + 8., before[1] - 10.];
    assert_eq!(position(&print, "relay/eye"), after);
    graph["forms"]["b"]["to"] = json!(["unused"]);
    assert!(
        print
            .set_forms(serde_json::from_value(graph.clone())?)
            .is_err()
    );
    // Move between the two horizontal margins via the short dimension.
    graph["forms"]["unused"] = json!({"regions":{"relay":[0,310,180,0]}});
    let error = print.set_forms(serde_json::from_value(graph)?).unwrap_err();
    assert!(format!("{error:#}").contains("b -> unused at"));
    assert_eq!(position(&print, "relay/eye"), after);
    let missing = json!({"initial":"a","seconds":1.,"redirect":"target","forms":{
        "a":{"arrive":{"missing":0.5}}
    }});
    let error = print
        .set_forms(serde_json::from_value(missing)?)
        .unwrap_err();
    assert!(error.to_string().contains("unknown layer missing"));
    let spin = draw::Rotation {
        period: 4.,
        primary: 1,
        others: 0,
    };
    print.set_rotation(Some(spin))?;
    print.advance(0.5);
    print.clear_forms()?;
    assert_eq!(print.form_target(), None);
    assert!(print.is_animating());
    print.advance(0.5);
    let rotated = position(&print, "relay/eye");
    assert!((rotated[0] + before[1]).abs() < 0.001 && (rotated[1] - before[0]).abs() < 0.001);
    print.set_rotation(Some(draw::Rotation {
        primary: 0,
        others: -1,
        ..spin
    }))?;
    print.advance(1.);
    assert_eq!(position(&print, "relay/eye"), before);
    print.set_rotation(None)?;
    assert!(!print.is_animating());
    Ok(())
}

#[test]
fn a_spinning_print_keeps_the_form_that_holds_its_cover_on_the_sheet() -> Result<()> {
    let line = json!({"paths":[{"shape":{"fold":[[-1,0],[1,0]]},"scale":1,"width":2}]});
    let sheet = json!({"size":[256,256],"index":0,"style":"frost","layers":[
        {"address":"","center":[0,0],"radius":100,"cover":false,"drawing":line},
        {"address":"tip","center":[95,95],"radius":12,"cover":true,"drawing":line}
    ]});
    let mut print = Planar::parse(&serde_json::to_vec(&sheet)?)?;
    print.set_forms(serde_json::from_value(json!({
        "initial":"in","seconds":1,"redirect":"target",
        "forms":{"in":{"regions":{"tip":[-40,-40,0,0]}}}
    }))?)?;
    print.set_rotation(Some(draw::Rotation {
        period: 8.,
        primary: 1,
        others: 0,
    }))?;
    print.advance(1.);
    // At 45° the original (95,95) would rotate past the 128 px half-height.
    let tip = |p: &Planar| p.placements().nth(1).unwrap().1;
    let before = tip(&print);
    assert!((before[1] - 77.782).abs() < 0.001);
    let error = print.clear_forms().unwrap_err();
    assert_eq!(error.root_cause().to_string(), "clipped cover at /tip");
    assert_eq!(print.form_target(), Some("in"));
    assert_eq!(tip(&print), before);
    print.advance(1.);
    assert!((tip(&print)[0] + 55.).abs() < 0.001);
    Ok(())
}
