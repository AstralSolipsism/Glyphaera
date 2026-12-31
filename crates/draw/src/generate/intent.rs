use super::{
    BUDGET, DecisionLog, Formation, POOL_SIZE, Playback, Sample, Selection, Source, Style,
    default_slot, search,
};
use anyhow::Result;
use bevy::math::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Structural constraints on a static draw. Unspecified axes are unconstrained.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub eccentric: Option<bool>,
    pub multi_center: Option<bool>,
    pub intricate: Option<bool>,
    pub theme: Option<Style>,
}

/// Measured after fitting and pruning. Empty mounts, joints, and engraved
/// strokes are not independent centers or additional levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Structure {
    pub root: &'static str,
    pub centers: usize,
    pub depth: usize,
    pub eccentric: bool,
}

impl Sample {
    pub fn structure(&self) -> Structure {
        fn depth(frame: &Formation) -> usize {
            frame
                .definitions()
                .map(|child| 1 + depth(child))
                .max()
                .unwrap_or(0)
        }
        let mut moment = Vec2::ZERO;
        let mut area = 0.;
        let mut centers = 0;
        for seat in self.wire.children().iter().filter(|s| s.instance.is_some()) {
            let weight = seat.scale * seat.scale;
            moment += Vec2::new(seat.offset[0], seat.offset[1]) * weight;
            area += weight;
            centers += 1;
        }
        Structure {
            root: self.distribution,
            centers,
            depth: depth(&self.wire),
            // Area centroid more than a tenth of the root radius off axis.
            eccentric: moment.length() > 0.1 * area,
        }
    }
}

impl Intent {
    pub fn select(self, seed: u64, variant: Option<usize>) -> Result<Selection<()>> {
        Source::Intent(self).select(seed, variant, None)
    }

    pub(super) fn mismatch(self, structure: Structure) -> Option<&'static str> {
        if self.eccentric.is_some_and(|v| v != structure.eccentric) {
            Some("intent mismatch: eccentric")
        } else if self
            .multi_center
            .is_some_and(|v| v != (structure.centers >= 2))
        {
            Some("intent mismatch: multi_center")
        } else if self.intricate.is_some_and(|v| v != (structure.depth >= 2)) {
            Some("intent mismatch: intricate")
        } else {
            None
        }
    }
}

/// All indices refer to the raw stream, including failed attempts.
pub struct Exploration {
    pub initial: usize,
    pub discoveries: Vec<usize>,
    pub trials: Vec<Result<Structure, &'static str>>,
    pub samples: Vec<Sample>,
}

/// Keep the entire free pool. Then step forward until `additional` previously
/// unseen combinations have appeared or the seed's stream is exhausted.
pub fn explore(seed: u64, additional: usize) -> Result<Exploration> {
    explore_with_log(seed, additional, None)
}

pub fn explore_with_log(
    seed: u64,
    additional: usize,
    mut log: Option<&mut DecisionLog>,
) -> Result<Exploration> {
    let source = Source::Free(Playback::Static);
    if let Some(log) = &mut log {
        log.reset(seed, source);
    }
    let mut next = search(seed, 0..BUDGET, source, super::Build::Still);
    let mut seen = BTreeSet::new();
    let mut samples = Vec::new();
    let mut discoveries = Vec::new();
    let mut trials = Vec::new();
    let mut tail = Vec::new();
    while samples.len() < POOL_SIZE || discoveries.len() < additional {
        let Some(sample) = next(&mut tail, log.as_deref_mut())? else {
            break;
        };
        let structure = sample.structure();
        if seen.insert(structure) && samples.len() >= POOL_SIZE {
            discoveries.push(sample.index);
        }
        trials.extend(sample.rejected.iter().copied().map(Err));
        trials.push(Ok(structure));
        samples.push(sample);
    }
    trials.extend(tail.into_iter().map(Err));
    let initial = samples[default_slot(seed, samples.len().min(POOL_SIZE))].index;
    if let Some(log) = log {
        log.winner = Some(initial);
    }
    Ok(Exploration {
        initial,
        discoveries,
        trials,
        samples,
    })
}
