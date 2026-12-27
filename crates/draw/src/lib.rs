mod geometry;
mod mesh;
mod renderer;

pub use geometry::{Bridge, Camera, GAUGE};
pub use renderer::Renderer;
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

pub struct Pack {
    atlas: Atlas,
    pub release_id: String,
}

impl Pack {
    pub fn open(json: &[u8], png: &[u8]) -> Result<Self> {
        let atlas = Atlas::open(json, png)?;
        mesh::validate(&atlas.sprites)?;
        let mut hash = blake3::Hasher::new();
        for bytes in [
            atlas.id.as_bytes(),
            rig::SCORE,
            SHADER.as_bytes(),
            include_bytes!("lib.rs"),
            include_bytes!("geometry.rs"),
            include_bytes!("mesh.rs"),
            include_bytes!("renderer.rs"),
        ] {
            hash.update(bytes);
        }
        Ok(Self {
            atlas,
            release_id: hash.finalize().to_hex().to_string(),
        })
    }
}

#[derive(Resource)]
struct Frame {
    seconds: f64,
    pose: Pose,
}

fn animate(rig: Res<Rig>, mut frame: ResMut<Frame>) {
    frame.pose = rig.pose(frame.seconds);
}

/// One resident Bevy world. Hosts advance the clock and submit choices only.
pub struct Scene(App);

impl Scene {
    pub fn new(id: Phase, seconds: f64) -> Self {
        let mut app = App::new();
        let rig = Rig::new(id);
        app.insert_resource(Frame {
            seconds,
            pose: rig.pose(seconds),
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

    pub fn advance(&mut self, delta: f64) {
        self.0.world_mut().resource_mut::<Frame>().seconds += delta;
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
            // Keep the two original v1 entries readable by two-crest hosts.
            crests: match pose.target {
                Phase::New | Phase::Quarter => pose.crests[..2].to_vec(),
                _ => pose.crests.to_vec(),
            },
            noise: pose.noise,
            spin: pose.rings.map(|r| r.spin),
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
    pub crests: Vec<f32>,
    pub noise: f32,
    pub spin: [f32; 6],
    pub view: [f32; 2],
    pub size: [u32; 2],
}

impl Poster {
    pub fn restore(&self, release: &str) -> Result<Scene> {
        let scene = Scene::new(self.id, self.seconds);
        ensure!(scene.poster(release) == *self, "incompatible poster");
        Ok(scene)
    }
}
