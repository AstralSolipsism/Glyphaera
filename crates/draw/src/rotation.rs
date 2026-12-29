use crate::{Camera, Frame, POSTER_SIZE, Playback, Pose, Scene, generate::quality, mesh};
use anyhow::{Result, ensure};
use bevy::math::Vec2;
use serde::{Deserialize, Serialize};

/// Signed turns per cycle on the first seat and all remaining direct seats.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rotation {
    pub period: f64,
    pub primary: i8,
    pub others: i8,
}

impl Rotation {
    pub fn from_seed(seed: u64) -> Self {
        let hash = blake3::hash(&seed.to_le_bytes());
        let bytes = hash.as_bytes();
        let turns = |b: u8| [-2, -1, 1, 2][usize::from(b % 4)];
        Self {
            period: 12. + f64::from(bytes[0] % 13),
            primary: turns(bytes[1]),
            others: turns(bytes[2]),
        }
    }

    pub(super) fn apply(self, pose: &mut Pose, cycle: f64) {
        for (i, seat) in pose.satellites.iter_mut().enumerate() {
            let turns = if i == 0 { self.primary } else { self.others };
            seat.spin += ((cycle * f64::from(turns)).fract() * std::f64::consts::TAU) as f32;
        }
    }

    pub(super) fn steps(self) -> usize {
        120 * usize::from(self.primary.unsigned_abs().max(self.others.unsigned_abs()))
    }

    pub(super) fn validate(self, base: &Pose) -> Result<()> {
        ensure!(
            base.formation.playback() == Playback::Static,
            "rotation requires static playback"
        );
        ensure!(
            self.period.is_finite() && self.period > 0.,
            "expected a positive finite period"
        );
        let mut pose = base.clone();
        // Sample the fastest seat at intervals of at most three degrees.
        let steps = self.steps();
        for step in 0..steps {
            pose.satellites.clone_from(&base.satellites);
            self.apply(&mut pose, step as f64 / steps as f64);
            check(&pose).map_err(|reason| anyhow::anyhow!("{reason} at {step}/{steps}"))?;
        }
        Ok(())
    }
}

pub(super) fn check(pose: &Pose) -> Result<()> {
    quality::check(pose).map_err(anyhow::Error::msg)?;
    readable(pose, Camera::new(pose, POSTER_SIZE))
}

fn readable(pose: &Pose, camera: Camera) -> Result<()> {
    for (index, local) in &pose.instances {
        let mounted = camera.mounted(pose.satellites[*index]);
        ensure!(
            mounted.pixel_radius(Vec2::from(POSTER_SIZE.map(|n| n as f32)))
                >= mesh::MIN_INSTANCE_RADIUS_PX,
            "rotation hides detail on seat {index}"
        );
        readable(local, mounted)?;
    }
    Ok(())
}

impl Scene {
    /// Restart from the saved frame, leaving the running scene intact on error.
    pub fn set_rotation(&mut self, rotation: Option<Rotation>) -> Result<()> {
        if let Some(p) = &self.frame().forms {
            p.validate(
                self.0.world().resource::<rig::Rig>(),
                rotation.map(|r| (r, 0.)),
            )?;
        } else if let Some(r) = rotation {
            r.validate(&self.pose().formation.initial_pose())?;
        }
        self.0.world_mut().resource_mut::<Frame>().rotation = rotation.map(|r| (r, 0.));
        self.0.update();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Formation, generate::first_candidate};

    fn scene(seed: u64) -> Result<Scene> {
        Ok(Scene::from_formation(&Formation::parse(
            &first_candidate(seed, Playback::Static)?.config,
        )?))
    }

    #[test]
    fn repeat_replace_and_stop_on_one_composition() -> Result<()> {
        let mut a = scene(30)?;
        let base = a.pose().clone();
        let mut b = Scene::from_formation(&base.formation);
        let rotation = Rotation::from_seed(42);
        a.set_rotation(Some(rotation))?;
        b.set_rotation(Some(Rotation::from_seed(42)))?;
        a.advance(1.);
        a.advance(1.);
        b.advance(2.);
        assert_eq!(a.pose(), b.pose());
        assert_ne!(a.pose().satellites[0].spin, base.satellites[0].spin);
        a.set_rotation(Some(Rotation {
            period: 8.,
            primary: 0,
            others: 1,
        }))?;
        a.advance(2.);
        let mut expected = base.clone();
        for seat in &mut expected.satellites[1..] {
            seat.spin += std::f32::consts::FRAC_PI_2;
        }
        assert_eq!(a.pose(), &expected);
        a.advance(6.);
        assert_eq!(a.pose(), &base);
        a.advance(1.);
        a.set_rotation(None)?;
        a.advance(2.);
        assert_eq!(a.pose(), &base);
        Ok(())
    }

    #[test]
    fn moving_insert_crosses_bridge_without_changing_the_running_scene() -> Result<()> {
        let mut a = scene(6)?;
        let rotation = Rotation {
            period: 8.,
            primary: 0,
            others: -2,
        };
        a.set_rotation(Some(rotation))?;
        a.advance(1.);
        let before = a.pose().clone();
        let error = a
            .set_rotation(Some(Rotation {
                primary: 1,
                ..rotation
            }))
            .unwrap_err();
        assert!(error.to_string().contains("bridge through center"));
        assert_eq!(a.pose(), &before);
        a.advance(1.);
        assert_ne!(a.pose(), &before);
        assert!(
            Scene::from_formation(&Formation::default())
                .set_rotation(Some(rotation))
                .is_err()
        );
        Ok(())
    }
}
