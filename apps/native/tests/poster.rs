use draw::{Beat, Camera, POSTER_SIZE, Phase};
use std::{fs, path::Path};

#[test]
fn poster_pose_roundtrip() {
    let sources = Phase::ALL.map(native::still);
    let posters = sources.each_ref().map(|scene| scene.poster("test"));
    let bytes = serde_json::to_vec(&posters).unwrap();
    let scenes = native::replay(&bytes, "test").unwrap();
    assert_eq!(scenes.len(), 4);
    for (i, scene) in scenes.iter().enumerate() {
        let pose = scene.pose();
        let seconds = [2.75, 5.25, 7.75, 10.25][i];
        assert_eq!(pose, sources[i].pose());
        assert_eq!(
            posters[i].frame_key,
            ["new", "quarter", "gibbous", "full"][i]
        );
        assert_eq!(posters[i].crests, pose.crests);
        assert_eq!(pose.moon, [0., 0.5, 0.75, 1.][i]);
        assert_eq!(pose.crests, std::array::from_fn(|j| f32::from(i == j)));
        assert!((pose.rings[0].spin - 0.042 * seconds).abs() < 1e-6);
        let anchor = pose.satellites[2].center;
        let projected = Camera::new(pose, POSTER_SIZE).clip(anchor);
        let (s, c) = [24f32, 19., 17., 22.][i].to_radians().sin_cos();
        let (sy, cy) = (0.14 * (seconds * 0.31).sin()).sin_cos();
        let x = cy * anchor.x + sy * (s * anchor.y + c * anchor.z);
        assert!((projected.x - x * 0.81 / 1.4).abs() < 1e-6);
        let z = cy * (s * anchor.y + c * anchor.z) - sy * anchor.x;
        assert!((projected.z - (0.5 - 0.25 * z)).abs() < 1e-6);
        assert!(
            (projected.y / projected.w
                - (0.81 * (c * anchor.y - s * anchor.z) / (1. - z / 5.) - 0.08))
                .abs()
                < 1e-6
        );
    }
    assert!(native::replay(&bytes, "other").is_err());
    let mut mixed = posters;
    mixed[3] = sources[0].poster("test");
    assert!(native::replay(&serde_json::to_vec(&mixed).unwrap(), "test").is_err());
}

#[test]
fn redirect_after_poster_takeover() {
    let mut scene = native::still(Phase::New).poster("r").restore("r").unwrap();
    scene.select(Phase::Gibbous);
    scene.advance(2.8);
    for next in [Phase::Full, Phase::New] {
        let visible = scene.pose().clone();
        assert_eq!(visible.beat, Beat::Open);
        scene.select(next);
        assert_eq!(scene.pose().rings, visible.rings);
        assert_eq!(scene.pose().satellites, visible.satellites);
        assert_eq!(scene.pose().crests, visible.crests);
        assert_eq!(scene.pose().moon, visible.moon);
        scene.advance(2.8);
    }
    scene.select(Phase::New);
    scene.advance(0.81);
    assert_eq!(scene.pose().beat, Beat::Still);
    assert_eq!(scene.pose().moon, 0.);
    assert_eq!(scene.pose().crests, [1., 0., 0., 0.]);
}

fn baked_pack(label: &str) -> anyhow::Result<std::path::PathBuf> {
    // Real bake output, with 12px masters, 2px padding/range and a 128px page.
    let root =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{label}-{}", std::process::id()));
    fs::create_dir(&root)?;
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/draw/tests/fixture");
    for name in ["atlas.json", "atlas.png"] {
        fs::copy(fixture.join(name), root.join(name))?;
    }
    Ok(root)
}

#[test]
fn cast_export_includes_the_selection_and_batch_diagnostics() -> anyhow::Result<()> {
    let root = baked_pack("cast")?;
    pollster::block_on(native::export_samples(
        &root,
        2092400..=2092400,
        draw::Playback::Static,
        Some(47),
        true,
        native::Sampling::Cast,
    ))?;
    let dir = root.join("samples/cast/2092400-47");
    let report: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("quality.json"))?)?;
    assert_eq!(report["attempts"], 1);
    assert_eq!(report["trials"], serde_json::json!([{"Ok": null}]));
    assert_eq!(report["nearEarlier"], serde_json::json!([]));
    assert!(dir.join("forms.json").exists());
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn external_formation_binds_the_release_to_the_loaded_pack() -> anyhow::Result<()> {
    let root = baked_pack("pack")?;
    let path = root.join("formation.json");
    let fallback = native::load(&root)?;
    let bundled = include_bytes!("../../../crates/rig/formation.json");
    fs::write(&path, bundled)?;
    assert_eq!(native::load(&root)?.release_id, fallback.release_id);

    // A radius isn't a poster field. Only binding the bytes to the release can catch this mix.
    let mut config: serde_json::Value = serde_json::from_slice(bundled)?;
    config["rings"][0]["radius"][0] = 1.12.into();
    fs::write(&path, serde_json::to_vec(&config)?)?;
    let pack = native::load(&root)?;
    assert_ne!(pack.release_id, fallback.release_id);
    let scene = native::still_with(Phase::New, &pack.formation);
    let poster = scene.poster(&pack.release_id);
    let restored = poster.restore_with(&pack.release_id, &pack.formation)?;
    assert_eq!(restored.pose().rings[0].radius, 1.12);
    assert!(
        poster
            .restore_with(&fallback.release_id, &fallback.formation)
            .is_err()
    );

    fs::write(path, b"{")?;
    assert!(native::load(&root).is_err());
    fs::remove_dir_all(root)?;
    Ok(())
}
