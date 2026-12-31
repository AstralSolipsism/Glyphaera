use crate::{Planar, Scene};
use anyhow::{Context, Result};
use serde::Deserialize;
use std::{num::NonZeroU32, time::Duration};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Trigger {
    AfterMs(NonZeroU32),
    Event(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    when: Trigger,
    target: String,
}

/// Relative waits start when the previous target was selected, including mid-flight.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Show {
    cues: Vec<Cue>,
    #[serde(default)]
    repeat: bool,
    #[serde(skip)]
    next: usize,
    #[serde(skip)]
    elapsed: Duration,
}

/// A show only owns cue timing. The target keeps its own motion and checks.
pub trait Stage {
    fn advance(&mut self, delta: f64);
    fn select_form(&mut self, name: &str) -> Result<()>;
}

impl Stage for Scene {
    fn advance(&mut self, delta: f64) {
        self.advance(delta);
    }
    fn select_form(&mut self, name: &str) -> Result<()> {
        self.select_form(name)
    }
}

impl Stage for Planar {
    fn advance(&mut self, delta: f64) {
        self.advance(delta);
    }
    fn select_form(&mut self, name: &str) -> Result<()> {
        self.select_form(name)
    }
}

impl Show {
    pub fn pending(&self) -> Option<&str> {
        self.cues.get(self.next).map(|cue| cue.target.as_str())
    }

    pub fn timed(&self) -> bool {
        self.cues
            .get(self.next)
            .is_some_and(|cue| matches!(cue.when, Trigger::AfterMs(_)))
    }

    /// Deliver one event at the end of the interval. Timers win ties.
    /// Returns whether at least one cue fired.
    /// A rejected transition stops the show and leaves the current flight intact.
    pub fn tick(
        &mut self,
        scene: &mut (impl Stage + ?Sized),
        mut delta: Duration,
        mut event: Option<&str>,
    ) -> Result<bool> {
        let mut fired = false;
        while let Some(cue) = self.cues.get(self.next) {
            match &cue.when {
                Trigger::AfterMs(ms) => {
                    let wait = Duration::from_millis(ms.get().into()) - self.elapsed;
                    if delta < wait {
                        self.elapsed += delta;
                        break;
                    }
                    scene.advance(wait.as_secs_f64());
                    delta -= wait;
                }
                Trigger::Event(name) => {
                    if event.take() != Some(name.as_str()) {
                        break;
                    }
                    scene.advance(delta.as_secs_f64());
                    delta = Duration::ZERO;
                }
            }
            if let Err(error) = scene.select_form(&cue.target) {
                let index = self.next;
                self.next = self.cues.len();
                scene.advance(delta.as_secs_f64());
                return Err(error).with_context(|| format!("cue {} ({})", index + 1, cue.target));
            }
            fired = true;
            self.elapsed = Duration::ZERO;
            self.next += 1;
            if self.repeat && self.next == self.cues.len() {
                self.next = 0;
            }
        }
        if !delta.is_zero() {
            scene.advance(delta.as_secs_f64());
        }
        Ok(fired)
    }
}
