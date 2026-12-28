use super::{Pen, polar};
use bevy::math::Vec2;
use rig::{Circle, Disc, Drawing, Path, Pose, Shape};
use std::f32::consts::{PI, TAU};

const REGION: f32 = 19.;

#[derive(Clone, Copy)]
struct Disk {
    center: Vec2,
    radius: f32,
}

impl Disk {
    fn sample(c: &Circle, pose: &Pose) -> Self {
        let mix = |v: [f32; 4]| pose.layout.dot(v.into());
        Self {
            center: Vec2::new(mix(c.x), mix(c.y)),
            radius: pose.radius(c.radius),
        }
    }

    // Intersect the infinite line with the disc, then restrict it to the segment.
    fn chord(self, a: Vec2, b: Vec2) -> Option<(f32, f32)> {
        let axis = b - a;
        let length = axis.length();
        let unit = axis.try_normalize()?;
        let offset = self.center - a;
        let half = self.radius.powi(2) - offset.perp_dot(unit).powi(2);
        if half <= 0. {
            return None;
        }
        let mid = offset.dot(unit);
        let lo = ((mid - half.sqrt()) / length).max(0.);
        let hi = ((mid + half.sqrt()) / length).min(1.);
        (lo < hi).then_some((lo, hi))
    }
}

#[derive(Clone, Copy)]
struct Area {
    outer: Disk,
    cut: Option<Disk>,
}

impl Area {
    // Erode the outer disc and inflate the hole by the largest seal's
    // footprint. The cosine rule gives the usable arc around the far pole.
    fn seats(self, count: usize) -> Vec<Disk> {
        let Disk { center, radius } = self.outer;
        let hole = self.cut.unwrap_or(Disk { center, radius: 0. });
        let away = center - hole.center;
        let d = away.length();
        let clearance = (radius + d - hole.radius).min(radius * 0.52);
        if count == 0 || clearance <= 0. {
            return Vec::new();
        }
        let pad = clearance * 0.42;
        let orbit = radius - pad;
        let half = if d == 0. {
            PI
        } else {
            let cosine = ((hole.radius + pad).powi(2) - d * d - orbit * orbit) / (2. * d * orbit);
            cosine.clamp(-1., 1.).acos()
        };
        let step = 2. * half / count as f32;
        let size = if count == 1 {
            pad
        } else {
            pad.min(orbit * (0.5 * step).sin())
        };
        (0..count)
            .map(|i| {
                let t = (i as f32 + 0.5) / count as f32;
                let angle = away.to_angle() + (2. * t - 1.) * half;
                Disk {
                    center: center + polar(angle, orbit),
                    radius: size * (0.94 - 0.55 * t),
                }
            })
            .collect()
    }
}

struct Stroke {
    edges: Vec<[Vec2; 2]>,
    anchors: Vec<Disk>,
    gaps: Vec<(f32, f32)>,
}

impl Stroke {
    fn sample(path: &Path, pose: &Pose) -> Self {
        let scale = pose.radius(path.scale);
        let angle = pose.layout.dot(path.angle_deg.into()).to_radians();
        let mut anchors = Vec::new();
        let mut edges = Vec::new();
        let mut closed = |n: usize, at: &dyn Fn(usize) -> Vec2| {
            for i in 0..n {
                edges.push([at(i), at((i + 1) % n)]);
            }
        };
        match &path.shape {
            Shape::Polygon {
                sides,
                opening,
                anchor,
            } => {
                let at = |i| polar(angle + TAU * i as f32 / *sides as f32, scale);
                closed(*sides as usize, &at);
                if *anchor > 0. {
                    anchors.extend(edges.iter().map(|[center, _]| Disk {
                        center: *center,
                        radius: *anchor * scale,
                    }));
                }
                if *opening > 0. {
                    let [a, b] = edges[0];
                    edges[0][0] = a.lerp(b, 0.5 + opening * 0.5);
                    edges.push([a, a.lerp(b, 0.5 - opening * 0.5)]);
                }
            }
            Shape::Fold(points) => {
                let axis = polar(angle, scale);
                let at = |p: [f32; 2]| axis.rotate(p.into());
                edges.extend(points.windows(2).map(|p| [at(p[0]), at(p[1])]));
            }
            Shape::Star { tips, inner } => {
                let n = *tips as usize * 2;
                closed(n, &|i| {
                    polar(
                        angle + TAU * i as f32 / n as f32,
                        if i % 2 == 0 { scale } else { scale * inner },
                    )
                });
            }
            Shape::Petals { lobes, inner } => {
                let n = *lobes as usize * 48;
                closed(n, &|i| {
                    let a = TAU * i as f32 / n as f32;
                    let t = 0.5 + 0.5 * (a * *lobes as f32).cos();
                    polar(angle + a, scale * (inner + (1. - inner) * t))
                });
            }
        }
        Self {
            edges,
            anchors,
            gaps: Vec::new(),
        }
    }

    // Carry the distance along the path so a gap can cross a vertex
    // without clipping an unrelated return stroke near the crossing.
    fn segments(&self) -> impl Iterator<Item = (Vec2, Vec2, f32, f32)> {
        let mut offset = 0.;
        self.edges.iter().filter_map(move |&[a, b]| {
            let start = offset;
            let len = a.distance(b);
            offset += len;
            (len > 0.).then_some((a, b, start, len))
        })
    }

    fn interrupt(&mut self, at: f32, gap: f32, length: f32) {
        self.gaps.push((at - gap, at + gap));
        if self.edges.first().unwrap()[0] == self.edges.last().unwrap()[1] {
            if at < gap {
                self.gaps.push((length + at - gap, length));
            }
            if at + gap > length {
                self.gaps.push((0., at + gap - length));
            }
        }
    }

    // Sort along the first strand, including multiple crossings on one
    // edge. Half-open parameters count shared vertices only once.
    fn weave(&mut self, other: &mut Self, gap: f32) {
        let mut hits = Vec::new();
        for (a, b, offset, len) in self.segments() {
            let u = b - a;
            for (c, d, base, span) in other.segments() {
                let v = d - c;
                let det = u.perp_dot(v);
                if det == 0. {
                    continue;
                }
                let t = (c - a).perp_dot(v) / det;
                let s = (c - a).perp_dot(u) / det;
                if (0.0..1.).contains(&t) && (0.0..1.).contains(&s) {
                    hits.push((offset + len * t, base + span * s));
                }
            }
        }
        hits.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let length = |p: &Self| p.segments().map(|(_, _, _, len)| len).sum();
        let (a_len, b_len) = (length(self), length(other));
        for (i, (a, b)) in hits.into_iter().enumerate() {
            if i % 2 == 0 {
                self.interrupt(a, gap, a_len);
            } else {
                other.interrupt(b, gap, b_len);
            }
        }
    }

    fn visible(&self, masks: &[Area], mut line: impl FnMut(Vec2, Vec2)) {
        let mut cuts = Vec::new();
        for (a, b, start, len) in self.segments() {
            cuts.clear();
            for &(lo, hi) in &self.gaps {
                if hi > start && lo < start + len {
                    cuts.push(((lo - start) / len, (hi - start) / len));
                }
            }
            for mask in masks {
                if let Some((lo, hi)) = mask.outer.chord(a, b) {
                    if let Some((x, y)) = mask.cut.and_then(|c| c.chord(a, b)) {
                        if x > lo {
                            cuts.push((lo, x.min(hi)));
                        }
                        if y < hi {
                            cuts.push((y.max(lo), hi));
                        }
                    } else {
                        cuts.push((lo, hi));
                    }
                }
            }
            cuts.extend(self.anchors.iter().filter_map(|c| c.chord(a, b)));
            cuts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut cursor: f32 = 0.;
            for &(lo, hi) in &cuts {
                if lo > cursor {
                    line(a.lerp(b, cursor), a.lerp(b, lo));
                }
                cursor = hi.max(cursor);
            }
            if cursor < 1. {
                line(a.lerp(b, cursor), b);
            }
        }
    }
}

impl Pen<'_> {
    fn area(&mut self, d: Disc, Disk { center, radius }: Disk, cut: Option<Disk>, fill: f32) {
        let mut params = [REGION, 0., 0., 0.];
        if let Some(cut) = cut {
            if center.distance(cut.center) + radius <= cut.radius {
                return;
            }
            let delta = (cut.center - center) / radius;
            params = [REGION, delta.x, delta.y, cut.radius / radius];
        }
        self.dial(
            Disc {
                center: d.point(center * d.radius),
                radius: radius * d.radius,
                opacity: fill,
                ..d
            },
            params,
        );
    }

    pub(super) fn drawing(&mut self, mut d: Disc, drawing: &Drawing, pose: &Pose) {
        d.rotation *= bevy::math::Quat::from_rotation_z(d.spin);
        let areas: Vec<_> = drawing
            .regions
            .iter()
            .map(|r| Area {
                outer: Disk::sample(&r.outer, pose),
                cut: r.cut.as_ref().map(|c| Disk::sample(c, pose)),
            })
            .collect();
        let mut strokes: Vec<_> = drawing
            .paths
            .iter()
            .map(|p| Stroke::sample(p, pose))
            .collect();
        for (i, path) in drawing.paths.iter().enumerate() {
            if let Some(w) = &path.weave {
                let (before, rest) = strokes.split_at_mut(i);
                rest[0].weave(&mut before[w.with], w.gap);
            }
        }
        let point = |xy: Vec2| d.point(xy * d.radius);
        for (stroke, path) in strokes.iter().zip(&drawing.paths) {
            let masks: Vec<_> = path.behind.iter().map(|&i| areas[i]).collect();
            stroke.visible(&masks, |a, b| {
                // Cover the subpixel wedges between consecutive chords of a curve.
                let fringe = if matches!(path.shape, Shape::Petals { .. }) {
                    (b - a).normalize_or_zero() / (d.radius * self.size.y)
                } else {
                    Vec2::ZERO
                };
                self.line(point(a - fringe), point(b + fringe), 1., path.width)
            });
            for &anchor in &stroke.anchors {
                self.area(d, anchor, None, 0.);
                if !drawing.wireframe {
                    let axis = anchor.center.to_angle();
                    for side in [-1., 1.] {
                        let offset = polar(axis, anchor.radius);
                        self.stamp(
                            "corner",
                            d,
                            (anchor.center + offset.perp() * side * 0.38) * d.radius,
                            axis + side * PI * 0.25,
                            Vec2::new(side, 1.) * anchor.radius * d.radius,
                            1.,
                        );
                    }
                }
            }
        }
        for (&area, region) in areas.iter().zip(&drawing.regions) {
            self.area(
                d,
                area.outer,
                area.cut,
                if drawing.wireframe { 0. } else { region.fill },
            );
            for (seat, key) in area
                .seats(region.seals.len())
                .into_iter()
                .zip(&region.seals)
            {
                self.area(d, seat, None, 0.);
                if !drawing.wireframe {
                    self.stamp(
                        key,
                        d,
                        seat.center * d.radius,
                        (seat.center - area.outer.center).to_angle(),
                        Vec2::splat(seat.radius * d.radius * 1.4),
                        1.,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rig::{Formation, Motif, Phase, Rig};

    #[test]
    fn crescent_reflows_inside_the_remaining_arc() {
        let formation =
            Formation::parse(include_bytes!("../../../rig/drawings/tide.json")).unwrap();
        let mut rig = Rig::with_formation(Phase::New, formation.clone());
        let Some(Motif::Drawing(drawing)) = formation.motifs().next() else {
            unreachable!()
        };
        let region = &drawing.regions[0];
        rig.select(Phase::Quarter, 0.);
        for time in [0., 1.8, 3.6] {
            let pose = rig.pose(time);
            let outer = Disk::sample(&region.outer, &pose);
            let hole = Disk::sample(region.cut.as_ref().unwrap(), &pose);
            let seats = Area {
                outer,
                cut: Some(hole),
            }
            .seats(region.seals.len());
            assert_eq!(seats.len(), 5);
            for seat in &seats {
                assert!(seat.center.distance(outer.center) + seat.radius <= outer.radius);
                assert!(seat.center.distance(hole.center) >= seat.radius + hole.radius);
            }
            assert!(seats.windows(2).all(|p| p[0].radius > p[1].radius
                && p[0].center.distance(p[1].center) > p[0].radius + p[1].radius));
            // The middle seal tracks the widest part of the changing crescent.
            assert!(
                (seats[2].center - outer.center)
                    .normalize()
                    .abs_diff_eq((outer.center - hole.center).normalize(), 1e-5)
            );
        }
    }

    #[test]
    fn drawing_variants_keep_only_geometry_in_wireframe() {
        let mut batch = super::super::fixture_batch();
        for raw in [
            include_bytes!("../../../rig/drawings/tide.json").as_slice(),
            include_bytes!("../../../rig/drawings/eclipse.json"),
            include_bytes!("../../../rig/drawings/corners.json"),
            include_bytes!("../../../rig/drawings/fold.json"),
            include_bytes!("../../../rig/drawings/weave.json"),
        ] {
            let mut config: serde_json::Value = serde_json::from_slice(raw).unwrap();
            config["rings"][0]["motif"]["drawing"]["wireframe"] = true.into();
            let wire = serde_json::to_vec(&config).unwrap();
            let geometry = |bytes: &[u8], batch: &mut super::super::Batch| {
                let rig = Rig::with_formation(Phase::Quarter, Formation::parse(bytes).unwrap());
                let vertices = batch.build(&rig.pose(0.), crate::POSTER_SIZE);
                let lines: Vec<_> = vertices
                    .iter()
                    .filter(|v| matches!(v.params[0], 0. | REGION))
                    .map(|v| (v.clip, v.params))
                    .collect();
                (vertices.len(), lines)
            };
            let (total, decorated) = geometry(raw, &mut batch);
            let (count, outlines) = geometry(&wire, &mut batch);
            assert!(total > count && count > 0);
            assert_eq!(count, outlines.len());
            assert_eq!(outlines, decorated);
        }
    }

    fn stroke(points: &[[f32; 2]]) -> Stroke {
        Stroke {
            edges: points
                .windows(2)
                .map(|p| [p[0].into(), p[1].into()])
                .collect(),
            anchors: vec![],
            gaps: vec![],
        }
    }

    #[test]
    fn chord_shows_through_the_hole_and_survives_tangency() {
        let axis = stroke(&[[-2., 0.], [2., 0.]]);
        let outer = Disk {
            center: Vec2::ZERO,
            radius: 1.,
        };
        for (x, expected) in [
            (0.5, vec![(-2., -1.), (0., 2.)]), // internally tangent
            (1.5, vec![(-2., -1.), (1., 2.)]), // externally tangent
            (0., vec![(-2., -1.), (-0.5, 0.5), (1., 2.)]),
        ] {
            let mask = Area {
                outer,
                cut: Some(Disk {
                    center: Vec2::X * x,
                    radius: 0.5,
                }),
            };
            let mut spans = Vec::new();
            axis.visible(&[mask], |a, b| spans.push((a.x, b.x)));
            assert_eq!(spans, expected);
        }
        assert_eq!(outer.chord(Vec2::new(-2., 1.), Vec2::new(2., 1.)), None);
    }

    #[test]
    fn moving_crossings_cut_only_the_local_underpass() {
        for x in [0.25, 0.65] {
            let mut a = stroke(&[[-1., 0.], [1., 0.], [1., 0.04], [-1., 0.04]]);
            // Encounter the two crossings in reverse order along the other path.
            let mut b = stroke(&[[x, -1.], [x, 0.02], [-x, 0.02], [-x, -1.]]);
            a.weave(&mut b, 0.1);
            let mut spans = Vec::new();
            a.visible(&[], |start, end| spans.push((start, end)));
            assert_eq!(spans.len(), 4);
            assert!((spans[0].1.x + x + 0.1).abs() < 1e-5);
            assert!((spans[1].0.x + x - 0.1).abs() < 1e-5);
            assert_eq!(
                spans.last().unwrap(),
                &(Vec2::new(1., 0.04), Vec2::new(-1., 0.04))
            );
            let mut crossings = Vec::new();
            b.visible(&[], |start, end| {
                if start.y * end.y < 0. {
                    crossings.push(start.x)
                }
            });
            assert_eq!(crossings, vec![-x]);
        }
    }
}
