use draw::{Beat, Camera, POSTER_SIZE, Phase};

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
