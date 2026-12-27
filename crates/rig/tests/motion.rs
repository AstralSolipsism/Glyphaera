use rig::{Beat, Phase::*, Rig};

#[test]
fn redirect_at_same_time() {
    for t in [0.31, 0.95, 1.63, 2.25, 2.91, 3.58] {
        let mut rig = Rig::new(New);
        rig.select(Quarter, 0.);
        let before = rig.pose(t);
        if t == 2.91 {
            assert_eq!(before.beat, Beat::Open);
            assert!(before.moon > 0. && before.moon < 0.5 && before.crests[1] > 0.);
        }
        rig.select(New, t);
        let after = rig.pose(t);
        assert_eq!(
            rig::Pose {
                target: New,
                beat: after.beat,
                ..before
            },
            after
        );
        let deadline = t + 3.601;
        let expected = rig.pose(deadline);
        rig.select(New, t + 0.8);
        assert_eq!(expected, rig.pose(deadline));
        assert_eq!(expected, Rig::new(New).pose(deadline));
    }
}
