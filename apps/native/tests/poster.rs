use draw::{Camera, POSTER_SIZE, Phase};

#[test]
fn poster_pose_roundtrip() {
    let source = native::still(Phase::Quarter);
    let bytes = serde_json::to_vec(&[source.poster("test")]).unwrap();
    let scenes = native::replay(&bytes, "test").unwrap();
    let pose = scenes[0].pose();
    assert_eq!(pose, source.pose());
    assert_eq!(pose.moon, 0.5);
    assert_eq!(pose.crests, [0., 1.]);
    assert!((pose.rings[0].spin - 0.042 * 5.25).abs() < 1e-6);
    let anchor = pose.satellites[2].center;
    let projected = Camera::new(pose, POSTER_SIZE).clip(anchor);
    let (s, c) = 19f32.to_radians().sin_cos();
    let (sy, cy) = (0.14 * (5.25f32 * 0.31).sin()).sin_cos();
    let x = cy * anchor.x + sy * (s * anchor.y + c * anchor.z);
    assert!((projected.x - x * 0.81 / 1.4).abs() < 1e-6);
    let z = cy * (s * anchor.y + c * anchor.z) - sy * anchor.x;
    assert!(
        (projected.y / projected.w - (0.81 * (c * anchor.y - s * anchor.z) / (1. - z / 5.) - 0.08))
            .abs()
            < 1e-6
    );
    assert!(native::replay(&bytes, "other").is_err());
}
