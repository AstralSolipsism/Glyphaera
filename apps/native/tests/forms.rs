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
    asset["forms"]["lean"]["offsets"]["node0"][3] = json!(28);
    a.set_forms(serde_json::from_value(asset)?)?;
    let err = a
        .set_rotation(Some(serde_json::from_str(SPIN)?))
        .unwrap_err();
    assert!(err.to_string().contains("rotation in lean"));
    assert!(err.root_cause().to_string().contains("hides detail"));
    Ok(())
}
