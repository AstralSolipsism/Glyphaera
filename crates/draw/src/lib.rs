mod bloom;
mod forms;
mod generate;
mod geometry;
mod mesh;
mod renderer;
mod rotation;
mod show;
pub use forms::Forms;
pub use rotation::Rotation;
pub use show::{Show, Stage};

pub use generate::planar::{Planar, PlanarPlan};
pub use generate::{
    Composition, DecisionLog, Editor, Emphasis, Exploration, Intent, Inversion, Ornament, Rating,
    Region, Sample, Sector, Selection, Source, Spatial, Spine, Structure, candidates, compare,
    dress, explore, explore_with_log, generate, inspect, motions, sample, sample_for, select,
    studies, wireframes,
};
pub use geometry::{Bridge, Camera, GAUGE};
pub use mesh::Unfold;
pub use renderer::Renderer;
pub use rig::Style;
pub type Formation = rig::Formation;
pub type Playback = rig::Playback;
pub type Phase = rig::Phase;
pub type Beat = rig::Beat;
pub type Pose = rig::Pose;

use anyhow::{Result, ensure};
use atlas::Atlas;
use bevy::prelude::*;
use rig::Rig;
use serde::{Deserialize, Serialize};

const SHADER: &str = include_str!("../../../shaders/silver.wgsl");
pub const POSTER_SIZE: [u32; 2] = [1344, 960];

/// Shared poster clock for export and generated layout screening.
pub fn still_time(id: Phase) -> f64 {
    match id {
        Phase::New => rig::STATIC_TIME,
        Phase::Quarter => 5.25,
        Phase::Gibbous => 7.75,
        Phase::Full => 10.25,
    }
}

pub struct Pack {
    atlas: Atlas,
    pub formation: Formation,
    pub release_id: String,
}

impl Pack {
    pub fn open(json: &[u8], png: &[u8]) -> Result<Self> {
        Self::with_formation(json, png, rig::DEFAULT_FORMATION)
    }

    pub fn with_formation(json: &[u8], png: &[u8], config: &[u8]) -> Result<Self> {
        let formation = Formation::parse(config)?;
        let atlas = Atlas::open(json, png)?;
        mesh::validate_catalog(&atlas.sprites)?;
        mesh::validate_roles(&formation)?;
        let mut hash = blake3::Hasher::new();
        for bytes in [
            atlas.id.as_bytes(),
            rig::SCORE,
            rig::DEFINITION,
            config,
            SHADER.as_bytes(),
            bloom::SHADER.as_bytes(),
            include_bytes!("bloom.rs"),
            include_bytes!("lib.rs"),
            include_bytes!("geometry.rs"),
            include_bytes!("mesh.rs"),
            include_bytes!("mesh/drawing.rs"),
            include_bytes!("mesh/ornaments.rs"),
            include_bytes!("mesh/lights.rs"),
            include_bytes!("renderer.rs"),
        ] {
            hash.update(bytes);
        }
        Ok(Self {
            atlas,
            formation,
            release_id: hash.finalize().to_hex().to_string(),
        })
    }
}

#[derive(Resource)]
struct Frame {
    seconds: f64,
    pose: Pose,
    spatial: Option<Spatial>,
    rotation: Option<rotation::Spin>,
    forms: Option<forms::Player>,
}

fn animate(rig: Res<Rig>, mut frame: ResMut<Frame>) {
    let frame = &mut *frame;
    frame.pose = frame
        .forms
        .as_ref()
        .map_or_else(|| rig.pose(frame.seconds), |p| p.pose(&rig));
    if let Some(view) = frame.spatial {
        frame.pose.yaw = view.yaw_deg[0].to_radians();
    }
    if let Some(spin) = &frame.rotation {
        spin.apply(&mut frame.pose, 0.);
    }
}

/// One resident Bevy world. Hosts advance the clock and submit choices only.
pub struct Scene(App);

impl Scene {
    pub fn new(id: Phase, seconds: f64) -> Self {
        Self::with_formation(id, seconds, &Formation::default())
    }

    /// Open a saved composition at the frame used by the sampler.
    pub fn from_formation(formation: &Formation) -> Self {
        Self::with_formation(Phase::New, rig::STATIC_TIME, formation)
    }

    pub fn with_formation(id: Phase, seconds: f64, formation: &Formation) -> Self {
        let mut app = App::new();
        let rig = Rig::with_formation(id, formation.clone());
        app.insert_resource(Frame {
            seconds,
            pose: rig.pose(seconds),
            spatial: None,
            rotation: None,
            forms: None,
        })
        .insert_resource(rig)
        .add_systems(Update, animate);
        Self(app)
    }

    pub fn select(&mut self, id: Phase) {
        let now = self.frame().seconds;
        self.0.world_mut().resource_mut::<Rig>().select(id, now);
        self.0.update();
    }

    pub fn is_animating(&self) -> bool {
        let frame = self.frame();
        frame.rotation.is_some()
            || frame
                .forms
                .as_ref()
                .is_some_and(forms::Player::transitioning)
            || frame.pose.formation.playback() == Playback::Lunar
    }

    pub fn advance(&mut self, delta: f64) {
        if !self.is_animating() {
            return;
        }
        let mut frame = self.0.world_mut().resource_mut::<Frame>();
        if let Some(spin) = &mut frame.rotation {
            spin.elapsed += delta;
        }
        if let Some(player) = &mut frame.forms {
            player.advance(delta);
        } else if frame.pose.formation.playback() == Playback::Lunar {
            frame.seconds += delta;
        }
        self.0.update();
    }

    fn frame(&self) -> &Frame {
        self.0.world().resource::<Frame>()
    }
    pub fn pose(&self) -> &Pose {
        &self.frame().pose
    }

    pub fn poster(&self, release: &str) -> Poster {
        let pose = self.pose();
        let key = match pose.target {
            Phase::New => "new",
            Phase::Quarter => "quarter",
            Phase::Gibbous => "gibbous",
            Phase::Full => "full",
        };
        Poster {
            release_id: release.into(),
            frame_key: key.into(),
            id: pose.target,
            seconds: self.frame().seconds,
            moon: pose.moon,
            crests: pose.crests,
            noise: pose.noise,
            spin: pose.rings.iter().map(|r| r.spin).collect(),
            view: [pose.tilt, pose.yaw],
            size: POSTER_SIZE,
        }
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poster {
    pub release_id: String,
    pub frame_key: String,
    pub id: Phase,
    pub seconds: f64,
    pub moon: f32,
    pub crests: [f32; 4],
    pub noise: f32,
    pub spin: Vec<f32>,
    pub view: [f32; 2],
    pub size: [u32; 2],
}

impl Poster {
    pub fn restore(&self, release: &str) -> Result<Scene> {
        self.restore_with(release, &Formation::default())
    }

    pub fn restore_with(&self, release: &str, formation: &Formation) -> Result<Scene> {
        let scene = Scene::with_formation(self.id, self.seconds, formation);
        ensure!(scene.poster(release) == *self, "incompatible poster");
        Ok(scene)
    }
}
