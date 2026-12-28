// Only the existing star vertices and dial marks breathe. Phase follows the
// mark's index in its disc, independent of spin, tilt and camera motion.
pub(super) fn star_light(seconds: f32, full: f32, mark: usize) -> f32 {
    let k = mark as f32;
    let rate = 1.35 + 0.27 * (k * 1.72).sin();
    full * (seconds * rate + k * 2.4).cos()
}

#[test]
fn gold_marks_breathe_out_of_phase_only_in_full_moon() {
    let a = star_light(0., 1., 0);
    let b = star_light(0., 1., 1);
    assert!(a > 0. && b < 0.);
    assert!(star_light(2., 1., 0) < a && star_light(2., 1., 1) > b);
    assert_eq!(star_light(0., 0., 1), 0.);
}
