use anyhow::Result;
use draw::{Formation, Playback, Scene, candidates};
use serde_json::{Value, json};

const FIVE: &str = include_str!("../examples/five.json");
const SPIN: &str = include_str!("../examples/spin.json");

fn scene() -> Result<Scene> {
    Ok(Scene::from_formation(&Formation::parse(
        &candidates(30, Playback::Static).next().unwrap()?.config,
    )?))
}

#[test]
fn target_redirect_preserves_pose_and_rotation() -> Result<()> {
    let mut a = scene()?;
    a.set_forms(serde_json::from_str(FIVE)?)?;
    a.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    a.select_form("rise")?;
    a.advance(0.75);
    let midway = a.pose().clone();
    assert!(a.select_form("lean").is_err());
    a.select_form("fan")?;
    assert_eq!(&midway, a.pose());
    a.advance(1.);
    a.select_form("fan")?;
    a.advance(0.5);
    assert_ne!(midway.satellites[0].spin, a.pose().satellites[0].spin);
    a.set_rotation(None)?;
    assert!(!a.is_animating());
    let end = a.pose().clone();
    a.advance(1.);
    assert_eq!(&end, a.pose());
    assert!(a.select_form("rise").is_err());
    a.select_form("lean")?;
    Ok(())
}

#[test]
fn settled_redirect_and_reversal() -> Result<()> {
    let mut a = scene()?;
    a.set_forms(serde_json::from_str(include_str!("../examples/one.json"))?)?;
    assert_eq!(a.form_names().count(), 1);
    assert!(!a.is_animating());
    assert!(a.select_form("rise").is_err());
    a.set_forms(serde_json::from_str(include_str!("../examples/two.json"))?)?;
    let base = a.pose().clone();
    a.select_form("rise")?;
    a.advance(0.75);
    assert_ne!(&base, a.pose());
    a.select_form("rest")?;
    a.advance(1.5);
    assert_eq!(&base, a.pose());
    let mut asset: Value = serde_json::from_str(FIVE)?;
    asset["redirect"] = json!("settled");
    a.set_forms(serde_json::from_value(asset)?)?;
    a.select_form("rise")?;
    a.advance(0.75);
    assert!(a.select_form("fan").is_err());
    a.select_form("lean")?;
    a.advance(1.5);
    a.select_form("sink")?;
    Ok(())
}

#[test]
fn only_reachable_curves_are_screened() -> Result<()> {
    let mut a = scene()?;
    let mut asset = json!({"seconds":1,"redirect":"target","initial":"a","forms":{
 "a":{}, "b":{"offsets":{"node0":[0,0,0,360]}}}});
    a.set_forms(serde_json::from_value(asset.clone())?)?;
    asset["initial"] = json!("b");
    a.set_forms(serde_json::from_value(asset.clone())?)?;
    asset["forms"]["b"]["to"] = json!(["a"]);
    let err = a.set_forms(serde_json::from_value(asset)?).unwrap_err();
    assert!(err.to_string().contains("b -> a"), "{err:#}");
    assert_eq!(a.form_target(), Some("b"));
    Ok(())
}

#[test]
fn spin_can_fail_on_a_non_initial_form() -> Result<()> {
    let mut a = scene()?;
    let mut asset: Value = serde_json::from_str(FIVE)?;
    asset["forms"]["lean"]["offsets"]["node0"] = json!([0, 0, 0.12, 28]);
    a.set_forms(serde_json::from_value(asset)?)?;
    let err = a
        .set_rotation(Some(serde_json::from_str(SPIN)?))
        .unwrap_err();
    assert!(err.to_string().contains("rotation in lean"));
    assert!(err.root_cause().to_string().contains("hides detail"));
    Ok(())
}

#[test]
fn timed_loop_splits_long_frames() -> Result<()> {
    use std::time::Duration;
    let mut a = scene()?;
    a.set_forms(serde_json::from_str(FIVE)?)?;
    let mut show: draw::Show = serde_json::from_str(include_str!("../examples/ward.json"))?;
    show.tick(&mut a, Duration::from_millis(6750), None)?;
    let mut expected = scene()?;
    expected.set_forms(serde_json::from_str(FIVE)?)?;
    expected.select_form("rise")?;
    expected.advance(0.75);
    assert_eq!(a.pose(), expected.pose());
    assert_eq!(show.pending(), Some("rest"));
    assert!(!show.tick(&mut a, Duration::from_millis(1249), None)?);
    assert_eq!(a.form_target(), Some("rise"));
    assert!(show.tick(&mut a, Duration::from_millis(1), None)?);
    assert_eq!(a.form_target(), Some("rest"));
    Ok(())
}

#[test]
fn release_interrupts_only_after_charge() -> Result<()> {
    use std::time::Duration;
    let mut a = scene()?;
    a.set_forms(serde_json::from_str(FIVE)?)?;
    let mut show: draw::Show = serde_json::from_str(include_str!("../examples/cast.json"))?;
    show.tick(&mut a, Duration::ZERO, Some("release"))?;
    assert_eq!(a.form_target(), Some("rest"));
    show.tick(&mut a, Duration::ZERO, Some("charge"))?;
    assert!(!show.timed());
    let mut expected = scene()?;
    expected.set_forms(serde_json::from_str(FIVE)?)?;
    expected.select_form("rise")?;
    expected.advance(0.75);
    show.tick(&mut a, Duration::from_millis(750), Some("release"))?;
    assert_eq!(a.pose(), expected.pose());
    assert!(show.timed());
    assert_eq!(a.form_target(), Some("fan"));
    show.tick(&mut a, Duration::from_secs(2), None)?;
    assert_eq!(a.form_target(), Some("lean"));
    assert_eq!(show.pending(), None);
    Ok(())
}

#[test]
fn rejected_cue_keeps_rotation_running() -> Result<()> {
    use std::time::Duration;
    let mut a = scene()?;
    a.set_forms(serde_json::from_str(include_str!("../examples/one.json"))?)?;
    a.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    let mut expected = scene()?;
    expected.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    let mut show: draw::Show = serde_json::from_str(include_str!("../examples/ward.json"))?;
    assert!(show.tick(&mut a, Duration::from_secs(3), None).is_err());
    assert_eq!(show.pending(), None);
    expected.advance(3.);
    assert_eq!(a.pose(), expected.pose());
    assert!(!show.tick(&mut a, Duration::from_secs(1), None)?);
    expected.advance(1.);
    assert_eq!(a.pose(), expected.pose());
    Ok(())
}

#[test]
fn cast_keeps_the_focal_plate_above_the_flower() -> Result<()> {
    let config = candidates(31, Playback::Static).next().unwrap()?.config;
    let mut scene = Scene::from_formation(&Formation::parse(&config)?);
    let mut five: Value = serde_json::from_str(FIVE)?;
    five["front_of"] = json!([["node0", "node1"]]);
    let mut before = five.clone();
    before["forms"]["rest"] = json!({});
    let err = scene
        .set_forms(serde_json::from_value(before)?)
        .unwrap_err();
    assert_eq!(err.root_cause().to_string(), "intersecting plates");
    scene.set_forms(serde_json::from_value(five)?)?;
    scene.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    // Cover the interrupted cast, all settled edges and two late redirects.
    for (target, frames) in [
        ("rise", 18),
        ("fan", 36),
        ("lean", 36),
        ("sink", 36),
        ("rest", 36),
        ("lean", 36),
        ("sink", 36),
        ("rest", 36),
        ("rise", 36),
        ("rest", 36),
        ("rise", 36),
        ("fan", 36),
        ("lean", 36),
        ("sink", 36),
        ("rest", 36),
        // Release near the furthest rise control point.
        ("rise", 28),
        ("fan", 36),
        ("lean", 36),
        ("sink", 36),
        ("rest", 36),
        // Redirect late in fan starting from a settled rise.
        ("rise", 36),
        ("fan", 33),
        ("lean", 36),
    ] {
        scene.select_form(target)?;
        for frame in 0..=frames {
            if frame > 0 {
                scene.advance(1. / 24.);
            }
            // Both plates hinge about X. Spin leaves their depth spans unchanged.
            let [a, b] = [0, 1].map(|i| {
                let d = scene.pose().satellites[i];
                let reach = (d.point([0., d.radius].into()).z - d.center.z).abs();
                (d.center.z - reach, d.center.z + reach)
            });
            assert!(a.0 > b.1, "{target} frame {frame}: {a:?} vs {b:?}");
        }
    }
    Ok(())
}

const VESPER: &[u8] = include_bytes!("../examples/vesper.json");
const LIFT: &str = include_str!("../examples/lift.json");

#[test]
fn sockets_and_declared_layers_reject_broken_poses() -> Result<()> {
    let mut scene = Scene::from_formation(&Formation::parse(VESPER)?);
    scene.set_forms(serde_json::from_str(LIFT)?)?;
    let mut asset: Value = serde_json::from_str(LIFT)?;
    asset["forms"]["rest"]["to"] = json!([]);
    for (seat, offset, reason) in [
        ("key", json!([-0.35, 0.2, 0.32, 0]), "missing socket beam"),
        ("key", json!([-0.12, 0.08, 0., 0]), "occluded socket beam"),
        ("sun", json!([0, 0, 1e-6, 0]), "intersecting plates"),
        ("sun", json!([0, 0, 1e-6, 0.00001]), "intersecting plates"),
        ("sun", json!([0, 0, 0, 0]), "intersecting plates"),
        ("sun", json!([0, 0, -0.12, -20]), "intersecting plates"),
        ("sun", json!([0, 0, -0.25, 0]), "reversed plate order"),
    ] {
        let mut broken = asset.clone();
        broken["forms"]["rest"]["offsets"][seat] = offset;
        let err = scene
            .set_forms(serde_json::from_value(broken)?)
            .unwrap_err();
        assert_eq!(err.root_cause().to_string(), reason);
    }
    let mut config: Value = serde_json::from_slice(VESPER)?;
    config["links"][1]["power"] = json!({"lace":[false,true,false,false]});
    let mut inactive = Scene::from_formation(&Formation::parse(&serde_json::to_vec(&config)?)?);
    let err = inactive
        .set_forms(serde_json::from_value(asset.clone())?)
        .unwrap_err();
    assert_eq!(err.root_cause().to_string(), "missing socket beam");

    // No solid plate at the start can hide the reversed beam.
    config["links"][1]["power"] = json!("always");
    config["children"][0]["face"] = json!("glass");
    asset["front_of"] = json!([]);
    asset["forms"]["rest"]["offsets"]["key"] = json!([-0.26, 0.16, 0., 0]);
    let mut reversed = Scene::from_formation(&Formation::parse(&serde_json::to_vec(&config)?)?);
    let err = reversed
        .set_forms(serde_json::from_value(asset)?)
        .unwrap_err();
    assert_eq!(err.root_cause().to_string(), "reversed socket beam");
    Ok(())
}

#[test]
fn vesper_releases_with_inherited_velocity() -> Result<()> {
    let mut scene = Scene::from_formation(&Formation::parse(VESPER)?);
    scene.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    for frame in [18, 28, 36] {
        scene.set_forms(serde_json::from_str(LIFT)?)?;
        scene.select_form("rise")?;
        scene.advance(frame as f64 / 24.);
        scene.select_form("fan")?;
        for step in 0..84 {
            if step == 48 {
                scene.select_form("lean")?;
            }
            scene.advance(1. / 24.);
            let pose = scene.pose();
            let [sun, moon] = [0, 1].map(|i| pose.satellites[i]);
            let reach = |i: usize| {
                let d = pose.satellites[i];
                (d.point([0., d.radius].into()).z - d.center.z).abs()
            };
            assert!(sun.center.z - reach(0) > moon.center.z + reach(1));
            assert!(moon.center.z - reach(1) > pose.rings[0].center.z);
        }
    }
    Ok(())
}

#[test]
fn zenith_keeps_both_clearances_during_a_release() -> Result<()> {
    let score = Formation::parse(include_bytes!("../examples/zenith.json"))?;
    let graph = include_str!("../examples/ascend.json");
    let mut scene = Scene::from_formation(&score);
    scene.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    // Halfway, near the farthest inherited control point, and settled.
    for charge in [0.75, 1.15, 1.5] {
        scene.set_forms(serde_json::from_str(graph)?)?;
        scene.select_form("rise")?;
        scene.advance(charge);
        let folded = scene.pose().satellites[1];
        scene.select_form("fan")?;
        for step in 0..=84 {
            if step == 48 {
                scene.select_form("lean")?;
            }
            let pose = scene.pose();
            let root = pose.rings[0];
            let normal = root.rotation.mul_vec3([0., 0., 1.].into());
            let [dais, rose] = [0, 1].map(|i| {
                let d = pose.satellites[i];
                let height = normal.dot(d.center - root.center);
                let extent = normal.dot(d.point([0., d.radius].into()) - d.center).abs();
                (height - extent, height + extent)
            });
            assert!(dais.0 > 0. && rose.0 > dais.1);
            if step == 36 {
                assert!(pose.satellites[1].center.y - folded.center.y > 0.35);
            }
            scene.advance(1. / 24.);
        }
    }
    Ok(())
}

#[test]
fn a_good_still_cannot_win_with_an_invalid_flight() -> Result<()> {
    let forms: draw::Forms = serde_json::from_str(FIVE)?;
    let spin = serde_json::from_str(SPIN)?;
    let still = draw::sample_for(42, Playback::Static)?;
    let mut scene = Scene::from_formation(&Formation::parse(&still.config)?);
    let error = scene.set_forms(serde_json::from_str(FIVE)?).unwrap_err();
    assert_eq!(error.root_cause().to_string(), "occluded center");
    let cast = forms.compare(42, Some(spin))?;
    assert_eq!(
        cast.trials[still.index].as_ref().unwrap_err(),
        &format!("{error:#}")
    );
    assert_eq!(cast.trials.iter().flatten().count(), 3);
    assert!(
        cast.trials[cast.winner.index]
            .as_ref()
            .unwrap()
            .change
            .unwrap()
            > 0.
    );
    let mut selected = Scene::from_formation(&Formation::parse(&cast.winner.config)?);
    selected.set_forms(forms)?;
    selected.set_rotation(Some(spin))?;
    Ok(())
}
