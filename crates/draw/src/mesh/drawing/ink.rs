//! Project the dressed drawing at poster scale without requiring an atlas or GPU.
//! Tile values estimate ink area before depth sorting, texture sampling and bloom.
use super::{
    Area, BORDER_SCALE, BORDER_SLOT, Disk, MIN_SEAL_PX, Stroke, clearance, detail_weight,
    legibility, polar, rail_channel, stroke_width,
};
use crate::{Camera, POSTER_SIZE, mesh::View};
use bevy::math::Vec2;
use rig::{Disc, Drawing, Motif, Pose, Shape};
use std::f32::consts::TAU;

const TILE: usize = 48;
const COLS: usize = POSTER_SIZE[0] as usize / TILE;
const ROWS: usize = POSTER_SIZE[1] as usize / TILE;

pub(crate) struct Ink {
    cells: [f32; COLS * ROWS],
    pub engraving: f32,
    pub detached: f32,
}

fn screen(cam: Camera, p: Vec2) -> Vec2 {
    let q = cam.clip(p.extend(0.));
    let size = Vec2::from(POSTER_SIZE.map(|n| n as f32));
    (q.truncate().truncate() / q.w + Vec2::ONE) * size * 0.5
}

// Screen gap beyond the support line of the combined frame, in seal radii.
// A live connection allows its terminal stamp to extend beyond that frame.
fn detachment(pose: &Pose, camera: Camera, frame: &[Vec2]) -> f32 {
    let first = pose.formation.chains().count();
    let center = frame.iter().copied().sum::<Vec2>() / frame.len() as f32;
    let mut gap: f32 = 0.;
    for (i, child) in pose.formation.children().iter().enumerate() {
        if child.seal.is_none()
            || pose
                .links()
                .zip(pose.formation.link_anchors())
                .any(|(link, (pair, extra))| {
                    link.weight > 0.
                        && pair
                            .into_iter()
                            .chain(extra)
                            .any(|seat| seat == Some(first + i))
                })
        {
            continue;
        }
        let mounted = camera.mounted(pose.satellites[first + i]);
        let p = screen(mounted, Vec2::ZERO);
        let radius = mounted.pixel_radius(Vec2::from(POSTER_SIZE.map(|n| n as f32)));
        let axis = (p - center).normalize_or_zero();
        let distance = frame
            .iter()
            .map(|&v| (p - v).dot(axis))
            .fold(f32::INFINITY, f32::min);
        gap = gap.max(distance / radius - 1.);
    }
    gap.min(1.)
}

impl Ink {
    pub fn project(pose: &Pose) -> Self {
        let mut ink = Self {
            cells: [0.; COLS * ROWS],
            engraving: 0.,
            detached: 0.,
        };
        ink.layer(View::root(pose, POSTER_SIZE));
        ink
    }

    fn mark(&mut self, p: Vec2, area: f32) {
        let cell = (p / TILE as f32).floor().as_ivec2();
        if (0..COLS as i32).contains(&cell.x) && (0..ROWS as i32).contains(&cell.y) {
            self.cells[cell.y as usize * COLS + cell.x as usize] += area / (TILE * TILE) as f32;
        }
    }

    fn line(&mut self, a: Vec2, b: Vec2, width: f32) {
        let length = a.distance(b);
        let steps = (length / (TILE as f32 * 0.25)).ceil() as usize;
        for i in 0..steps {
            self.mark(
                a.lerp(b, (i as f32 + 0.5) / steps as f32),
                length * width / steps as f32,
            );
        }
    }

    fn layer(&mut self, view: View) {
        let View {
            pose,
            camera,
            visibility,
            ..
        } = view;
        let size = Vec2::from(POSTER_SIZE.map(|n| n as f32));
        for (disc, motif) in pose.rings.iter().zip(pose.motifs()) {
            let Motif::Drawing(drawing) = motif else {
                continue;
            };
            self.drawing(view, *disc, drawing);
        }
        let seats = &pose.satellites[pose.formation.chains().count()..];
        for (child, &disc) in pose.formation.children().iter().zip(seats) {
            if !child.etch.is_empty() {
                let mounted = camera.mounted(disc);
                let pixels = mounted.pixel_radius(size);
                for path in &child.etch {
                    let width = stroke_width(path, pixels, true)
                        * detail_weight(pixels, path.min_radius_px)
                        * visibility.structure;
                    for [a, b] in super::edges(path, pose) {
                        self.line(screen(mounted, a), screen(mounted, b), width);
                    }
                }
            }
            if child.seal.is_some() {
                let mounted = camera.mounted(disc);
                self.accent(
                    screen(mounted, Vec2::ZERO),
                    mounted.pixel_radius(size),
                    disc.opacity * visibility.detail,
                );
            }
        }
        for child in view.children(size) {
            self.layer(child);
        }
    }

    fn drawing(&mut self, view: View, mut d: Disc, drawing: &Drawing) {
        let View {
            pose,
            camera,
            parent,
            assembled,
            visibility,
            ..
        } = view;
        let size = Vec2::from(POSTER_SIZE.map(|n| n as f32));
        let styled = pose.formation.style().is_some() && !drawing.wireframe;
        let holes = super::hinges(pose, d);
        let scale = camera.mounted(d).pixel_radius(size);
        if drawing.border {
            if styled && assembled {
                self.engraving += scale * legibility(scale * BORDER_SLOT) * visibility.detail;
            }
            d.radius *= BORDER_SCALE;
        }
        let local = camera.mounted(d);
        d.rotation *= bevy::math::Quat::from_rotation_z(d.spin);
        let pixels = local.pixel_radius(size);
        let point = |p| screen(local, p);
        let areas: Vec<_> = drawing
            .regions
            .iter()
            .map(|r| Area::sample(r, pose))
            .collect();
        if styled
            && assembled
            && let Some([outer, _, slot]) = rail_channel(drawing, &areas)
        {
            self.engraving += pixels * outer * legibility(pixels * slot) * visibility.detail;
        }
        let mut frame = Vec::new();
        for (stroke, path) in Stroke::trace(drawing, pose, pixels)
            .iter()
            .zip(&drawing.paths)
        {
            if parent.is_none()
                && styled
                && matches!(
                    path.shape,
                    Shape::Polygon {
                        step: 1,
                        opening: 0.,
                        ..
                    }
                )
            {
                // Only a closed frame implies containment. Do not infer
                // an envelope for an open arc or a free chain.
                frame.extend(stroke.edges.iter().map(|&[a, _]| point(a)));
            }
            let masks = Area::masks(path, &areas, &holes);
            let width = stroke_width(path, pixels, styled) * stroke.weight * visibility.structure;
            stroke.visible(&masks, |a, b| self.line(point(a), point(b), width));
        }
        if !frame.is_empty() {
            self.detached = self.detached.max(detachment(pose, camera, &frame));
        }
        for (area, region) in areas.iter().zip(&drawing.regions) {
            let weight = visibility.scaled(detail_weight(pixels, region.min_radius_px));
            if weight.structure == 0. {
                continue;
            }
            // Sample the two visible arcs of a circle difference, never the
            // whole cutting circle (which can extend far beyond the frame).
            let mut rim = |disc: Disk, inside: bool| {
                for i in 0..64 {
                    let p = disc.center + polar(i as f32 * TAU / 64., disc.radius);
                    let visible = if inside {
                        p.distance(area.outer.center) <= area.outer.radius
                    } else {
                        area.cut
                            .is_none_or(|hole| p.distance(hole.center) >= hole.radius)
                    };
                    if visible {
                        self.mark(
                            point(p),
                            TAU * pixels * disc.radius * weight.structure / 64.,
                        );
                    }
                }
            };
            rim(area.outer, false);
            if let Some(cut) = area.cut {
                rim(cut, true);
            }
            if !styled || region.seals.is_empty() {
                continue;
            }
            let clear = assembled.then(|| clearance(camera, size, pose, d, false, parent));
            for seat in area.seats(region.seals.len()) {
                let radius = pixels * seat.radius;
                let seal = weight.detail * detail_weight(radius, MIN_SEAL_PX);
                if seal > 0. {
                    let alpha = clear.as_ref().map_or(1., |f| f(seat.center, seat.radius));
                    self.accent(point(seat.center), radius, alpha * seal);
                }
            }
        }
    }

    fn accent(&mut self, p: Vec2, radius: f32, alpha: f32) {
        self.engraving += radius * alpha;
        // Spread the mark over its projected footprint. A single bin would
        // falsely flag a large seal or a graduated row of seals as overdraw.
        for i in 0..16 {
            self.mark(
                p + polar(i as f32 * TAU / 16., radius * 0.5),
                radius * radius * alpha / 16.,
            );
        }
    }

    // At least four units of background per unit of ink before oversaturation.
    pub fn clarity(&self) -> f32 {
        let mass = self.cells.iter().sum::<f32>();
        let excess = self.cells.iter().map(|x| (x - 0.2).max(0.)).sum::<f32>();
        1. - excess / mass.max(f32::EPSILON)
    }

    pub fn difference(&self, other: &Self) -> f32 {
        let mut delta = 0.;
        let mut total = 0.;
        for (&a, &b) in self.cells.iter().zip(&other.cells) {
            delta += (a - b).abs();
            total += a + b;
        }
        delta / total.max(f32::EPSILON)
    }
}
