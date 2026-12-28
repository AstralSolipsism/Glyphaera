use crate::{Bridge, Camera, Formation, POSTER_SIZE, Phase};
use bevy::math::{Vec2, Vec3};
use rig::{Rig, Route};

/// Compare only the large-scale structure. Sorting removes node labels,
/// reflection and rotation. Links and decoration may differ on similar frames.
#[derive(Debug)]
pub struct Skeleton {
    radii: Vec<f32>,
    spans: Vec<f32>,
}

impl Skeleton {
    pub fn near(&self, other: &Self) -> bool {
        self.radii.len() == other.radii.len()
            && self
                .radii
                .iter()
                .zip(&other.radii)
                .all(|(a, b)| (a - b).abs() < 0.09)
            && self
                .spans
                .iter()
                .zip(&other.spans)
                .map(|(a, b)| (a - b).abs())
                .sum::<f32>()
                < 0.1 * self.spans.len() as f32
    }
}

pub(super) fn inspect(score: &Formation) -> Result<Skeleton, &'static str> {
    let nodes = score.children();
    let mut radii = Vec::new();
    let mut spans = Vec::new();
    let mut moment = Vec2::ZERO;
    let mut area = 0.;
    for (i, node) in nodes.iter().enumerate() {
        let center = Vec3::from(node.offset).truncate();
        radii.push(node.scale);
        let weight = node.scale.powi(2);
        moment += center * weight;
        area += weight;
        let mut gap = f32::INFINITY;
        for (j, other) in nodes.iter().enumerate() {
            if i == j {
                continue;
            }
            let d = center.distance(Vec3::from(other.offset).truncate());
            gap = gap.min(d - node.scale - other.scale);
            if j < i {
                spans.push(d);
            }
        }
        if gap > 0.62 {
            return Err("isolated seat");
        }
    }
    radii.sort_by(f32::total_cmp);
    spans.sort_by(f32::total_cmp);
    if area < 0.34 || radii[radii.len() - 2] > nodes[0].scale * 0.9 {
        return Err("weak focal point");
    }
    if moment.length() > area * 0.34 {
        return Err("unbalanced");
    }
    let locals: Vec<_> = score.definitions().collect();
    if locals
        .iter()
        .enumerate()
        .any(|(i, d)| locals[..i].contains(d))
    {
        return Err("repeated dial");
    }

    // Check the same four stills as the native exporter. Protect the ink
    // inside a plate, leaving its rim free for intentional intersections.
    let half = Vec2::from(POSTER_SIZE.map(|v| v as f32)) * 0.5;
    for id in Phase::ALL {
        let pose = Rig::with_formation(id, score.clone()).pose(crate::still_time(id));
        let cam = Camera::new(&pose, POSTER_SIZE);
        let project = |p| {
            let q = cam.clip(p);
            q.truncate().truncate() * half / q.w
        };
        let mut marks = Vec::new();
        for disc in &pose.satellites {
            let c = project(disc.center);
            let mut r = 0_f32;
            for k in 0..16 {
                let dir = Vec2::from_angle(k as f32 * std::f32::consts::TAU / 16.);
                let edge = project(disc.point(dir * disc.radius));
                if !edge.abs().cmplt(half).all() {
                    return Err("clipped seat");
                }
                r = r.max(c.distance(edge));
            }
            let ink = r * 0.68;
            if marks.iter().any(|&(p, s)| c.distance(p) < ink + s) {
                return Err("occluded center");
            }
            marks.push((c, ink));
        }
        for (link, route) in pose.routes() {
            if link.weight == 0. {
                continue;
            }
            let clear = |point| {
                let p = project(point);
                if !p.abs().cmplt(half).all() {
                    return Err("clipped bridge");
                }
                for (&(c, r), seat) in marks.iter().zip(&pose.satellites) {
                    // Beams run behind both endpoint plates.
                    if matches!(route, Route::Beam { .. })
                        && (seat == &link.start || seat == &link.end)
                    {
                        continue;
                    }
                    if p.distance(c) < r {
                        return Err("bridge through center");
                    }
                }
                Ok(())
            };
            let steps = (0..=40).map(|k| k as f32 / 40.);
            match route {
                Route::Tangent => {
                    let bridge = Bridge::arc(link.start, link.end, link.bend);
                    for point in steps.flat_map(|t| bridge.rails(t)) {
                        clear(point)?;
                    }
                }
                Route::Beam { .. } => {
                    for t in steps {
                        clear(link.start.center.lerp(link.end.center, t))?;
                    }
                }
                Route::Arc { .. } => return Err("unscreened route"),
            }
        }
    }
    Ok(Skeleton { radii, spans })
}
