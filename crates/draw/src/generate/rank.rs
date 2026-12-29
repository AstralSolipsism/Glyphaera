//! Only admitted compositions enter the comparison. Keep the stream order
//! as the tie-breaker and use the same bounded search for every caller.
use super::{Sample, search};
use crate::{Formation, Phase, Playback, Pose, mesh::Ink};
use anyhow::{Context, Result};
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

pub struct Selection {
    pub winner: Sample,
    /// Raw candidate index -> rating or engineering failure, in stream order.
    pub trials: Vec<Result<Rating, String>>,
}

pub fn compare(seed: u64, playback: Playback) -> Result<Selection> {
    choose(seed, playback, |formation| {
        let others = Phase::ALL
            .into_iter()
            .skip(1)
            .filter(|_| playback == Playback::Lunar)
            .map(|phase| {
                rig::Rig::with_formation(phase, formation.clone()).pose(crate::still_time(phase))
            });
        Ok(Rating::measure(&formation.initial_pose(), others))
    })
}

pub(crate) fn choose(
    seed: u64,
    playback: Playback,
    rate: impl Fn(&Formation) -> Result<Rating>,
) -> Result<Selection> {
    let mut trials = Vec::new();
    let mut best = None;
    let mut count = 0;
    let mut next = search(seed, playback);
    let mut tail = Vec::new();
    while let Some(sample) = next(&mut tail)? {
        trials.extend(
            sample
                .rejected
                .iter()
                .map(|reason| Err((*reason).to_owned())),
        );
        let formation = Formation::parse(&sample.config)?;
        match rate(&formation) {
            Ok(rating) => {
                trials.push(Ok(rating));
                if best
                    .as_ref()
                    .is_none_or(|(points, _)| rating.points > *points)
                {
                    best = Some((rating.points, sample));
                }
                count += 1;
                if count == 3 {
                    break;
                }
            }
            Err(error) => trials.push(Err(format!("{error:#}"))),
        }
    }
    trials.extend(tail.into_iter().map(|reason| Err(reason.to_owned())));
    let (_, winner) = best.with_context(|| {
        let first = trials.iter().find_map(|t| t.as_ref().err()).unwrap();
        format!(
            "seed {seed} has no compatible candidate in {} attempts, first failure: {first}",
            trials.len()
        )
    })?;
    Ok(Selection { winner, trials })
}
