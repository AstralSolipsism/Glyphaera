use bevy::math::{Quat, Vec3};
use draw::{Bridge, GAUGE};
use rig::Disc;

#[test]
fn rails_follow_discs() {
    let a = Disc {
        center: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        radius: 0.28,
        spin: 0.,
        opacity: 1.,
    };
    let mut previous = [Vec3::Y; 33];
    for frame in 0..=120 {
        let f = 1. - (frame as f32 / 60. - 1.).abs();
        let b = Disc {
            center: Vec3::new(1., 0., 0.4 * f),
            rotation: Quat::from_rotation_x(1.02 * f) * Quat::from_rotation_y(-0.3 * f),
            radius: 0.16,
            ..a
        };
        let bridge = Bridge::new(a, b);
        for (i, side) in previous.iter_mut().enumerate() {
            let t = i as f32 / 32.;
            let [l, r] = bridge.rails(t);
            assert!(((r - l).length() - GAUGE).abs() < 1e-6);
            assert!((r - l).dot(*side) > 0.);
            *side = r - l;
            if f == 0. {
                let line = bridge.rails(0.)[0].lerp(bridge.rails(1.)[0], t);
                assert!(line.distance(l) < 1e-6);
            }
        }
        for (disc, t, dt) in [(a, 0., 0.0005), (b, 1., -0.0005)] {
            for rail in 0..2 {
                let p = bridge.rails(t)[rail];
                let inv = disc.rotation.inverse();
                let radial = inv * (p - disc.center);
                let tangent = inv * ((bridge.rails(t + dt)[rail] - p) / dt);
                assert!(radial.z.abs() < 1e-6);
                assert!((radial.length() - disc.radius - (rail as f32 - 0.5) * GAUGE).abs() < 1e-6);
                assert!(tangent.z.abs() < 0.002 && tangent.dot(radial).abs() < 0.001);
                assert!(tangent.x > 0.5);
            }
        }
    }
}
