use super::{Selection, choose};
use crate::{Formation, Phase, Playback, Pose, mesh::Ink};
use anyhow::Result;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Rating {
    pub clarity: f32,
    pub engraving: f32,
    pub detached: f32,
    pub change: Option<f32>,
    pub points: u8,
}

impl Rating {
    /// Measure the still frame or the four lunar posters of one saved composition.
    pub fn of(formation: &Formation) -> Self {
        let others = Phase::ALL
            .into_iter()
            .skip(1)
            .filter(|_| formation.playback() == Playback::Lunar)
            .map(|phase| {
                rig::Rig::with_formation(phase, formation.clone()).pose(crate::still_time(phase))
            });
        Rating::measure(&formation.initial_pose(), others)
    }

    /// Measure one finished pose, optionally with other poses of the same
    /// composition. This is a visual diagnostic, never an admission check.
    pub fn measure(first: &Pose, others: impl IntoIterator<Item = Pose>) -> Self {
        let reference = Ink::project(first);
        let mut clarity = reference.clarity();
        let mut engraving = reference.engraving;
        let mut detached = reference.detached;
        let mut change: Option<f32> = None;
        for pose in others {
            let ink = Ink::project(&pose);
            clarity = clarity.min(ink.clarity());
            engraving = engraving.min(ink.engraving);
            detached = detached.max(ink.detached);
            change = Some(change.unwrap_or_default().max(reference.difference(&ink)));
        }
        // Diminishing returns after one legible, poster-scale engraved rim.
        let engraving = engraving / (engraving + 160.);
        let still = (0.7 * clarity + 0.3 * engraving) * (1. - 0.15 * detached);
        let value = change.map_or(still, |delta| 0.75 * still + 0.25 * delta);
        Self {
            clarity,
            engraving,
            detached,
            change,
            points: (100. * value).round() as u8,
        }
    }
}

impl<T> Selection<T> {
    pub(crate) fn diagnose(self, measure: impl Fn(T) -> Rating) -> Selection {
        Selection {
            winner: self.winner,
            trials: self
                .trials
                .into_iter()
                .map(|trial| trial.map(&measure))
                .collect(),
        }
    }
}

/// Explicit visual diagnostics for the default selection.
pub fn compare(seed: u64, playback: Playback) -> Result<Selection> {
    let selected = choose(seed, super::Source::Free(playback), None, None, Ok)?;
    Ok(selected.diagnose(|formation| Rating::of(&formation)))
}
