use anyhow::{Result, ensure};
use draw::{Formation, Phase, Poster, Scene};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[cfg(target_arch = "wasm32")]
mod browser;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    attempt: String,
    release_id: String,
    frame_key: String,
    view: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
enum Incoming {
    Prepare {
        v: u32,
        #[serde(flatten)]
        identity: Identity,
    },
    TakeOver {
        attempt: String,
        frame_key: String,
        view: String,
        seq: u64,
        id: Phase,
    },
    Select {
        attempt: String,
        seq: u64,
        id: Phase,
    },
}

enum State {
    Priming,
    Ready,
    Live(u64),
}

pub struct Bridge {
    identity: Identity,
    pub scene: Scene,
    state: State,
}

impl Bridge {
    pub fn prepare(message: &str, poster: &Poster, release: &str) -> Result<Self> {
        Self::prepare_with(message, poster, release, &Formation::default())
    }

    pub fn prepare_with(
        message: &str,
        poster: &Poster,
        release: &str,
        formation: &Formation,
    ) -> Result<Self> {
        let Incoming::Prepare { v, identity } = serde_json::from_str(message)? else {
            anyhow::bail!("expected Prepare")
        };
        ensure!(
            v == 1 && identity.release_id == release && identity.frame_key == poster.frame_key,
            "incompatible bridge or frame"
        );
        Ok(Self {
            identity,
            scene: poster.restore_with(release, formation)?,
            state: State::Priming,
        })
    }

    pub fn first_frame(&mut self) -> String {
        if matches!(self.state, State::Priming) {
            self.state = State::Ready;
        }
        let mut frame = serde_json::to_value(&self.identity).unwrap();
        frame["type"] = "FirstFrame".into();
        frame.to_string()
    }

    pub fn failed(&self, reason: &str) -> String {
        let phase = if matches!(self.state, State::Live(_)) {
            "runtime"
        } else {
            "startup"
        };
        json!({"type":"Failed","phase":phase,"attempt":self.identity.attempt,"reason":reason})
            .to_string()
    }

    pub fn receive(&mut self, message: &str) -> bool {
        let (seq, id) = match serde_json::from_str(message) {
            Ok(Incoming::TakeOver {
                attempt,
                frame_key,
                view,
                seq,
                id,
            }) if matches!(self.state, State::Ready)
                && attempt == self.identity.attempt
                && frame_key == self.identity.frame_key
                && view == self.identity.view =>
            {
                (seq, id)
            }
            Ok(Incoming::Select { attempt, seq, id })
                if attempt == self.identity.attempt
                    && matches!(self.state,State::Live(last) if seq > last) =>
            {
                (seq, id)
            }
            _ => return false,
        };
        if seq > 9_007_199_254_740_991 {
            return false;
        }
        self.state = State::Live(seq);
        self.scene.select(id);
        true
    }

    pub fn advance(&mut self, delta: f64) {
        if matches!(self.state, State::Live(_)) {
            self.scene.advance(delta);
        }
    }
}
