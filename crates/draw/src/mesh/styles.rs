use super::*;
use crate::{POSTER_SIZE, Style, dress, studies};
use rig::{Phase, Rig};
use serde_json::Value;

fn study(name: &str) -> Value {
    studies()
        .unwrap()
        .into_iter()
        .find(|(key, _)| *key == name)
        .unwrap()
        .1
}

fn rig(score: &Value) -> Rig {
    Rig::with_formation(
        Phase::New,
        fixture_pack(&serde_json::to_vec(score).unwrap())
            .unwrap()
            .formation,
    )
}

#[test]
fn styles_swap_borders_and_axles_without_moving_paths() -> Result<()> {
    let mut batch = fixture_batch();
    for (name, score) in studies()? {
        let mut reference = None;
        for style in [Style::Frost, Style::Amber] {
            let mut dressed = score.clone();
            dress(&mut dressed, style)?;
            let pose = rig(&dressed).pose(2.75);
            let vertices = batch.build(&pose, POSTER_SIZE);
            let lines: Vec<_> = vertices
                .iter()
                .filter(|v| v.params[0] == 0.)
                .map(|v| v.clip)
                .collect();
            assert!(!lines.is_empty(), "{name}");
            if let Some(previous) = &reference {
                assert_eq!(previous, &lines, "{name}");
            } else {
                reference = Some(lines);
            }
            assert!(
                vertices
                    .iter()
                    .all(|v| !matches!(v.params[0], FLARE | CORONA))
            );
            let has = |key| sprite_params(&batch, key, 5.).is_some();
            let amber = style == Style::Amber;
            match name {
                "star" | "rose" => {
                    for key in RUNES {
                        assert_eq!(has(key), !amber);
                    }
                    assert_eq!(has("scroll"), amber);
                }
                "gears" => {
                    assert_eq!(has("wheel"), amber);
                    assert_eq!(has("corner"), !amber);
                }
                _ => (),
            }
        }
        if name == "gears" {
            let mut plain = score;
            plain["rings"][0]["motif"]["drawing"]["wireframe"] = false.into();
            batch.build(&rig(&plain).pose(2.75), POSTER_SIZE);
            assert!(sprite_params(&batch, "corner", 5.).is_some());
            assert!(sprite_params(&batch, "wheel", 5.).is_none());
        }
    }
    Ok(())
}

#[test]
fn nested_ink_respects_tooth_spacing_and_underpass_gap() -> Result<()> {
    let mut cluster = study("cluster");
    dress(&mut cluster, Style::Frost)?;
    let pose = rig(&cluster).pose(2.75);
    let mut batch = fixture_batch();
    let mut checked = Vec::new();
    for view in batch.views(&pose, POSTER_SIZE) {
        let Some(Motif::Drawing(d)) = view.pose.formation.motifs().next() else {
            continue;
        };
        let Some(path) = d.paths.first() else {
            continue;
        };
        let name = match path.shape {
            rig::Shape::Knot { .. } => "knot",
            rig::Shape::Gears { .. } => "gears",
            _ => continue,
        };
        checked.push(name);
        let mut large = study(name);
        dress(&mut large, Style::Frost)?;
        let widest = |v: &Vertex| (v.params[0] == 0.).then_some(v.params[1]);
        let full = fixture_batch()
            .build(&rig(&large).pose(2.75), POSTER_SIZE)
            .iter()
            .filter_map(widest)
            .fold(0., f32::max);
        // Paint only this local plane so neighbouring bridges cannot supply the width.
        batch.layers.iter_mut().for_each(Vec::clear);
        batch.paint(view, POSTER_SIZE);
        let small = batch
            .layers
            .iter()
            .flatten()
            .filter_map(widest)
            .fold(0., f32::max);
        assert!(small > 0. && small < full, "{name}: {small} vs {full}");
        if let rig::Shape::Knot { gap, .. } = path.shape {
            let pixels = view
                .camera
                .mounted(view.pose.rings[0])
                .pixel_radius(Vec2::from_array(POSTER_SIZE.map(|n| n as f32)));
            assert!((1.0..=gap * pixels * 0.6).contains(&small));
        }
    }
    checked.sort();
    assert_eq!(checked, ["gears", "knot"]);
    Ok(())
}

#[test]
fn dress_rotates_seals_and_lights_ink_during_bridge_sweep() -> Result<()> {
    let mut batch = fixture_batch();
    for (style, offset) in [(Style::Frost, 0), (Style::Amber, SEALS.len() / 2)] {
        let mut window = study("window");
        dress(&mut window, style)?;
        assert_eq!(
            window["rings"][0]["motif"]["drawing"]["regions"][0]["seals"],
            serde_json::json!(&SEALS[offset..offset + 5])
        );
        let mut cluster = study("cluster");
        dress(&mut cluster, style)?;
        let mut scene = rig(&cluster);
        scene.select(Phase::Quarter, 0.);
        let pose = scene.pose(1.6);
        assert!(pose.sweep > 0.);
        assert_eq!(pose.instances.len(), 4);
        for (_, local) in &pose.instances {
            assert_eq!(local.formation.style(), Some(style));
            assert!(
                matches!(local.formation.motifs().next(),Some(Motif::Drawing(d)) if !d.wireframe)
            );
        }
        assert!(
            pose.formation
                .children()
                .iter()
                .all(|c| c.seal.is_some() == c.instance.is_none())
        );
        assert!(
            pose.formation
                .children()
                .iter()
                .any(|c| c.id == "lower" && c.seal.as_deref() == Some(SEALS[offset]))
        );
        let vertices = batch.build(&pose, POSTER_SIZE);
        assert!(
            vertices
                .iter()
                .all(|v| !matches!(v.params[0], FLARE | CORONA))
        );
        for kind in [0., 5., INTAGLIO] {
            assert!(vertices.iter().any(|v| v.params[0] == kind
                && v.params[2] > 0.
                && v.params[3] == f32::from(style == Style::Amber)));
        }
        cluster.as_object_mut().unwrap().remove("style");
        let mut plain = rig(&cluster);
        plain.select(Phase::Quarter, 0.);
        assert!(
            batch
                .build(&plain.pose(1.6), POSTER_SIZE)
                .iter()
                .any(|v| v.params[0] == FLARE)
        );
    }
    Ok(())
}

#[test]
fn dimming_ink_leaves_the_plate_and_its_folding_light_independent() {
    let mut batch = fixture_batch();
    let mut config = study("star");
    config["style"] = "amber".into();
    config["children"] = serde_json::json!([{
        "id":"gem","parent":"base","scale":0.1,"offset":[0.7,0.,0.1],
        "face":"plate","focus":0.5
    }]);
    let mut draw = |intensity: f32, fold: f32| {
        let drawing = &mut config["rings"][0]["motif"]["drawing"];
        drawing["wireframe"] = false.into();
        drawing["intensity"] = intensity.into();
        config["children"][0]["fold_deg"] = fold.into();
        let vertices = batch.build(&rig(&config).pose(2.75), POSTER_SIZE);
        let find = |kind| *vertices.iter().find(|v| v.params[0] == kind).unwrap();
        (find(0.), find(PLATE), find(FLARE))
    };
    let (line, plate, light) = draw(1., 0.);
    let (dim, mask, lit) = draw(0.5, 0.);
    assert_eq!(dim.ink[0], 0.5 * line.ink[0]);
    assert_eq!(dim.params[2], 0.5 * line.params[2]);
    assert_eq!(plate.ink, mask.ink);
    assert_eq!(lit.ink, light.ink);
    let (_, _, folded) = draw(1., 80.);
    assert!(folded.ink[3] < light.ink[3]);
}
