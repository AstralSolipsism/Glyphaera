use crate::{Camera, Frame, POSTER_SIZE, Playback, Pose, Scene, Spatial, generate::quality};
use anyhow::{Context, Result, ensure};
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

    pub(super) fn validate(self) -> Result<()> {
        ensure!(
            self.period.is_finite() && self.period > 0.,
            "expected a positive finite period"
        );
        Ok(())
    }

    fn turns(self, index: usize) -> i8 {
        if index == 0 {
            self.primary
        } else {
            self.others
        }
    }

    pub(super) fn steps(self) -> usize {
        120 * usize::from(self.primary.unsigned_abs().max(self.others.unsigned_abs()))
    }
}

// A rotation role is assigned at mount time. Array positions can change while
// an instance lives, so edits relocate both its role and its local epoch.
pub(super) struct Spin {
    pub rotation: Rotation,
    pub elapsed: f64,
    seats: Vec<(i8, f64)>,
}

impl Spin {
    pub fn start(rotation: Rotation, base: &Pose) -> Self {
        Self::new(rotation, base.satellites.len())
    }

    pub fn new(rotation: Rotation, count: usize) -> Self {
        let seats = (0..count).map(|i| (rotation.turns(i), 0.)).collect();
        Self {
            rotation,
            elapsed: 0.,
            seats,
        }
    }

    pub fn rebind(&self, prior: &[Option<usize>]) -> Self {
        let seats = prior
            .iter()
            .enumerate()
            .map(|(i, old)| old.map_or((self.rotation.turns(i), self.elapsed), |j| self.seats[j]))
            .collect();
        Self {
            rotation: self.rotation,
            elapsed: self.elapsed,
            seats,
        }
    }

    pub fn angle(&self, i: usize, future: f64) -> f32 {
        let (turns, start) = self.seats[i];
        let period = self.rotation.period;
        let cycle = (self.elapsed - start + future) % period / period;
        ((cycle * f64::from(turns)).fract() * std::f64::consts::TAU) as f32
    }

    pub fn apply(&self, pose: &mut Pose, future: f64) {
        for (i, seat) in pose.satellites.iter_mut().enumerate() {
            seat.spin += self.angle(i, future);
        }
    }

    pub fn validate(&self, base: &Pose, views: Option<Spatial>) -> Result<()> {
        ensure!(
            base.formation.playback() == Playback::Static,
            "rotation requires static playback"
        );
        self.rotation.validate()?;
        let mut pose = base.clone();
        // Sample the fastest seat at intervals of at most three degrees.
        let steps = self.rotation.steps();
        for step in 0..steps {
            pose.satellites.clone_from(&base.satellites);
            self.apply(&mut pose, self.rotation.period * step as f64 / steps as f64);
            let result = check(&mut pose, views, &[]);
            if views.is_some() {
                result.with_context(|| format!("rotation at {step}/{steps}"))?;
            } else {
                result.map_err(|reason| anyhow::anyhow!("{reason} at {step}/{steps}"))?;
            }
        }
        Ok(())
    }
}

pub(super) fn check(pose: &mut Pose, views: Option<Spatial>, layers: &[[usize; 2]]) -> Result<()> {
    let inspect = |pose: &Pose| -> Result<()> {
        let camera = Camera::new(pose, POSTER_SIZE);
        for &[a, b] in layers {
            camera
                .check_layer(pose.satellites[a], pose.satellites[b])
                .map_err(anyhow::Error::msg)
                .with_context(|| format!("plate {a} over {b}"))?;
        }

        if views.is_some() {
            return quality::motion(pose);
        }
        quality::check(pose).map_err(anyhow::Error::msg)?;
        quality::readable(pose, camera)
            .map_err(|missing| anyhow::anyhow!("rotation hides detail on {}", missing.reason()))
    };
    if let Some(view) = views {
        for yaw in view.angles() {
            pose.yaw = yaw;
            inspect(pose).with_context(|| format!("yaw {}°", yaw.to_degrees()))?;
        }
        Ok(())
    } else {
        inspect(pose)
    }
}

impl Scene {
    /// Restart from the saved frame, leaving the running scene intact on error.
    pub fn set_rotation(&mut self, rotation: Option<Rotation>) -> Result<()> {
        let spin = rotation.map(|r| Spin::start(r, self.pose()));
        if let Some(p) = &self.frame().forms {
            p.validate(
                self.0.world().resource::<rig::Rig>(),
                spin.as_ref(),
                self.frame().spatial,
            )?;
        } else if let Some(r) = &spin {
            r.validate(&self.pose().formation.initial_pose(), self.frame().spatial)?;
        }
        self.0.world_mut().resource_mut::<Frame>().rotation = spin;
        self.0.update();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Formation;

    fn scene(seed: u64, index: usize) -> Result<Scene> {
        Ok(Scene::from_formation(&Formation::parse(
            &crate::select(seed, Playback::Static, Some(index))?
                .winner
                .config,
        )?))
    }

    #[test]
    fn repeat_replace_and_stop_on_one_composition() -> Result<()> {
        let mut a = scene(30, 2)?;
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
        let mut a = scene(54, 2)?;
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
