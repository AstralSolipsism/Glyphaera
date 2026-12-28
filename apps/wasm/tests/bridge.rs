use draw::{Beat, Phase, Scene};
use serde_json::Value;
use wasm::Bridge;

#[test]
fn selection_while_priming() {
    let messages: Value =
        serde_json::from_str(include_str!("../../../web/contracts/bridge-v1.json")).unwrap();
    let poster = Scene::new(Phase::Quarter, 5.25).poster("r");
    let mut bridge = Bridge::prepare(&messages["prepare"].to_string(), &poster, "r").unwrap();
    let visible = bridge.scene.pose().clone();
    assert!(!bridge.receive(&messages["take"].to_string()));
    assert_eq!(
        serde_json::from_str::<Value>(&bridge.failed("context lost")).unwrap(),
        messages["failed"]
    );
    let mut select = messages["select"].clone();
    for (i, id) in ["01", "02", "01"].into_iter().enumerate() {
        select["id"] = id.into();
        select["seq"] = (i + 1).into();
        assert!(!bridge.receive(&select.to_string()));
        bridge.advance(5.);
    }
    assert_eq!(bridge.scene.pose(), &visible);
    assert_eq!(
        serde_json::from_str::<Value>(&bridge.first_frame()).unwrap(),
        messages["first"]
    );
    for (field, stale) in [("view", "narrow"), ("attempt", "retired")] {
        let mut take = messages["take"].clone();
        take[field] = stale.into();
        assert!(!bridge.receive(&take.to_string()));
    }
    bridge.advance(5.);
    assert_eq!(bridge.scene.pose(), &visible);
    assert!(bridge.receive(&messages["take"].to_string()));
    assert_eq!(bridge.scene.pose().target, Phase::New);
    assert_eq!(bridge.scene.pose().rings, visible.rings);
    bridge.advance(2.8);
    assert_eq!(bridge.scene.pose().beat, Beat::Open);
    assert!(bridge.receive(&messages["select"].to_string()));
    bridge.first_frame();
    assert!(!bridge.receive(&messages["take"].to_string()));
    let current = bridge.scene.pose().clone();
    for seq in [4_u64, 2, 9_007_199_254_740_992] {
        select["seq"] = seq.into();
        assert!(!bridge.receive(&select.to_string()));
    }
    assert_eq!(bridge.scene.pose(), &current);
    bridge.advance(3.7);
    assert_eq!(bridge.scene.pose().beat, Beat::Still);
    assert_eq!(bridge.scene.pose().moon, 0.5);
}

#[test]
fn prepare_uses_the_packs_formation() {
    let messages: Value =
        serde_json::from_str(include_str!("../../../web/contracts/bridge-v1.json")).unwrap();
    let prepare = messages["prepare"].to_string();
    let mut config: Value =
        serde_json::from_slice(include_bytes!("../../../crates/rig/formation.json")).unwrap();
    config["tilt_deg"][1] = 26.into();
    let formation = draw::Formation::parse(&serde_json::to_vec(&config).unwrap()).unwrap();
    let poster = Scene::with_formation(Phase::Quarter, 5.25, &formation).poster("r");
    let bridge = Bridge::prepare_with(&prepare, &poster, "r", &formation).unwrap();
    assert_eq!(bridge.scene.pose().tilt, 26_f32.to_radians());
    assert!(Bridge::prepare_with(&prepare, &poster, "old", &formation).is_err());
    assert!(Bridge::prepare(&prepare, &poster, "r").is_err());
}
