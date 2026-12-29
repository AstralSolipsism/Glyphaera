use anyhow::Result;
use draw::{Formation, Playback, Scene, sample_for};
use serde_json::{Value, json};

const FIVE: &str = include_str!("../examples/five.json");
const SPIN: &str = include_str!("../examples/spin.json");

fn scene() -> Result<Scene> {
    Ok(Scene::from_formation(&Formation::parse(
        &sample_for(30, Playback::Static)?.config,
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
    let config = sample_for(31, Playback::Static)?.config;
    let mut scene = Scene::from_formation(&Formation::parse(&config)?);
    scene.set_forms(serde_json::from_str(FIVE)?)?;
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
