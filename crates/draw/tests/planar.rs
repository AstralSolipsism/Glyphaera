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
