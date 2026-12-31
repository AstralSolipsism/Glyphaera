use crate::{Bridge, Camera, GAUGE, geometry::COPLANAR};
use anyhow::{Result, ensure};
use atlas::{Kind, Sprite};
use bevy::math::{Vec2, Vec3, Vec4, Vec4Swizzles};
use rig::{Disc, Link, Motif, Pose, Route};
use std::{collections::BTreeMap, f32::consts::TAU};

mod drawing;
#[cfg(test)]
mod instances;
mod lights;
mod ornaments;
mod unfold;
pub use unfold::Unfold;
#[cfg(test)]
mod routes;
#[cfg(test)]
mod styles;

pub(crate) use drawing::{
    BORDER_SCALE, Ink, MIN_SEAL_PX, RIM_DEPTH, RIM_LENGTH, edges, interior, planar_seal_count,
    seal_count, validate_planar,
};

// The enclosing plate and the index of the mount occupied by this view.
pub(crate) type Parent<'a> = (&'a Pose, Camera, usize);

type Sprites = BTreeMap<String, Sprite>;
const LETTERS: [&str; 9] = ["L", "U", "N", "A", "A", "S", "T", "R", "A"];
const RUNES: [&str; 5] = ["quill", "blackletter", "venus", "L", "S"];
pub(super) const LACE: [&str; 4] = ["arch", "scroll", "rosette", "guard"];
pub(super) const CROWN: [&str; 4] = ["needle", "spire", "wing", "pendant"];
pub(super) const TILES: [&str; 2] = ["chart", "hatch"];
const VINES: [&str; 3] = ["cloud", "thorn", "wisp"];
pub(super) const SEALS: [&str; 10] = [
    "latch",
    "iris",
    "chalice",
    "spireSeal",
    "hourglass",
    "oracle",
    "trident",
    "eclipse",
    "lyre",
    "gate",
];
const CRESTS: [&str; 4] = ["hound", "owl", "nest", "sphere"];
// Full-detail budget for generation, clearance and motion planning.
pub(crate) const MIN_INSTANCE_RADIUS_PX: f32 = 48.;

// Fade the existing engraving before its supporting lines. At zero the
// parent still draws the original seat and routes, including any openings.
fn fade_in(px: f32, start: f32, end: f32) -> f32 {
    let t = ((px - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy)]
struct Visibility {
    structure: f32,
    detail: f32,
}

impl Visibility {
    const FULL: Self = Self {
        structure: 1.,
        detail: 1.,
    };

    fn scaled(self, weight: f32) -> Self {
        Self {
            structure: self.structure * weight,
            detail: self.detail * weight,
        }
    }

    fn mounted(self, px: f32) -> Self {
        let skeleton = MIN_INSTANCE_RADIUS_PX * 0.5;
        Self {
            structure: self.structure * fade_in(px, MIN_SEAL_PX, skeleton),
            detail: self.detail * fade_in(px, skeleton, MIN_INSTANCE_RADIUS_PX),
        }
    }
}

// Authored minima remain lower bounds. A zero minimum is unconditional.
fn detail_weight(px: f32, minimum: f32) -> f32 {
    if minimum == 0. {
        1.
    } else {
        fade_in(px, minimum, minimum * 1.25)
    }
}

const FLARE: f32 = 6.;
const WATCH: f32 = 9.;
const LUNATION: f32 = 10.;
const INTAGLIO: f32 = 11.;
const CORONA: f32 = 12.;
const CREST: f32 = 13.;
const PLATE: f32 = 20.;
const BEAM: f32 = 21.;
const ROUND: f32 = 25.;

fn lace_sectors(span: f32) -> Option<u32> {
    [4, 6]
        .into_iter()
        .find(|&n| (span - TAU / n as f32).abs() <= 1e-6)
}

#[test]
fn lace_tiles_a_full_turn() {
    assert_eq!(lace_sectors(60_f32.to_radians() + f32::EPSILON), Some(6));
    assert_eq!(lace_sectors(90_f32.to_radians()), Some(4));
    assert_eq!(lace_sectors(56_f32.to_radians()), None);
    assert_eq!(lace_sectors(94_f32.to_radians()), None);
}

pub fn validate_catalog(sprites: &Sprites) -> Result<()> {
    for key in LETTERS.into_iter().chain(RUNES) {
        ensure!(
            sprites.get(key).is_some_and(
                |s| s.kind == Kind::Msdf && s.glyph.as_ref().is_some_and(|g| g.advance > 0.)
            ),
            "missing letter {key}"
        );
    }
    for key in LACE {
        ensure!(
            sprites
                .get(key)
                .filter(|s| s.kind == Kind::Msdf)
                .and_then(|s| s.slice.as_ref())
                .and_then(|s| lace_sectors(s.span))
                .is_some(),
            "missing or invalid slice {key}"
        );
    }
    for key in TILES {
        ensure!(
            sprites
                .get(key)
                .is_some_and(|s| s.kind == Kind::Alpha && s.repeat == Some([true; 2])),
            "missing tile {key}"
        );
    }
    for key in VINES {
        ensure!(
            sprites.get(key).is_some_and(|s| s.kind != Kind::Alpha),
            "missing vine {key}"
        );
    }
    for key in CRESTS
        .into_iter()
        .chain(CROWN)
        .chain(SEALS)
        .chain(["cipher", "cap", "corner", "wheel", "hand", "roman", "braid"])
    {
        ensure!(
            sprites.get(key).is_some_and(|s| s.kind == Kind::Msdf),
            "missing engraving {key}"
        );
    }
    Ok(())
}

pub fn validate_drawing(drawing: &rig::Drawing) -> Result<()> {
    for key in drawing
        .edging
        .iter()
        .chain(drawing.paths.iter().flat_map(|p| &p.seal))
        .chain(drawing.regions.iter().flat_map(|r| &r.seals))
    {
        ensure!(SEALS.contains(&key.as_str()), "not a seal: {key}");
    }
    Ok(())
}

pub fn validate_roles(formation: &rig::Formation) -> Result<()> {
    for local in formation.definitions() {
        validate_roles(local)?;
    }
    // Each role reuses the same validated atlas catalog as the score.
    for motif in formation.motifs() {
        if let Motif::Drawing(drawing) = motif {
            validate_drawing(drawing)?;
        }
        if let Motif::Slice(key) = motif {
            ensure!(LACE.contains(&key.as_str()), "not a lace slice: {key}");
        }
    }
    for child in formation.children() {
        if let Some(key) = &child.seal {
            ensure!(SEALS.contains(&key.as_str()), "not a seal: {key}");
        }
        if let Some(key) = &child.tile {
            ensure!(TILES.contains(&key.as_str()), "not a tile: {key}");
        }
        if let Some(tip) = &child.finial {
            ensure!(
                CROWN.contains(&tip.sprite.as_str()),
                "not a finial: {}",
                tip.sprite
            );
        }
    }
    Ok(())
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    clip: [f32; 4],
    uv: [f32; 2],
    ink: [f32; 4],
    params: [f32; 4],
    local: [f32; 2],
    visibility: f32,
}

#[derive(Clone, Copy)]
struct Corner {
    anchor: Vec4,
    clip: Vec4,
    uv: Vec2,
    local: Vec2,
}

impl Corner {
    fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            anchor: self.anchor.lerp(other.anchor, t),
            clip: self.clip.lerp(other.clip, t),
            uv: self.uv.lerp(other.uv, t),
            local: self.local.lerp(other.local, t),
        }
    }
}

// Reuse the two clipping buffers at each level for all faces and frames.
#[derive(Default)]
struct Splitter {
    plane: Vec4,
    bias: f32,
    back: Vec<Corner>,
    front: Vec<Corner>,
}

impl Splitter {
    // Peel off convex pieces while clipping to the inside of all planes.
    fn intersect(
        &mut self,
        mut face: Vec<Corner>,
        planes: &[Vec4],
        mut outside: impl FnMut(&[Corner]),
    ) -> Option<Vec<Corner>> {
        for &plane in planes {
            if face.iter().all(|v| plane.dot(v.anchor) <= 0.) {
                continue;
            }
            self.plane = plane;
            self.split(&face);
            if self.front.len() >= 3 {
                outside(&self.front);
            }
            if self.back.len() < 3 {
                return None;
            }
            std::mem::swap(&mut face, &mut self.back);
        }
        Some(face)
    }

    fn split(&mut self, face: &[Corner]) {
        self.back.clear();
        self.front.clear();
        let mut a = face[face.len() - 1];
        let mut da = self.plane.dot(a.anchor);
        for &b in face {
            let db = self.plane.dot(b.anchor);
            if da * db < 0. {
                let cut = a.lerp(b, da / (da - db));
                self.back.push(cut);
                self.front.push(cut);
            }
            if db <= 0. {
                self.back.push(b);
            }
            if db >= 0. {
                self.front.push(b);
            }
            (a, da) = (b, db);
        }
    }
}

// Along any view ray the number of planes behind a point can only increase
// toward the eye. Reserve the intervening slots for the planes themselves:
// their engravings, masks and coplanar details retain the authored order.
fn partition(
    face: &[Corner],
    mut planes: &mut [Splitter],
    layers: &mut [Vec<Vertex>],
    ink: [f32; 4],
    params: [f32; 4],
    visibility: f32,
) {
    let mut rank = 0;
    while let Some((splitter, rest)) = planes.split_first_mut() {
        let mut near = false;
        let mut far = false;
        for v in face {
            let d = splitter.plane.dot(v.anchor);
            near |= d > COPLANAR;
            far |= d < -COPLANAR;
        }
        match (near, far) {
            (true, true) => {
                splitter.split(face);
                partition(
                    &splitter.back,
                    rest,
                    &mut layers[rank..],
                    ink,
                    params,
                    visibility,
                );
                partition(
                    &splitter.front,
                    rest,
                    &mut layers[rank + 2..],
                    ink,
                    params,
                    visibility,
                );
                return;
            }
            (true, false) => rank += 2,
            (false, false) => rank += 1,
            (false, true) => {}
        }
        planes = rest;
    }
    for edge in face[1..].windows(2) {
        layers[rank].extend([face[0], edge[0], edge[1]].map(|v| Vertex {
            clip: v.clip.into(),
            uv: v.uv.into(),
            local: v.local.into(),
            ink,
            params,
            visibility,
        }));
    }
}

pub struct Batch {
    // The manual comparison toggles the loaded score, even in a mixed batch.
    pub assembled: bool,
    pub ink_only: bool,
    vertices: Vec<Vertex>,
    planes: Vec<Splitter>,
    layers: Vec<Vec<Vertex>>,
    sprites: Sprites,
}

#[derive(Clone, Copy)]
struct View<'a> {
    pose: &'a Pose,
    camera: Camera,
    spin: f32,
    base: usize,
    assembled: bool,
    parent: Option<Parent<'a>>,
    visibility: Visibility,
}

impl<'a> View<'a> {
    fn root(pose: &'a Pose, size: [u32; 2]) -> Self {
        Self {
            pose,
            camera: Camera::new(pose, size),
            spin: 0.,
            base: 0,
            assembled: pose.formation.assembled(),
            parent: None,
            visibility: Visibility::FULL,
        }
    }

    fn children(self, size: Vec2) -> impl Iterator<Item = Self> {
        self.pose.instances.iter().filter_map(move |(seat, local)| {
            let camera = self.camera.mounted(self.pose.satellites[*seat]);
            let visibility = self.visibility.mounted(camera.pixel_radius(size));
            (visibility.structure > 0.).then_some(Self {
                pose: local,
                camera,
                spin: self.spin + self.pose.satellites[*seat].spin,
                visibility,
                parent: Some((self.pose, self.camera, *seat)),
                ..self
            })
        })
    }
}

impl Batch {
    pub fn new(sprites: Sprites) -> Self {
        Self {
            assembled: false,
            ink_only: false,
            vertices: Vec::new(),
            planes: Vec::new(),
            layers: Vec::new(),
            sprites,
        }
    }

    // Collect all visible planes before emitting any faces. A foreground
    // sub-ring can cut a parent bridge or pass behind a sibling's plate.
    fn views<'a>(&mut self, pose: &'a Pose, size: [u32; 2]) -> Vec<View<'a>> {
        let mut root = View::root(pose, size);
        root.assembled ^= self.assembled;
        let mut views = Vec::new();
        let count = self.collect(
            root,
            &mut views,
            Vec2::from_array(size.map(|n| n as f32)),
            1 - pose.rings.len() as isize,
        );
        self.planes.truncate(count);
        self.layers.resize_with(count * 2 + 1, Vec::new);
        views
    }

    fn collect<'a>(
        &mut self,
        view: View<'a>,
        views: &mut Vec<View<'a>>,
        size: Vec2,
        first_layer: isize,
    ) -> usize {
        views.push(view);
        let View {
            pose, camera, base, ..
        } = view;
        let mut count =
            base + pose.rings.len() + pose.satellites.len() + usize::from(pose.bowl.is_some());
        if count > self.planes.len() {
            self.planes.resize_with(count, Splitter::default);
        }
        // Resolve the flat stack gradually, before all the planes tie.
        // Shift only sorting depth (z/w), never the projected geometry.
        // The bezel and bridges share zero, satellites sit above the rings.
        // A 0.003 step in normalized depth is about one rail gauge on
        // either side of the common plane. It vanishes at full extension.
        let step = 0.003 * (1. - pose.extrude).powi(2);
        for (i, (splitter, mut plane)) in self.planes[base..count]
            .iter_mut()
            .zip(camera.planes(pose))
            .enumerate()
        {
            splitter.bias = (first_layer + i.min(pose.rings.len()) as isize) as f32 * step;
            plane.w += plane.z * splitter.bias;
            splitter.plane = plane;
        }
        // The back ring rests on the seat when the score goes flat.
        let seat_layer = first_layer + pose.rings.len() as isize;
        for mut child in view.children(size) {
            child.base = count;
            count = self.collect(child, views, size, seat_layer);
        }
        count
    }

    fn pen<'a>(&'a mut self, view: View<'a>, size: [u32; 2]) -> Pen<'a> {
        let View {
            pose, camera, base, ..
        } = view;
        let bias = self.planes[base + pose.rings.len() - 1].bias;
        Pen {
            assembled: view.assembled,
            parent: view.parent.filter(|_| view.assembled),
            visibility: view.visibility,
            base,
            bias,
            globe: pose.layout.z.clamp(0., 1.),
            full: pose.crests[3],
            seconds: pose.seconds,
            silver: pose.silver,
            accent: pose.accent,
            sweep: pose.sweep,
            turns: pose.light_turn,
            ..self.brush(camera, size)
        }
    }

    fn brush(&mut self, camera: Camera, size: [u32; 2]) -> Pen<'_> {
        Pen {
            assembled: true,
            parent: None,
            visibility: Visibility::FULL,
            ink_only: self.ink_only,
            base: 0,
            camera,
            bias: 0.,
            globe: 0.,
            full: 0.,
            seconds: 0.,
            style: None,
            silver: Vec3::ONE,
            intensity: 1.,
            accent: Vec3::ZERO,
            sweep: 0.,
            turns: 0.,
            size: Vec2::from(size.map(|n| n as f32)),
            planes: &mut self.planes,
            layers: &mut self.layers,
            sprites: &self.sprites,
        }
    }

    pub fn planar(&mut self, asset: &crate::Planar, wire: bool) -> &[Vertex] {
        self.print_layers(asset, wire, |_| {});
        &self.vertices
    }

    fn print_layers(&mut self, asset: &crate::Planar, wire: bool, mut end: impl FnMut(usize)) {
        // One paint list, in document order. No spatial partitions or depth sort.
        self.planes.clear();
        self.layers.resize_with(1, Vec::new);
        self.layers[0].clear();
        let size = asset.size();
        let mut pen = self.brush(Camera::pixels(size), size);
        pen.ink_only = true;
        if !wire {
            pen.palette(asset.style());
        }
        for (layer, (_, center, angle)) in asset.layers().iter().zip(asset.placements()) {
            let d = Disc {
                center: Vec2::from(center).extend(0.),
                rotation: bevy::math::Quat::from_rotation_z(angle),
                radius: layer.radius,
                spin: 0.,
                opacity: 1.,
            };
            if layer.cover {
                pen.dial(d, [PLATE, 0., 0., 0.]);
            }
            if !wire && let Some(detail) = &layer.detail {
                pen.drawing(
                    Disc {
                        radius: interior(d.radius, layer.drawing.border),
                        ..d
                    },
                    detail,
                    None,
                    false,
                );
            }
            pen.drawing(d, &layer.drawing, None, wire);
            end(pen.layers[0].len());
        }
        self.vertices.clear();
        self.vertices.append(&mut self.layers[0]);
    }

    pub fn build(&mut self, pose: &Pose, size: [u32; 2]) -> &[Vertex] {
        for view in self.views(pose, size) {
            self.paint(view, size);
        }
        self.finish()
    }

    fn finish(&mut self) -> &[Vertex] {
        self.vertices.clear();
        for layer in &mut self.layers {
            self.vertices.append(layer);
        }
        &self.vertices
    }

    fn paint(&mut self, view: View, size: [u32; 2]) {
        let View { pose, base, .. } = view;
        let mut pen = self.pen(view, size);
        let origin = pen.bias;
        let (vines, wire) = match pose.motifs().next() {
            Some(Motif::Drawing(d)) => (false, d.wireframe),
            _ => (true, false),
        };
        if !vines
            && !wire
            && let Some(style) = pose.formation.style()
        {
            pen.palette(style);
        }
        if vines {
            pen.vine(pose, 0);
        }
        for (i, (&d, motif)) in pose.rings.iter().zip(pose.motifs()).enumerate() {
            pen.bias = pen.planes[base + i].bias;
            pen.ring_face(d, i, motif, pose);
            // Stay on the ring's plane before the vine switches to the rear dial.
            if matches!(motif, Motif::Spokes | Motif::Lace | Motif::Slice(_)) {
                let opening = pose.extrude * (1. - pose.extrude);
                pen.corona(d, 0.45 * pen.sweep + 2.6 * opening);
            }
            match motif {
                Motif::Drawing(drawing) => pen.drawing(d, drawing, Some(pose), drawing.wireframe),
                Motif::Spokes => pen.spokes(d),
                Motif::Letters => pen.inscription(d, LETTERS, 12),
                Motif::Slice(key) => pen.lace(d, &pen.sprites[key], 1., pose.crests[0]),
                Motif::Lace => {
                    for (key, weight) in LACE.into_iter().zip(pose.lace) {
                        if weight > 0. {
                            pen.lace(d, &pen.sprites[key], weight, pose.crests[0]);
                        }
                    }
                }
                Motif::Knot => pen.knot(d, pose),
                Motif::Star => pen.star(d, 7),
                Motif::Bezel => pen.bezel(d, pose),
            }
            if vines && i == 2.min(pose.rings.len() - 1) {
                pen.vine(pose, 1);
            }
        }
        if vines {
            pen.vine(pose, 2);
        }
        pen.bias = origin;
        for (link, route) in pose.routes() {
            pen.route(link, route, wire);
        }
        if !pose.satellites.is_empty() {
            pen.bias = pen.planes[base + pose.rings.len()].bias;
        }
        let mut discs = pose.satellites.iter().copied();
        for (i, (chain, d)) in pose.formation.chains().zip(&mut discs).enumerate() {
            pen.satellite(d, i, pose, chain);
        }
        for (d, child) in discs.zip(pose.formation.children()) {
            pen.child(d, child, pose.mask, wire);
            if !wire && !child.etch.is_empty() {
                pen.etch(d, pose, &child.etch, view.spin);
            }
        }
        pen.bands(pose);
        pen.bias = origin;
        if !matches!(pose.motifs().last(), Some(Motif::Drawing(_))) {
            let core = pose.core();
            pen.dial(
                Disc {
                    radius: 0.285,
                    ..core
                },
                [3., pose.moon, pose.crests[0], pose.seconds],
            );
            for (i, (key, weight)) in CRESTS.into_iter().zip(pose.crests).enumerate() {
                if weight > 0. {
                    let s = &pen.sprites[key];
                    let p = unit_square().map(|xy| core.point(xy * 0.246));
                    pen.quad(
                        p,
                        s.uv,
                        pose.moon,
                        [CREST + i as f32, s.px_range, weight, pose.noise],
                    );
                }
            }
        }
    }
}

struct Pen<'a> {
    parent: Option<Parent<'a>>,
    visibility: Visibility,
    assembled: bool,
    ink_only: bool,
    base: usize,
    camera: Camera,
    bias: f32,
    globe: f32,
    full: f32,
    seconds: f32,
    sprites: &'a Sprites,
    style: Option<rig::Style>,
    silver: Vec3,
    intensity: f32,
    accent: Vec3,
    sweep: f32,
    turns: f32,
    size: Vec2,
    planes: &'a mut [Splitter],
    layers: &'a mut [Vec<Vertex>],
}

fn unit_square() -> [Vec2; 4] {
    [
        Vec2::new(-1., 1.),
        Vec2::ONE,
        Vec2::new(1., -1.),
        Vec2::NEG_ONE,
    ]
}

fn polar(a: f32, r: f32) -> Vec2 {
    Vec2::from_angle(a) * r
}

#[cfg(test)]
fn layers_at(
    pose: &Pose,
    source: Option<usize>,
    plane: usize,
    paint: impl FnOnce(&mut Pen),
) -> [Vec<Vertex>; 3] {
    let mut batch = Batch::new(Sprites::new());
    let view = batch.views(pose, crate::POSTER_SIZE)[0];
    let mut pen = batch.pen(view, crate::POSTER_SIZE);
    if let Some(i) = source {
        pen.bias = pen.planes[i].bias;
    }
    // Isolate the chosen disc's back, coplanar and front layers.
    pen.planes = &mut pen.planes[plane..=plane];
    paint(&mut pen);
    std::array::from_fn(|i| std::mem::take(&mut batch.layers[i]))
}

#[cfg(test)]
fn fixture_pack(config: &[u8]) -> anyhow::Result<crate::Pack> {
    crate::Pack::with_formation(
        include_bytes!("../tests/fixture/atlas.json"),
        include_bytes!("../tests/fixture/atlas.png"),
        config,
    )
}

#[cfg(test)]
fn fixture_batch() -> Batch {
    Batch::new(fixture_pack(rig::DEFAULT_FORMATION).unwrap().atlas.sprites)
}

#[test]
fn configured_motif_and_chain_change_the_vertex_batch() {
    let mut batch = fixture_batch();
    let mut vertices = |config: &serde_json::Value| {
        let formation = rig::Formation::parse(&serde_json::to_vec(config).unwrap()).unwrap();
        let pose = rig::Rig::with_formation(rig::Phase::Quarter, formation).pose(5.25);
        batch.build(&pose, crate::POSTER_SIZE).len()
    };
    let mut config: serde_json::Value = serde_json::from_slice(rig::DEFAULT_FORMATION).unwrap();
    let original = vertices(&config);
    config["rings"][4]["motif"] = "letters".into();
    let letters = vertices(&config);
    assert!(letters > original);
    config["satellites"][3]["chain"]["count"] = 3.into();
    assert!(vertices(&config) > letters);
}

#[cfg(test)]
fn sprite_params(batch: &Batch, key: &str, kind: f32) -> Option<[f32; 4]> {
    let uv = &batch.sprites[key].uv[..2];
    batch
        .vertices
        .iter()
        .find(|v| v.params[0] == kind && v.uv == uv && v.ink[3] > 0.)
        .map(|v| v.params)
}

#[test]
fn configured_faces_and_ornaments_follow_their_motifs() {
    let render = |config: &serde_json::Value, slots: &[f32]| {
        let mut batch = fixture_batch();
        let formation = rig::Formation::parse(&serde_json::to_vec(config).unwrap()).unwrap();
        let mut pose = rig::Rig::with_formation(rig::Phase::New, formation).pose(2.75);
        pose.sweep = 1.;
        let vertices = batch.build(&pose, crate::POSTER_SIZE);
        assert_eq!(pose.rings.len(), slots.len());
        for (ring, &slot) in pose.rings.iter().zip(slots) {
            let detail = if slot == 1. { pose.mask } else { pose.arc };
            assert!(
                vertices
                    .iter()
                    .any(|v| v.params == [1., ring.spin, detail, slot]),
                "slot {slot}"
            );
            assert_eq!(
                vertices
                    .iter()
                    .any(|v| v.params[0] == CORONA && v.params[3] == 0.055 / ring.radius),
                matches!(slot, 0. | 2.)
            );
        }
        batch
    };
    let mut config: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../rig/trine.json")).unwrap();
    let sprite = |batch: &Batch, key: &str, kind| {
        sprite_params(batch, key, kind).unwrap_or_else(|| panic!("missing {key}"))
    };
    let trine = render(&config, &[0., 1., 2., 5.]);
    assert!(sprite(&trine, "rosette", 5.)[2] > 0.);
    sprite(&trine, "chart", 7.);
    sprite(&trine, "oracle", INTAGLIO);
    sprite(&trine, "needle", 5.);

    // Remove the spokes so only the north child's finial can supply the needle.
    let original: serde_json::Value = serde_json::from_slice(rig::DEFAULT_FORMATION).unwrap();
    config["satellites"] = serde_json::json!([original["satellites"][0]]);
    config["rings"][0]["motif"] = "star".into();
    config["rings"].as_array_mut().unwrap().swap(1, 2);
    let mixed = render(&config, &[4., 2., 1., 5.]);
    sprite(&mixed, "latch", 5.);
    sprite(&mixed, "needle", 5.);

    for key in ["satellites", "children", "bands", "links"] {
        config[key] = serde_json::json!([]);
    }
    config["rings"] = serde_json::json!([config["rings"][3]]);
    let minimal = render(&config, &[5.]);
    sprite(&minimal, "thorn", 5.);
}

#[test]
fn meridian_splits_around_the_lunar_plane() {
    let mut pose = rig::Rig::new(rig::Phase::Gibbous).pose(7.75);
    let ring = pose.rings[1];
    for yaw in [pose.yaw, 38_f32.to_radians(), 142_f32.to_radians()] {
        pose.yaw = yaw;
        let camera = Camera::new(&pose, crate::POSTER_SIZE);
        let [back, moon, front] = layers_at(&pose, None, 5, |pen| {
            pen.ring_face(ring, 1, &Motif::Letters, &pose);
            pen.dial(pose.rings[5], [3., pose.moon, 0., 0.]);
        });
        assert_eq!(moon.len(), 6);
        assert!(moon.iter().all(|v| v.params[0] == 3.));
        for (side, vertices) in [(-1., back), (1., front)] {
            assert!(vertices.len() >= 6);
            for v in vertices {
                assert_eq!(v.params[2], pose.mask);
                // The moon is at world Z=0. New cut vertices must still
                // sample the same local point on the original textured disc.
                let p = ring.point(Vec2::from(v.uv) * ring.radius);
                assert!(side * yaw.cos().signum() * p.z >= -1e-5);
                assert!(camera.clip(p).abs_diff_eq(v.clip.into(), 1e-5));
                assert!((Vec2::from(v.local) * 1.06).abs_diff_eq(v.uv.into(), 1e-5));
            }
        }
    }
}

#[test]
fn rings_and_satellites_keep_their_order_across_the_flat_beat() {
    let mut rig = rig::Rig::new(rig::Phase::Gibbous);
    rig.select(rig::Phase::Quarter, 0.);
    for t in [0.95 - 1. / 60., 0.95, 2.25, 2.25 + 1. / 60.] {
        let pose = rig.pose(t);
        let lace = |pen: &mut Pen| pen.ring_face(pose.rings[2], 2, &Motif::Lace, &pose);
        for (plane, expected) in [(2, [0, 6, 0]), (3, [6, 0, 0])] {
            let layers = layers_at(&pose, Some(2), plane, lace);
            assert_eq!(
                layers.each_ref().map(Vec::len),
                expected,
                "lace vs plane {plane} at {t}"
            );
        }
        let [behind, tied, front] = layers_at(&pose, None, 3, |pen| {
            pen.ring_face(pose.rings[5], 5, &Motif::Bezel, &pose);
        });
        assert!(behind.is_empty() && tied.is_empty());
        assert_eq!(front.len(), 6, "bezel split at {t}");
        let iris = pose.satellites[1];
        let layers = layers_at(&pose, Some(pose.rings.len()), 5, |pen| {
            pen.dial(iris, [2., iris.spin, pose.mask, 0.]);
        });
        assert_eq!(
            layers.each_ref().map(Vec::len),
            [0, 0, 6],
            "iris vs bezel at {t}"
        );
    }
}

#[test]
fn satellite_changes_sides_when_viewed_from_behind() {
    let mut pose = rig::Rig::new(rig::Phase::Quarter).pose(5.25);
    let glass = pose.satellites[4];
    for (yaw, expected) in [(0., [0, 0, 6]), (TAU * 0.5, [6, 0, 0])] {
        pose.yaw = yaw;
        let layers = layers_at(&pose, None, 5, |pen| {
            pen.dial(glass, [2., glass.spin, pose.mask, 0.])
        });
        assert_eq!(layers.each_ref().map(Vec::len), expected);
    }
}

#[test]
fn flare_stays_on_its_tilted_satellite() {
    let pose = rig::Rig::new(rig::Phase::Gibbous).pose(7.75);
    for (i, d) in pose.satellites.iter().enumerate() {
        let layers = layers_at(&pose, None, pose.rings.len() + i, |pen| {
            pen.flare(d.center, d.radius * 0.17, d.opacity);
        });
        assert_eq!(layers.each_ref().map(Vec::len), [0, 6, 0]);
    }
}

#[test]
fn ink_only_suppresses_marks_and_travelling_light() {
    let mut rig = rig::Rig::new(rig::Phase::New);
    rig.select(rig::Phase::Gibbous, 0.);
    let pose = rig.pose(1.6);
    let mut batch = fixture_batch();
    for ink_only in [false, true] {
        batch.ink_only = ink_only;
        let vertices = batch.build(&pose, crate::POSTER_SIZE);
        for kind in [FLARE, CORONA] {
            assert_eq!(
                vertices.iter().any(|v| v.params[0] == kind),
                !ink_only,
                "kind {kind}"
            );
        }
        assert!(vertices.iter().any(|v| v.params[0] == 0.));
    }
}

#[test]
fn travelling_light_follows_the_gate_and_recedes_at_rest() {
    let mut rig = rig::Rig::new(rig::Phase::New);
    rig.select(rig::Phase::Gibbous, 0.);
    for t in [0., 0.95, 1.3, 1.8, 2.25, 3.6] {
        let pose = rig.pose(t);
        let gate = pose.signets().next().unwrap().2;
        let [back, face, front] = layers_at(&pose, None, 5, |pen| pen.corona(gate, pen.sweep));
        assert!(back.is_empty() && front.is_empty());
        if t == 0. || t == 3.6 {
            assert!(face.is_empty());
            continue;
        }
        let [kind, x, y, _] = face[0].params;
        assert_eq!(kind, CORONA);
        assert!(face[0].ink[3] > 0.5);
        let head = Vec2::new(x, y);
        assert!(head.abs_diff_eq(Vec2::from_angle(gate.spin + TAU * t as f32 / 1.3), 1e-5));
        let clip = Camera::new(&pose, crate::POSTER_SIZE).clip(gate.point(head * gate.radius));
        let spark = &face[6..];
        assert!(spark.iter().all(|v| v.params[0] == FLARE));
        let center = (Vec4::from(spark[0].clip) + Vec4::from(spark[2].clip)) * 0.5;
        assert!(center.abs_diff_eq(clip, 1e-5));
    }
}

#[test]
fn diagonal_cut_keeps_both_corners_on_each_half() {
    let mut pose = rig::Rig::new(rig::Phase::Gibbous).pose(7.75);
    pose.tilt = 0.;
    pose.yaw = 0.;
    let layers = layers_at(&pose, None, 5, |pen| {
        let points = unit_square().map(|p| p.extend((p.x + p.y) * 0.25));
        pen.quad(points, [-1., 1., 1., -1.], 1., [0.; 4]);
    });
    assert_eq!(layers.each_ref().map(Vec::len), [3, 0, 3]);
}

#[test]
fn wide_stroke_reaches_zero_coverage_inside_quad() {
    let pose = rig::Rig::new(rig::Phase::Quarter).pose(0.);
    let center = pose.rings[5].center;
    let [back, vertices, front] = layers_at(&pose, None, 5, |pen| {
        pen.line(center, center + Vec3::X, 1., 2.4);
    });
    assert!(back.is_empty() && front.is_empty());
    let top = vertices[0];
    let bottom = vertices[5];
    let pixels = (top.clip[1] - bottom.clip[1]) / top.clip[3] * crate::POSTER_SIZE[1] as f32 * 0.5;
    assert!(top.uv[1] <= -1.7 && bottom.uv[1] >= 1.7);
    assert!((pixels - (bottom.uv[1] - top.uv[1])).abs() < 1e-5);
}

impl Pen<'_> {
    fn palette(&mut self, style: rig::Style) {
        self.style = Some(style);
        self.silver = match style {
            rig::Style::Amber => Vec3::new(1., 0.73, 0.39),
            rig::Style::Frost => Vec3::new(0.55, 0.88, 1.),
        };
    }

    fn corners(
        &self,
        anchors: [Vec4; 4],
        points: [Vec4; 4],
        [u, v, s, t]: [f32; 4],
    ) -> [Corner; 4] {
        let uv = [[u, v], [s, v], [s, t], [u, t]];
        [0, 1, 2, 3].map(|i| Corner {
            anchor: anchors[i] - Vec4::Z * (anchors[i].w * self.bias),
            clip: points[i],
            uv: uv[i].into(),
            local: unit_square()[i],
        })
    }

    fn emit(
        &mut self,
        anchors: [Vec4; 4],
        points: [Vec4; 4],
        uv: [f32; 4],
        alpha: f32,
        params: [f32; 4],
    ) {
        self.emit_face(&self.corners(anchors, points, uv), alpha, params);
    }

    fn emit_face(&mut self, face: &[Corner], alpha: f32, mut params: [f32; 4]) {
        let visibility = match params[0] {
            5. | FLARE | 7. | 8. | INTAGLIO | CORONA => self.visibility.detail,
            _ => self.visibility.structure,
        };
        if visibility == 0. {
            return;
        }
        // Light only the surviving strokes and MSDF coverage. The same
        // depth partition therefore masks the ink and its bloom source.
        if let Some(style) = self.style
            && matches!(params[0], 0. | 5. | 8. | INTAGLIO)
        {
            params[2] = match params[0] {
                0. => 0.12 * params[1].min(3.),
                INTAGLIO => 0.46,
                _ => 0.28,
            } * self.intensity;
            params[3] = (style == rig::Style::Amber) as u8 as f32;
        }
        let ink = if matches!(params[0], FLARE | CORONA) {
            self.accent
        } else {
            self.silver * self.intensity
        };
        partition(
            face,
            self.planes,
            self.layers,
            ink.extend(alpha).into(),
            params,
            visibility,
        );
    }

    fn quad(&mut self, points: [Vec3; 4], uv: [f32; 4], alpha: f32, params: [f32; 4]) {
        let clip = points.map(|p| self.camera.clip(p));
        self.emit(clip, clip, uv, alpha, params);
    }

    fn dial(&mut self, d: Disc, params: [f32; 4]) {
        let extent = match params[0] {
            // The rim width stays in pixels even on the smallest star points.
            PLATE => {
                let radius = self.camera.mounted(d).pixel_radius(self.size);
                (1. + 2. / radius.max(1.)).max(1.06)
            }
            2. | WATCH => 1.06 + params[3],
            _ => 1.06,
        };
        self.quad(
            unit_square().map(|xy| d.point(xy * d.radius * extent)),
            [-extent, extent, extent, -extent],
            d.opacity,
            params,
        );
    }

    fn ring_face(&mut self, d: Disc, i: usize, motif: &Motif, pose: &Pose) {
        // silver.wgsl selects the dial by motif. Only the pulse follows stack order.
        let (slot, detail) = match motif {
            Motif::Drawing(_) => return,
            Motif::Spokes => (0., pose.arc),
            Motif::Letters => (1., pose.mask),
            Motif::Lace | Motif::Slice(_) => (2., pose.arc),
            Motif::Knot => (3., pose.arc),
            Motif::Star => (4., pose.arc),
            Motif::Bezel => (5., pose.arc),
        };
        let wave = 0.5 + 0.5 * (pose.seconds * 1.5 - i as f32 * 1.4).cos();
        let opacity = d.opacity * (1. - 0.24 * pose.crests[2] * (1. - wave));
        self.dial(Disc { opacity, ..d }, [1., d.spin, detail, slot]);
    }

    fn mark(&mut self, p: Vec3, r: f32, alpha: f32, index: usize) {
        let wave = lights::star_light(self.seconds, self.full, index);
        self.point_light(
            p,
            r * (1. + 0.17 * wave),
            alpha * (1. - 0.19 * (self.full - wave)),
            [FLARE, self.full, wave, 0.],
        );
    }

    fn flare(&mut self, p: Vec3, r: f32, alpha: f32) {
        self.point_light(p, r, alpha, [FLARE, 0., 0., 0.]);
    }

    fn point_light(&mut self, p: Vec3, r: f32, alpha: f32, params: [f32; 4]) {
        if self.ink_only {
            return;
        }
        // The glow spreads in world XY, but only its center sits on the disc.
        self.emit(
            [self.camera.clip(p); 4],
            unit_square().map(|xy| self.camera.clip(p + xy.extend(0.) * r)),
            [-1., 1., 1., -1.],
            alpha,
            params,
        );
    }

    fn corona(&mut self, d: Disc, power: f32) {
        if !self.ink_only && power > 0. {
            let angle = d.spin + self.turns * TAU;
            let head = Vec2::from_angle(angle);
            let width = 0.055 / d.radius;
            let extent = 1. + width * 2.;
            self.quad(
                unit_square().map(|xy| d.point(xy * d.radius * extent)),
                [-extent, extent, extent, -extent],
                d.opacity * power,
                [CORONA, head.x, head.y, width],
            );
            self.flare(d.point(head * d.radius), 0.098, d.opacity * power);
        }
    }

    fn line(&mut self, a: Vec3, b: Vec3, alpha: f32, width: f32) {
        self.segment(a, b, alpha, width, &[]);
    }

    fn segment(&mut self, a: Vec3, b: Vec3, alpha: f32, width: f32, masks: &[drawing::Mask]) {
        let (a, b) = (self.camera.clip(a), self.camera.clip(b));
        let delta = (b.xy() / b.w - a.xy() / a.w) * self.size;
        // stroke() fades to zero half a pixel beyond each edge.
        let half = (0.5 * width + 0.5).max(1.5);
        let side = (delta.normalize_or_zero().perp() * (2. * half) / self.size)
            .extend(0.)
            .extend(0.);
        // In pixel space a round cap closes sharp joins without a miter
        // extending past the measured contour. No perspective interpolation.
        if self.planes.is_empty() {
            let along = (delta.normalize_or_zero() * (2. * half) / self.size)
                .extend(0.)
                .extend(0.);
            let end = delta.length() * 0.25;
            let corners = [
                a - along + side,
                b + along + side,
                b + along - side,
                a - along - side,
            ];
            let face = self.corners(corners, corners, [-end - half, -half, end + half, half]);
            drawing::Mask::clip(face, masks, |piece| {
                self.emit_face(piece, alpha, [ROUND, width, end, 0.])
            });
            return;
        }
        // Sort by the centerline. The antialiasing fringe has no depth
        // of its own, even on a disc viewed edge-on.
        self.emit(
            [a, b, b, a],
            [
                a + side * a.w,
                b + side * b.w,
                b - side * b.w,
                a - side * a.w,
            ],
            [0., -half, 1., half],
            alpha,
            [0., width, 0., 0.],
        );
    }

    fn route(&mut self, link: Link, route: Route<Disc>, wire: bool) {
        if link.weight <= 0. {
            return;
        }
        let (a, b, w) = (link.start.center, link.end.center, link.weight);
        match route {
            Route::Tangent => self.bridge(link, wire),
            Route::Rib(spec) => self.rib(link, spec, wire),
            Route::Beam {
                gauge,
                branches,
                rim,
            } => {
                for branch in branches {
                    self.line(
                        a.lerp(b, branch.at),
                        branch.to.center,
                        w.min(branch.to.opacity),
                        1.5,
                    );
                }
                // The opaque channel hides coplanar branches up to its rails.
                self.beam(link, gauge, rim);
            }
            Route::Arc { via, width } => {
                self.arc(a, via.center, b, w.min(via.opacity), width);
            }
        }
    }

    fn rib(&mut self, link: Link, spec: rig::Rib, wire: bool) {
        let at = crate::geometry::rib(link, spec);
        let mut pair = at(0.);
        let arch = |s: f32| 0.1 + 0.4 * (2. * s - 1.).powi(6);
        let mut prev = 0.;
        for t in crate::geometry::rail_steps().skip(1) {
            let next = at(t);
            self.line(pair[0], next[0], link.weight, 2.7);
            self.line(pair[1], next[1], link.weight, 1.8);
            if self.assembled && !wire {
                // Keep the window open. Two inner arches meet at each
                // shoulder and recede as the projected rails close.
                let [a, b] = next.map(|p| self.camera.clip(p));
                let width = ((a.xy() / a.w - b.xy() / b.w) * self.size).length() * 0.5;
                let alpha = link.weight * ((width - 5.) / 18.).clamp(0., 1.);
                // Bend the atlas engraving across the head of the arch.
                if prev >= 0.7 && t <= 0.95 && alpha > 0. {
                    let sprite = &self.sprites["wing"];
                    let [u, v, x, y] = sprite.uv;
                    let tex = |s| v + (y - v) * ((s - 0.7) / 0.25);
                    let inset = |[a, b]: [Vec3; 2]| [a.lerp(b, 0.18), a.lerp(b, 0.82)];
                    let [a, b] = inset(pair);
                    let [c, d] = inset(next);
                    self.quad(
                        [a, b, d, c],
                        [u, tex(prev), x, tex(t)],
                        alpha * 0.74,
                        [5., sprite.px_range, 0., 0.],
                    );
                }
                for i in [0, 1] {
                    self.line(
                        pair[i].lerp(pair[1 - i], arch(prev)),
                        next[i].lerp(next[1 - i], arch(t)),
                        alpha,
                        1.5,
                    );
                }
            }
            pair = next;
            prev = t;
        }
    }

    fn beam(&mut self, link: Link, gauge: f32, rim: rig::Rim) {
        let Some([a, b]) = self.camera.beam_span(link.start, link.end, rim) else {
            return;
        };
        let weight = link.weight;
        if gauge == 0. {
            self.line(a, b, weight, 1.5);
            return;
        }
        let side = crate::geometry::beam_side(link.start, link.end, gauge);
        self.quad(
            [a - side, b - side, b + side, a + side],
            [0.; 4],
            weight,
            [BEAM, 0., 0., 0.],
        );
        let inset = |seat: Disc| {
            if rim == rig::Rim::Trim(false) {
                seat.radius
            } else {
                0.
            }
        };
        if self.style.is_some()
            && gauge >= 0.025
            && a.distance(b) > inset(link.start) + inset(link.end) + gauge * 4.
        {
            // A ferrule just outside each plate, on the beam plane.
            let axis = (b - a).normalize_or_zero();
            for (seat, tip, dir) in [(link.start, a, axis), (link.end, b, -axis)] {
                let p = tip + dir * (inset(seat) + gauge);
                self.cap(seat, [p - side * 0.35, p + side * 0.35], weight);
                if matches!(rim, rig::Rim::Sockets(_)) {
                    self.flare(p, gauge * 1.6, weight * 0.55);
                }
            }
        }
        for offset in [side, -side] {
            self.line(a + offset, b + offset, weight, 1.35);
        }
    }

    fn arc(&mut self, a: Vec3, via: Vec3, b: Vec3, weight: f32, width: f32) {
        for [p, q] in crate::geometry::arc_segments(a, via, b, Some(self.size.y)) {
            self.line(p, q, weight, width);
        }
    }

    fn bridge(&mut self, link: Link, wire: bool) {
        let weight = link.weight;
        let bridge = Bridge::arc(link.start, link.end, link.bend);
        let width = if link.bend > 0. { 2.4 } else { 1.35 };
        let progress = (self.turns + link.start.spin / TAU).rem_euclid(1.);
        let power = if wire || self.ink_only {
            0.
        } else {
            self.sweep * weight * (4. * progress * (1. - progress)).powi(2)
        };
        let mut pair = bridge.rails(0.);
        if !wire {
            self.cap(link.start, pair, weight);
        }
        for t in crate::geometry::rail_steps().skip(1) {
            let next = bridge.rails(t);
            self.line(pair[0], next[0], weight * 0.85, 0.85);
            let trail = (1. - (t - progress).abs() * 4.).max(0.);
            self.line(pair[1], next[1], weight, width + 3. * power * trail);
            pair = next;
        }
        if !wire {
            self.cap(link.end, pair, weight);
        }
        if power > 0. && self.style.is_none() {
            let [l, r] = bridge.rails(progress);
            self.flare((l + r) * 0.5, 0.12, power);
        }
    }

    fn spokes(&mut self, d: Disc) {
        let contrast = 1. - self.globe * 0.78;
        for k in 0..24 {
            let a = d.spin + TAU * k as f32 / 24.;
            if k % 3 == 0 {
                let end = d.point(polar(a, 1.17 * d.radius));
                self.line(d.point(polar(a, 0.42 * d.radius)), end, 0.62, 0.6);
                let key = CROWN[(k / 3) % CROWN.len()];
                self.stamp(
                    key,
                    d,
                    polar(a, 1.08 * d.radius),
                    a,
                    Vec2::new(0.18, 0.23) * d.radius,
                    contrast,
                );
                self.mark(d.point(polar(a, 1.08 * d.radius)), 0.072, contrast, k / 3);
            } else {
                self.stamp(
                    "corner",
                    d,
                    polar(a, 1.025 * d.radius),
                    a + TAU / 8.,
                    Vec2::splat(0.075 * d.radius),
                    0.9 * contrast,
                );
            }
        }
    }

    fn star(&mut self, d: Disc, n: usize) {
        for k in 0..n {
            let at = |i| d.point(polar(d.spin + TAU * i as f32 / n as f32, d.radius * 0.91));
            self.line(at(k), at(k + (n - 1) / 2), d.opacity * 0.82, 1.);
            self.mark(at(k), d.radius * 0.069, d.opacity, k + n);
        }
    }

    fn lace(&mut self, d: Disc, s: &Sprite, weight: f32, dark: f32) {
        let slice = s.slice.as_ref().unwrap();
        let [u, v, x, y] = s.uv;
        let sectors = lace_sectors(slice.span).unwrap();
        let span = TAU / sectors as f32;
        for k in 0..sectors {
            let breath = 0.5 + 0.5 * (self.seconds * 1.55 - 0.8).cos();
            let crown = 0.5 + 0.5 * (self.seconds * 1.22 + k as f32 * TAU / sectors as f32).cos();
            let light = dark * (0.06 + 0.38 * breath) + self.full * (0.09 + 0.35 * crown * crown);
            for j in 0..32 {
                let unit = |n| n as f32 / 32.;
                let a = |n| d.spin + span * (k as f32 + unit(n) - slice.axis);
                let tex = |n| u + (x - u) * if k % 2 == 0 { unit(n) } else { 1. - unit(n) };
                let at = |n, r| d.point(polar(a(n), d.radius * r));
                self.quad(
                    [at(j, 0.98), at(j + 1, 0.98), at(j + 1, 0.83), at(j, 0.83)],
                    [tex(j), v, tex(j + 1), y],
                    0.8 * weight,
                    [5., s.px_range, light, self.full],
                );
            }
        }
    }
}
