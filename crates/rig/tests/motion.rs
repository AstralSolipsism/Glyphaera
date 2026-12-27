use bevy::math::Vec3;
use rig::{Beat, Phase, Pose, Rig};

#[test]
fn redirect_at_same_time() {
    for start in Phase::ALL {
        for target in Phase::ALL.into_iter().filter(|&id| id != start) {
            let mut rig = Rig::new(start);
            rig.select(target, 0.);
            let flat = rig.pose(1.63);
            assert_eq!(flat.beat, Beat::Arrange);
            assert_eq!(flat.crests, [0.; 4]);
            for d in flat.rings.iter().chain(&flat.satellites) {
                assert_eq!(d.center.z, 0.);
                assert_eq!(d.rotation * Vec3::Z, Vec3::Z);
            }
            let open = rig.pose(2.91);
            assert_eq!(open.beat, Beat::Open);
            assert!(open.crests[target as usize] > 0.);
            let (a, b) = (rig.pose(0.).moon, rig.pose(3.61).moon);
            assert!(open.moon > a.min(b) && open.moon < a.max(b));
            rig.select(target, 3.5);
            assert_eq!(rig.pose(3.601), Rig::new(target).pose(3.601));

            for next in Phase::ALL.into_iter().filter(|&id| id != target) {
                for t in [0.31, 0.95, 1.63, 2.25, 2.91, 3.58] {
                    let mut rig = Rig::new(start);
                    rig.select(target, 0.);
                    let before = rig.pose(t);
                    rig.select(next, t);
                    let after = rig.pose(t);
                    assert_eq!(
                        Pose {
                            target: next,
                            beat: after.beat,
                            ..before
                        },
                        after
                    );
                    let end = match before.beat {
                        Beat::Close => 3.601,
                        Beat::Arrange => t + 2.651,
                        _ if before.extrude == 0. => t + 2.651,
                        _ => t + 3.601,
                    };
                    rig.select(next, t + 0.8);
                    assert_eq!(rig.pose(end), Rig::new(next).pose(end));
                }
            }
        }
    }
}

#[test]
fn foreground_disc_mask() {
    for id in Phase::ALL {
        let pose = Rig::new(id).pose(2.75);
        for disc in pose.satellites {
            assert!((0.75..=0.85).contains(&(disc.opacity * pose.mask)));
        }
    }
}

#[test]
fn quarter_groups_reconnect_in_plane() {
    let mut rig = Rig::new(Phase::Quarter);
    let quarter = rig.pose(0.);
    let [tip, large, west, island, lower] = quarter.satellites;
    assert!(large.radius > 3. * island.radius);
    assert!(large.center.length() < quarter.rings[0].radius);
    assert!(tip.center.length() > quarter.rings[0].radius + tip.radius);
    let linked = |pose: &Pose, i: usize, j: usize| {
        pose.connections()
            .find(|&(a, b, _)| a == pose.satellites[i] && b == pose.satellites[j])
            .map_or(0., |link| link.2)
    };
    let edges: Vec<_> = quarter.connections().filter(|link| link.2 > 0.).collect();
    assert!(edges.iter().all(|&(a, b, _)| a != island && b != island));
    assert!(edges.contains(&(west, tip, 1.)));
    assert!(edges.contains(&(tip, lower, 1.)));
    assert!(edges.contains(&(tip, quarter.rings[5], 1.)));
    assert!(quarter.links().iter().any(|link| link.start == lower
        && link.end == large
        && link.bend > 0.
        && link.weight > 0.));

    rig.select(Phase::New, 0.);
    let halfway = rig.pose(1.6);
    assert_eq!(halfway.beat, Beat::Arrange);
    assert_eq!(linked(&halfway, 2, 0), 1.);
    assert!((linked(&halfway, 0, 4) - 0.5).abs() < 1e-5);
    assert_eq!(linked(&rig.pose(2.25), 0, 4), 0.);
    rig.select(Phase::Gibbous, 1.6);
    assert_eq!(linked(&rig.pose(1.6), 0, 4), linked(&halfway, 0, 4));
}

#[test]
fn shell_and_inverted_crown() {
    let globe = Rig::new(Phase::Gibbous).pose(0.);
    let equator = globe.rings[0];
    for (i, ring) in globe.rings[1..=3].iter().enumerate() {
        let normal = ring.rotation * Vec3::Z;
        assert!(normal.dot(equator.rotation * Vec3::Z).abs() < 1e-6);
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_3).sin_cos();
        assert!(normal.distance(Vec3::new(sin, -cos, 0.)) < 1e-6);
    }
    for disc in globe.satellites {
        let normal = disc.rotation * Vec3::Z;
        assert!(disc.center.distance(normal * globe.rings[0].radius) < 1e-6);
    }
    let full = Rig::new(Phase::Full).pose(0.);
    let [base, _, crown, ..] = full.rings;
    assert!(base.center.y < 0. && crown.center.y > 0.);
    assert_eq!(full.connections().filter(|link| link.2 > 0.).count(), 7);
    assert!((base.rotation * Vec3::Z).dot(crown.rotation * Vec3::Z) < -0.99999);
    assert_eq!(full.accent * 255., Vec3::new(214., 182., 118.));
    assert_eq!(globe.accent, globe.silver);
}
