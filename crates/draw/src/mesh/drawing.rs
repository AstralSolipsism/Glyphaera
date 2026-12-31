mod ink;
pub(crate) use ink::Ink;

use super::{Corner, Parent, Pen, Splitter, detail_weight, fade_in, polar};
use bevy::math::{Vec2, Vec4, Vec4Swizzles};
use rig::{Circle, Disc, Drawing, Path, Pose, Shape};
use std::f32::consts::{PI, TAU};

pub(super) const REGION: f32 = 19.;
const REVERSE: f32 = 22.;
const CARVED: f32 = 23.;
const TRACK: f32 = 24.;
pub(crate) const BORDER_SCALE: f32 = 0.8;

pub(crate) fn interior(radius: f32, border: bool) -> f32 {
    if border {
        radius * BORDER_SCALE
    } else {
        radius
    }
}

// Full script height and clearance through the longest graduation.
const RIM_HEIGHT: f32 = 0.062;
const RIM_MARGIN: f32 = 2.2;
const TRIM: f32 = 0.18;
const PHRASE: f32 = 7.;
pub(crate) const RIM_DEPTH: f32 = RIM_MARGIN * RIM_HEIGHT;
pub(crate) const RIM_LENGTH: f32 = PHRASE * RIM_HEIGHT / (1. - 2. * TRIM);
const LOBE_STEPS: usize = 48;
const BORDER_SLOT: f32 = 0.125;
pub(crate) const MIN_SEAL_PX: f32 = 8.;

// Only animated drawings sample channels and a clock. A printed drawing
// takes its authored values directly, with no scene or pose to construct.
#[derive(Clone, Copy)]
struct Input<'a>(Option<&'a Pose>);

impl<'a> From<&'a Pose> for Input<'a> {
    fn from(pose: &'a Pose) -> Self {
        Self(Some(pose))
    }
}

impl Input<'_> {
    fn radius(self, values: [f32; 4]) -> f32 {
        self.0.map_or(values[0], |pose| pose.radius(values))
    }

    fn value(self, values: [f32; 4]) -> f32 {
        self.0
            .map_or(values[0], |pose| pose.layout.dot(values.into()))
    }
}

#[derive(Clone, Copy)]
struct Disk {
    center: Vec2,
    radius: f32,
}

impl Disk {
    fn sample<'a>(c: &Circle, input: impl Into<Input<'a>>) -> Self {
        let input = input.into();
        Self {
            center: Vec2::new(input.value(c.x), input.value(c.y)),
            radius: input.radius(c.radius),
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

// Clip the full planar stroke, including its round joins. Each disc is
// bounded by chords with at most a quarter pixel of sag under its rim.
pub(super) struct Mask {
    outer: Vec<Vec4>,
    hole: Option<Vec<Vec4>>,
}

impl Mask {
    fn new(area: Area, d: Disc, size: Vec2) -> Self {
        let planes = |disk: Disk| {
            let r = disk.radius * d.radius;
            let center = d.point(disk.center * d.radius).truncate();
            // A larger cutting disc can reach the mask only on its near arc.
            // Bound the tessellation by the visible disc, even for a huge cut.
            let (angle, half) = if disk.radius > area.outer.radius {
                (
                    (d.rotation * (area.outer.center - disk.center).extend(0.))
                        .truncate()
                        .to_angle(),
                    (area.outer.radius / disk.radius).asin(),
                )
            } else {
                (0., PI)
            };
            let n = (PI * (2. * r.min(area.outer.radius * d.radius)).sqrt())
                .ceil()
                .max(3.);
            let offset = r * (half / n).cos();
            (0..n as usize)
                .map(|i| {
                    let normal = Vec2::from_angle(angle + half * ((2 * i + 1) as f32 / n - 1.));
                    (normal * size * 0.5)
                        .extend(0.)
                        .extend(-normal.dot(center) - offset)
                })
                .collect()
        };
        Self {
            outer: planes(area.outer),
            hole: area.cut.map(planes),
        }
    }

    pub(super) fn clip(face: [Corner; 4], masks: &[Self], mut paint: impl FnMut(&[Corner])) {
        if masks.is_empty() {
            return paint(&face);
        }
        let mut pieces = vec![face.to_vec()];
        let mut next = Vec::new();
        let mut split = Splitter::default();
        for mask in masks {
            for piece in pieces.drain(..) {
                // Keep the outside. Of the interior, only the bore survives.
                let inside = split.intersect(piece, &mask.outer, |p| next.push(p.to_vec()));
                if let (Some(inside), Some(hole)) = (inside, &mask.hole)
                    && let Some(bore) = split.intersect(inside, hole, |_| {})
                {
                    next.push(bore);
                }
            }
            std::mem::swap(&mut pieces, &mut next);
        }
        for piece in pieces {
            paint(&piece);
        }
    }
}

impl Area {
    fn masks(path: &Path, areas: &[Self], holes: &[Self]) -> Vec<Self> {
        path.behind
            .iter()
            .map(|&i| areas[i])
            .chain(holes.iter().copied())
            .collect()
    }

    fn sample<'a>(region: &rig::Region, input: impl Into<Input<'a>>) -> Self {
        let input = input.into();
        Self {
            outer: Disk::sample(&region.outer, input),
            cut: region.cut.as_ref().map(|c| Disk::sample(c, input)),
        }
    }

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

// Inspect the actual 2D chords, not a projected bounding sphere. Nothing
// here checks the distance between independent paths or stacked layers.
pub(crate) fn validate_planar(
    drawing: &Drawing,
    radius: f32,
    center: Vec2,
    angle: f32,
    half: Vec2,
) -> anyhow::Result<f32> {
    use anyhow::ensure;
    drawing.validate()?;
    super::validate_drawing(drawing)?;
    ensure!(
        drawing.sockets.is_empty() && !drawing.wireframe,
        "expected planar ink"
    );
    if drawing.border {
        ensure!(
            radius + 1. <= (half - center.abs()).min_element(),
            "clipped border"
        );
    }
    let pixels = interior(radius, drawing.border);
    let axis = Vec2::from_angle(angle);
    let mut reach = if drawing.border { radius + 1. } else { 0. };
    let mut fits = |p: Vec2, pad: f32| {
        reach = reach.max(p.length() * pixels + pad);
        ((center + axis.rotate(p) * pixels).abs() + Vec2::splat(pad))
            .cmple(half)
            .all()
    };
    for region in &drawing.regions {
        let area = Area::sample(region, Input(None));
        ensure!(
            fits(area.outer.center, area.outer.radius * pixels + 1.),
            "clipped region"
        );
        let seats = area.seats(region.seals.len());
        ensure!(
            seats.len() == region.seals.len()
                && seats.iter().all(|s| s.radius * pixels > MIN_SEAL_PX),
            "seal does not fit region"
        );
    }
    let mut strokes: Vec<Stroke> = Vec::with_capacity(drawing.paths.len());
    for (i, path) in drawing.paths.iter().enumerate() {
        let stroke = Stroke::sample(path, Input(None));
        ensure!(
            stroke.segments().next().is_some()
                && stroke
                    .edges
                    .iter()
                    .flatten()
                    .all(|&p| fits(p, path.width * 0.5 + 0.5))
                && stroke
                    .anchors
                    .iter()
                    .all(|s| fits(s.center, s.radius * pixels + 1.)),
            "empty or clipped stroke {i}"
        );
        // The two radii include the half-pixel fringe of each ROUND stroke.
        let clearance = |other_width| (0.5 * (path.width + other_width) + 1.) / pixels;
        if let Some(w) = &path.weave {
            let other = &strokes[w.with];
            let partner = &drawing.paths[w.with];
            let gap = w.gap * detail_weight(pixels, path.min_radius_px.max(partner.min_radius_px));
            if gap > 0. {
                for (first, at) in stroke.crossings(other) {
                    let (under, over) = if first {
                        (&stroke, other)
                    } else {
                        (other, &stroke)
                    };
                    ensure!(
                        under.clears(at, gap, &over.edges, clearance(partner.width)),
                        "closed underpass at stroke {i}"
                    );
                }
            }
        }
        if let Shape::Knot { gap, .. } = path.shape {
            // Every underpass is a rotation of the seam. Its other visit
            // is half a circuit away, between the two adjacent crossings.
            let mid = stroke.edges.len() / 2;
            let half = LOBE_STEPS / 2;
            let over = &stroke.edges[mid - half..mid + half];
            ensure!(
                gap < arc_length(&over[..half]).min(arc_length(&over[half..])),
                "knot underpasses would merge at stroke {i}"
            );
            ensure!(
                stroke.clears(0., gap, over, clearance(path.width)),
                "closed knot at stroke {i}"
            );
        }
        strokes.push(stroke);
    }
    Ok(reach)
}

// Reserve complete seats on the broad side. A shorter row reflows around
// the pole, so test its actual footprints against the same projected rails.
pub(crate) fn seal_count(
    pose: &Pose,
    camera: crate::Camera,
    region: &rig::Region,
    parent: Option<Parent>,
) -> usize {
    let d = pose.rings[0];
    let size = Vec2::from_array(crate::POSTER_SIZE.map(|v| v as f32));
    let pixels = camera.mounted(d).pixel_radius(size);
    let area = Area::sample(region, pose);
    let clear = clearance(camera, size, pose, d, false, parent);
    fit_seals(area, pixels, clear)
}

pub(crate) fn planar_seal_count(region: &rig::Region, pixels: f32) -> usize {
    fit_seals(Area::sample(region, Input(None)), pixels, |_, _| 1.)
}

fn fit_seals(area: Area, pixels: f32, clear: impl Fn(Vec2, f32) -> f32) -> usize {
    (1..=4)
        .rev()
        .find(|&n| {
            let seats = area.seats(n);
            seats.len() == n
                && seats.iter().all(|s| {
                    pixels * s.radius >= MIN_SEAL_PX + 3. * n as f32
                        && clear(s.center, s.radius) > 0.5
                })
        })
        .unwrap_or(0)
}

// Standard 20° involute sampled in module units. Leave a little backlash
// between the flanks so both outlines remain legible at the pitch point.
fn gear(edges: &mut Vec<[Vec2; 2]>, center: Vec2, teeth: u8, module: f32, angle: f32) {
    let pitch = teeth as f32 * 0.5;
    let pressure = 20_f32.to_radians();
    let base = pitch * pressure.cos();
    let root = pitch - 1.25;
    let half = (PI * 0.25 - 0.10) / pitch + pressure.tan() - pressure;
    let flank = |radius: f32| {
        let roll = (base / radius).min(1.).acos();
        half - (roll.tan() - roll)
    };
    let start = root.max(base);
    let mut tooth = vec![polar(-flank(start), root * module)];
    for j in 0..=4 {
        let r = start + (pitch + 1. - start) * j as f32 / 4.;
        if r > root {
            tooth.push(polar(-flank(r), r * module));
        }
    }
    for i in (0..tooth.len()).rev() {
        tooth.push(Vec2::new(tooth[i].x, -tooth[i].y));
    }
    let mut prev = center + Vec2::from_angle(angle).rotate(*tooth.last().unwrap());
    for i in 1..=teeth {
        let axis = Vec2::from_angle(angle + PI * (i % teeth) as f32 / pitch);
        for &p in &tooth {
            let next = center + axis.rotate(p);
            edges.push([prev, next]);
            prev = next;
        }
    }
    edges.push([center, center + polar(angle, root * module * 0.8)]);
}

/// The same center lines as the drawing pass, before masking and weaving.
pub(crate) fn edges(path: &Path, pose: &Pose) -> Vec<[Vec2; 2]> {
    Stroke::sample(path, pose).edges
}

// Position, unit tangent and outer lip at a fraction of the frame.
type Baseline<'a> = dyn Fn(f32) -> (Vec2, Vec2, Vec2) + 'a;

#[derive(Default)]
struct Stroke {
    weight: f32,
    edges: Vec<[Vec2; 2]>,
    anchors: Vec<Disk>,
    gaps: Vec<(f32, f32)>,
}

fn arc_length(edges: &[[Vec2; 2]]) -> f32 {
    edges.iter().map(|[a, b]| a.distance(*b)).sum()
}

impl Stroke {
    fn trace<'a>(drawing: &Drawing, input: impl Into<Input<'a>>, pixels: f32) -> Vec<Self> {
        let input = input.into();
        let mut strokes: Vec<_> = drawing
            .paths
            .iter()
            .map(|p| {
                let weight = detail_weight(pixels, p.min_radius_px);
                if weight == 0. {
                    Self::default()
                } else {
                    Self {
                        weight,
                        ..Self::sample(p, input)
                    }
                }
            })
            .collect();
        for (i, path) in drawing.paths.iter().enumerate() {
            if let Some(w) = &path.weave {
                let (before, rest) = strokes.split_at_mut(i);
                // Close the underpass as its crossing disappears.
                let gap = w.gap * rest[0].weight.min(before[w.with].weight);
                rest[0].weave(&mut before[w.with], gap);
            }
        }
        strokes
    }

    fn sample<'a>(path: &Path, input: impl Into<Input<'a>>) -> Self {
        let input = input.into();
        let scale = input.radius(path.scale);
        let degrees = input.value(path.angle_deg);
        let angle = degrees.to_radians();
        let mut anchors = Vec::new();
        let mut edges = Vec::new();
        let mut closed = |n: usize, at: &dyn Fn(usize) -> Vec2| {
            let first = at(0);
            let mut prev = first;
            for i in 1..n {
                let next = at(i);
                edges.push([prev, next]);
                prev = next;
            }
            edges.push([prev, first]);
        };
        match &path.shape {
            Shape::Polygon {
                sides,
                step,
                opening,
                anchor,
            } => {
                let n = *sides as usize;
                closed(n, &|i| {
                    let vertex = i * *step as usize % n;
                    polar(angle + TAU * vertex as f32 / n as f32, scale)
                });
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
            Shape::Knot { lobes, inner, .. } => {
                let inner = input.radius(*inner);
                let n = *lobes as usize * LOBE_STEPS;
                closed(n, &|i| {
                    let wave = (TAU * (i % LOBE_STEPS) as f32 / LOBE_STEPS as f32).sin();
                    let radius = inner + (1. - inner) * (0.5 + 0.5 * wave);
                    polar(
                        angle + 2. * TAU * (i % (n / 2)) as f32 / n as f32,
                        scale * radius,
                    )
                });
            }
            Shape::Gears {
                driver,
                follower,
                speed,
            } => {
                let (a, b) = (*driver as f32, *follower as f32);
                let module = scale * 2. / (a + b);
                let axis = polar(angle, module * 0.5);
                let turn = input.0.map_or(0., |pose| pose.seconds * speed);
                // At the pitch point a tooth faces a half-step (slot).
                for (center, teeth, phase) in [
                    (-axis * b, *driver, turn),
                    (axis * a, *follower, PI + (PI - a * turn) / b),
                ] {
                    gear(&mut edges, center, teeth, module, angle + phase);
                    anchors.push(Disk {
                        center,
                        radius: (scale * 0.1).min(module * teeth as f32 * 0.2),
                    });
                }
            }
            Shape::Ratchet { teeth, inner } => {
                closed(2 * *teeth as usize, &|i| {
                    polar(
                        angle + TAU * (i / 2) as f32 / *teeth as f32,
                        if i % 2 == 0 { scale } else { scale * inner },
                    )
                });
            }
            Shape::Ticks {
                count,
                major,
                inner,
            } => {
                for i in 0..*count {
                    let outer = polar(angle + TAU * i as f32 / *count as f32, scale);
                    let start = if i % major == 0 {
                        *inner
                    } else {
                        (1. + inner) * 0.5
                    };
                    edges.push([outer * start, outer]);
                }
            }
            Shape::Fold(points) => {
                let axis = polar(angle, scale);
                let at = |p: [f32; 2]| axis.rotate(p.into());
                edges.extend(points.windows(2).map(|p| [at(p[0]), at(p[1])]));
            }
            Shape::Star {
                center,
                tips,
                inner,
            } => {
                let n = *tips as usize * 2;
                closed(n, &|i| {
                    Vec2::from(*center)
                        + polar(
                            angle + TAU * i as f32 / n as f32,
                            if i % 2 == 0 { scale } else { scale * inner },
                        )
                });
            }
            Shape::Rose { frequency } => {
                // Odd frequencies retrace the same petals after half a turn.
                let sweep = if frequency % 2 == 0 { TAU } else { PI };
                let n = *frequency as usize * LOBE_STEPS;
                closed(n, &|i| {
                    let t = sweep * i as f32 / n as f32;
                    polar(angle + t, scale * (t * *frequency as f32).cos())
                });
            }
            Shape::Hypotrochoid { lobes, reach } => {
                // Fixed radius N, rolling radius 1, pen distance 'reach'.
                let n = *lobes as usize * LOBE_STEPS;
                let orbit = *lobes as f32 - 1.;
                closed(n, &|i| {
                    let t = TAU * i as f32 / n as f32;
                    (polar(angle + t, orbit) + polar(angle - orbit * t, *reach)) / (orbit + reach)
                        * scale
                });
            }
            Shape::Spiral { turns, inner } => {
                let at = crate::geometry::spiral(
                    Vec2::ZERO,
                    degrees,
                    turns * 360.,
                    [inner * scale, scale],
                );
                let n = (turns.abs() * 96.).ceil() as usize;
                let mut prev = at(0.);
                for i in 1..=n {
                    let next = at(i as f32 / n as f32);
                    edges.push([prev, next]);
                    prev = next;
                }
            }
            Shape::Arches {
                lobes,
                inner,
                shoulder,
            } => {
                // Two mirrored quadratic spans per arch, meeting at a sharp apex.
                let n = *lobes as usize * LOBE_STEPS;
                closed(n, &|i| {
                    let apex = angle + TAU * (i / LOBE_STEPS) as f32 / *lobes as f32;
                    let side = (i % LOBE_STEPS) as f32 / (LOBE_STEPS / 2) as f32 - 1.;
                    let base = apex + side.signum() * PI / *lobes as f32;
                    let foot = polar(base, scale * inner);
                    let control = polar(base, scale * (inner + (1. - inner) * shoulder));
                    let tip = polar(apex, scale);
                    let t = side.abs();
                    tip.lerp(control, t).lerp(control.lerp(foot, t), t)
                });
            }
            Shape::Petals { lobes, inner } => {
                let n = *lobes as usize * LOBE_STEPS;
                closed(n, &|i| {
                    let a = TAU * i as f32 / n as f32;
                    let t = 0.5 + 0.5 * (a * *lobes as f32).cos();
                    polar(angle + a, scale * (inner + (1. - inner) * t))
                });
            }
        }
        let mut stroke = Self {
            weight: 1.,
            edges,
            anchors,
            gaps: Vec::new(),
        };
        if let Shape::Knot { gap, .. } = path.shape {
            // Two turns meet at every half wave. Odd lobe count puts the
            // second visit on the opposite parity, including at the seam.
            let length = arc_length(&stroke.edges);
            let mut at = 0.;
            for i in 0..stroke.edges.len() {
                if i % LOBE_STEPS == 0 {
                    stroke.interrupt(at, gap, length);
                }
                let [a, b] = stroke.edges[i];
                at += a.distance(b);
            }
        }
        stroke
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

    // Trim the corners in arc length. The unit circle and both end rays
    // bound a convex sector, so the endpoints of every retained chord
    // suffice, even when a bulge is closer to the rim than either corner.
    fn rim(&self, mut band: impl FnMut(f32, f32, &Baseline<'_>)) {
        let spans: Vec<_> = self.segments().collect();
        let Some(&(_, end, offset, len)) = spans.last() else {
            return;
        };
        let start = spans[0].0;
        // An eccentric inversion can put the origin outside the far arc.
        // Follow the arc's bulge, using the origin only for straight walls.
        let mid = spans[spans.len() / 2].0;
        let turn = (mid - start).perp_dot(end - start);
        let side = if turn == 0. {
            start.perp_dot(end).signum()
        } else {
            turn.signum()
        };
        let left = start.normalize_or_zero().perp() * side;
        let right = -end.normalize_or_zero().perp() * side;
        let length = offset + len;
        let trim = length * TRIM;
        let span = length - 2. * trim;
        let at = |t: f32| {
            let s = trim + span * t;
            let i = spans.partition_point(|&(_, _, base, n)| base + n < s);
            let (a, b, base, n) = spans[i];
            (a.lerp(b, (s - base) / n), (b - a) / n)
        };
        let room = |p: Vec2| (1. - p.length()).min(p.dot(left)).min(p.dot(right));
        let free = spans
            .iter()
            .filter(|&&(_, _, s, _)| s > trim && s < length - trim)
            .map(|&(p, ..)| room(p))
            .fold(room(at(0.).0).min(room(at(1.).0)), f32::min);
        // Budget the baseline, fine lip and longest graduation together.
        let height = (free / RIM_MARGIN).min(span / 6.).min(RIM_HEIGHT);
        band(span, height, &|t| {
            let (p, tangent) = at(t);
            let up = -tangent.perp() * side * height;
            (p + up, tangent, p + up * 1.8)
        });
    }

    fn closed(&self) -> bool {
        self.edges[0][0] == self.edges[self.edges.len() - 1][1]
    }

    fn interrupt(&mut self, at: f32, gap: f32, length: f32) {
        self.gaps.push((at - gap, at + gap));
        if self.closed() {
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
    fn crossings(&self, other: &Self) -> impl Iterator<Item = (bool, f32)> + use<> {
        let mut hits = Vec::new();
        for (a, b, offset, len) in self.segments() {
            // Subtract in f64 too: rounding a near-vertex hit to t=1 on
            // one edge can leave it outside both half-open intervals.
            let a = a.as_dvec2();
            let u = b.as_dvec2() - a;
            for (c, d, base, span) in other.segments() {
                let c = c.as_dvec2();
                let v = d.as_dvec2() - c;
                let det = u.perp_dot(v);
                if det == 0. {
                    continue;
                }
                let t = (c - a).perp_dot(v) / det;
                let s = (c - a).perp_dot(u) / det;
                if (0.0..1.).contains(&t) && (0.0..1.).contains(&s) {
                    hits.push((offset + len * t as f32, base + span * s as f32));
                }
            }
        }
        hits.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        hits.into_iter().enumerate().map(
            |(i, (a, b))| {
                if i % 2 == 0 { (true, a) } else { (false, b) }
            },
        )
    }

    // Measure each actual round tip against the overpass chords. For straight
    // lines this is gap * sin(angle), but a cut can straddle a bend or seam.
    fn clears(&self, at: f32, gap: f32, over: &[[Vec2; 2]], clearance: f32) -> bool {
        let length = arc_length(&self.edges);
        if 2. * gap >= length {
            return false;
        }
        [at - gap, at + gap].into_iter().all(|s| {
            let s = if self.closed() {
                s.rem_euclid(length)
            } else {
                s
            };
            self.segments().any(|(a, b, start, len)| {
                if s < start || s > start + len {
                    return false;
                }
                let cap = Disk {
                    center: a.lerp(b, (s - start) / len),
                    radius: clearance,
                };
                over.iter().all(|&[p, q]| cap.chord(p, q).is_none())
            })
        })
    }

    fn weave(&mut self, other: &mut Self, gap: f32) {
        let (a_len, b_len) = (arc_length(&self.edges), arc_length(&other.edges));
        for (first, at) in self.crossings(other) {
            if first {
                self.interrupt(at, gap, a_len);
            } else {
                other.interrupt(at, gap, b_len);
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
            cuts.extend(self.anchors.iter().filter_map(|c| c.chord(a, b)));
            exposed(a, b, masks, &mut cuts, &mut line);
        }
    }
}

// Cut a socket in the original drawing plane. A depth mask on that plane
// would also hide the back half of the rotating plate and its engraving.
fn hinges(pose: &Pose, host: Disc) -> Vec<Area> {
    if host != pose.rings[0] {
        return Vec::new();
    }
    let first = pose.formation.chains().count();
    pose.hinges
        .iter()
        .filter_map(|&i| {
            let inner = pose.formation.children()[i - first].face.bore()?;
            let seat = pose.satellites[i];
            let local = host.rotation.inverse() * (seat.center - host.center) / host.radius;
            let outer = Disk {
                center: Vec2::from_angle(-host.spin).rotate(local.truncate()),
                radius: seat.radius / host.radius,
            };
            Some(Area {
                outer,
                cut: (inner > 0.).then_some(Disk {
                    radius: outer.radius * inner,
                    ..outer
                }),
            })
        })
        .collect()
}

fn exposed(
    a: Vec2,
    b: Vec2,
    masks: &[Area],
    cuts: &mut Vec<(f32, f32)>,
    mut line: impl FnMut(Vec2, Vec2),
) {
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
    cuts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut cursor: f32 = 0.;
    for &(lo, hi) in cuts.iter() {
        if lo > cursor {
            line(a.lerp(b, cursor), a.lerp(b, lo));
        }
        cursor = hi.max(cursor);
    }
    if cursor < 1. {
        line(a.lerp(b, cursor), b);
    }
}

// Fade over a full footprint at each seat instead of changing the glyph
// count when a folded disc passes through the arc.
fn clearance(
    camera: crate::Camera,
    size: Vec2,
    pose: &Pose,
    d: Disc,
    avoid_corners: bool,
    parent: Option<Parent>,
) -> impl Fn(Vec2, f32) -> f32 + use<> {
    let screen = move |c: Vec4| c.xy() / c.w * size * 0.5;
    let pixels = camera.mounted(d).pixel_radius(size);
    let mut keep_out = Vec::new();
    // The companion ring can cross the open frame on another plane.
    if avoid_corners {
        for (ring, motif) in pose.rings.iter().zip(pose.motifs()) {
            let rig::Motif::Drawing(frame) = motif else {
                continue;
            };
            let radius = interior(ring.radius, frame.border);
            for path in &frame.paths {
                if !matches!(path.shape, Shape::Polygon { opening, .. } if opening > 0.) {
                    continue;
                }
                for &[tip, _] in Stroke::sample(path, pose).edges.iter().skip(1) {
                    let p = Vec2::from_angle(ring.spin).rotate(tip) * radius;
                    keep_out.push(Disk {
                        center: screen(camera.clip(ring.point(p))),
                        radius: pixels * 0.06,
                    });
                }
            }
        }
    }
    // Sample the same rails as layout screening. A fading bridge releases
    // the inscription continuously during a reroute.
    let plane = camera.plane_projector()(&d);
    let mut rails = Vec::new();
    let mut walls = Vec::new();
    let mut reserve = |pose: &Pose, camera: crate::Camera, own: Option<usize>| {
        let first = pose.formation.chains().count();
        for (i, &seat) in pose.satellites.iter().enumerate() {
            if Some(i) == own {
                continue;
            }
            let view = camera.mounted(seat);
            let radius = view.pixel_radius(size);
            if i >= first
                && let rig::Face::Annulus { inner } = pose.formation.children()[i - first].face
            {
                let plate = camera.plate(seat);
                if radius > 0. && plate.determinant() != 0. {
                    walls.push((view, plate.inverse(), inner, radius));
                }
            } else {
                keep_out.push(Disk {
                    center: screen(camera.clip(seat.center)),
                    radius,
                });
            }
        }
        for (link, route) in pose.routes() {
            // Compare on the rail's ray so even a tilted, coplanar bridge
            // reserves space. Parent and child share clip coordinates.
            let mut add = |p| {
                let clip = camera.clip(p);
                if clip.w > 0. && plane.dot(clip) >= -super::COPLANAR {
                    rails.push((screen(clip), link.weight));
                }
            };
            let steps = crate::geometry::rail_steps();
            match route {
                rig::Route::Tangent => {
                    let bridge = crate::Bridge::arc(link.start, link.end, link.bend);
                    for t in steps {
                        let [a, b] = bridge.rails(t);
                        add(a.midpoint(b));
                    }
                }
                rig::Route::Rib(spec) => {
                    for p in steps.flat_map(crate::geometry::rib(link, spec)) {
                        add(p);
                    }
                }
                rig::Route::Beam { rim, branches, .. } => {
                    for branch in branches {
                        let root = link.start.center.lerp(link.end.center, branch.at);
                        for t in crate::geometry::rail_steps() {
                            add(root.lerp(branch.to.center, t));
                        }
                    }
                    if let Some([a, b]) = camera.beam_span(link.start, link.end, rim) {
                        for t in steps {
                            add(a.lerp(b, t));
                        }
                    }
                }
                rig::Route::Arc { via, .. } => {
                    for p in
                        crate::geometry::arc_points(link.start.center, via.center, link.end.center)
                    {
                        add(p);
                    }
                }
            }
        }
    };
    reserve(pose, camera, None);
    if let Some((outer, view, seat)) = parent {
        reserve(outer, view, Some(seat));
    }
    move |p, pad| {
        let clip = camera.clip(d.point(p * d.radius));
        let center = screen(clip);
        let fade = |gap: f32| (gap / (pad * pixels).max(1.) - 1.).clamp(0., 1.);
        let alpha = keep_out
            .iter()
            .map(|s| fade(center.distance(s.center) - s.radius))
            .fold(1., f32::min);
        let alpha = walls
            .iter()
            .fold(alpha, |a, &(view, inverse, inner, radius)| {
                // A folded wall can pass behind the inscription partway along it.
                // Compare both planes on the glyph's ray, including across mounts.
                let local = inverse * clip.xyw();
                if local.z == 0. {
                    return a;
                }
                let uv = local.truncate() / local.z;
                let hit = view.clip(uv.extend(0.));
                if hit.w <= 0. || hit.z / hit.w > clip.z / clip.w + super::COPLANAR {
                    return a;
                }
                let r = uv.length();
                a.min(fade((inner - r).max(r - 1.) * radius))
            });
        rails.iter().fold(alpha, |a, &(point, weight)| {
            a.min(1. - weight * (1. - fade(center.distance(point) - 4.)))
        })
    }
}

fn stroke_width(path: &Path, pixels: f32, styled: bool) -> f32 {
    if !styled {
        return path.width;
    }
    // Subpixel teeth and underpasses need thinner ink on nested mounts.
    let scale = (pixels / 390.).min(1.);
    match path.shape {
        Shape::Knot { gap, .. } => path.width.min(gap * pixels * 0.6),
        Shape::Gears { .. } | Shape::Ticks { .. } | Shape::Ratchet { .. } => {
            (path.width * scale).max(0.75).min(path.width)
        }
        _ => path.width * scale.sqrt().max(0.55),
    }
}

fn rail_channel(drawing: &Drawing, areas: &[Area]) -> Option<[f32; 3]> {
    let [a, b] = areas else {
        return None;
    };
    let outer = a.outer.radius;
    let width = outer - b.outer.radius;
    (drawing.paths.is_empty()
        && a.cut.is_none()
        && b.cut.is_none()
        && a.outer.center == Vec2::ZERO
        && b.outer.center == Vec2::ZERO
        && width > 0.
        && width < 0.15 * outer)
        .then(|| {
            [
                outer,
                width,
                (2. * width).clamp(0.085, 0.13).min(outer * 0.15),
            ]
        })
}

fn legibility(width: f32) -> f32 {
    ((width - 13.) / 8.).clamp(0., 1.)
}

impl Pen<'_> {
    // Stay on the actual plate, even when its enclosing cell turns or folds.
    // Spin advances the light along the same chords used to draw the ink.
    pub(super) fn etch(&mut self, mut d: Disc, pose: &Pose, paths: &[Path], spin: f32) {
        let pixels = self.camera.mounted(d).pixel_radius(self.size);
        d.rotation *= bevy::math::Quat::from_rotation_z(d.spin);
        let point = |p: Vec2| d.point(p * d.radius);
        let phase = (self.turns + (spin + d.spin) / TAU).rem_euclid(1.);
        for path in paths {
            let alpha = d.opacity * detail_weight(pixels, path.min_radius_px);
            if alpha == 0. {
                continue;
            }
            let stroke = Stroke::sample(path, pose);
            let width = stroke_width(path, pixels, true);
            let length: f32 = stroke.segments().map(|(_, _, _, len)| len).sum();
            let at = phase * length;
            for (a, b, start, len) in stroke.segments() {
                self.line(point(a), point(b), alpha, width);
                if (start..start + len).contains(&at) {
                    let head = a.lerp(b, (at - start) / len);
                    self.flare(
                        point(head),
                        d.radius * length * 0.032,
                        alpha * 4. * phase * (1. - phase),
                    );
                }
            }
        }
    }

    // Work on the mounted drawing, in ring radii. Each repeat starts with
    // a seal and leaves room for one phrase. Keep the uncovered ends bare.
    fn edging(
        &mut self,
        d: Disc,
        pose: Option<&Pose>,
        strokes: &[Stroke],
        drawing: &Drawing,
        pixels: f32,
        holes: &[Area],
    ) {
        if drawing.edging.is_none() && !drawing.paths.iter().any(|p| p.seal.is_some()) {
            return;
        }
        let clear = self.clearance(pose, d, false);
        for (path, stroke) in drawing.paths.iter().zip(strokes) {
            if let Some(key) = drawing.engraving(path)
                && let Shape::Star { center, .. } = path.shape
                && let Some(&[tip, valley]) = stroke.edges.first()
            {
                let p = Vec2::from(center);
                let r = p.distance(valley);
                let alpha = clear(p, r) * stroke.weight;
                let size = r * d.radius;
                let ink = legibility(r * pixels * 1.3);
                if ink > 0. {
                    self.stamp(
                        key,
                        d,
                        p * d.radius,
                        (tip - p).to_angle(),
                        Vec2::splat(1.3 * size),
                        alpha * ink,
                    );
                }
                let light = (pixels * r / MIN_SEAL_PX).min(1.);
                self.flare(
                    d.point(p * d.radius),
                    size * 0.65,
                    d.opacity * alpha * light,
                );
            }
        }
        // The frame gives the baseline, direction of travel and outer lip.
        let mut band = |key: &str, rim, weight, length: f32, height: f32, at: &Baseline<'_>| {
            let ink = legibility(height * pixels) * weight;
            if height * pixels < 2. || length < 3. * height {
                return;
            }
            // Keep a fine lip at scales where there is no longer room for script.
            // Allow a full phrase per rim repeat. Centre it instead of
            // stretching the letters across the unused end of a long arc.
            let repeats = length / (PHRASE * height);
            let count = if rim { repeats.floor() } else { repeats.ceil() }.clamp(1., 32.) as usize;
            let steps = if rim && ink == 0. { 20 } else { count * 20 };
            let mut cuts = Vec::new();
            let mut mark = |a, b, alpha| {
                cuts.clear();
                exposed(a, b, holes, &mut cuts, |start, end| {
                    self.line(
                        d.point(start * d.radius),
                        d.point(end * d.radius),
                        alpha,
                        1.2,
                    );
                });
            };
            let mut last = None;
            for n in 0..=steps {
                let (p, _, lip) = at(n as f32 / steps as f32);
                if let Some(prev) = last {
                    mark(prev, lip, 0.72 * weight * fade_in(height * pixels, 2., 4.));
                }
                if ink > 0. && n % 2 == 0 && lip != p {
                    let h = if n % 10 == 0 { 0.32 } else { 0.16 };
                    let tip = lip + (lip - p).normalize_or_zero() * (height * h);
                    mark(lip, tip, ink);
                }
                last = Some(lip);
            }
            if ink == 0. {
                return;
            }
            let step = length / count as f32;
            let span = if rim { step.min(PHRASE * height) } else { step };
            for i in 0..count {
                let start = i as f32 * step + 0.5 * (step - span);
                let (p, tangent, _) = at((start + height) / length);
                let alpha = ink * clear(p, 0.8 * height);
                self.stamp(
                    key,
                    d,
                    p * d.radius,
                    tangent.to_angle(),
                    Vec2::splat(height * d.radius),
                    alpha,
                );
                if rim {
                    self.flare(
                        d.point(p * d.radius),
                        height * d.radius * 0.55,
                        d.opacity * alpha,
                    );
                }
                if span > 4. * height {
                    self.ribbon(
                        d,
                        super::RUNES,
                        1,
                        0.,
                        |s| {
                            let (p, tangent, _) = at((start + 2. * height + s / d.radius) / length);
                            (p * d.radius, tangent, ink * clear(p, 0.62 * height))
                        },
                        (span - 2.5 * height) * d.radius,
                    );
                }
            }
        };
        for (path, stroke) in drawing.paths.iter().zip(strokes) {
            if let Some(key) = drawing.engraving(path)
                && matches!(path.shape, Shape::Fold(_))
            {
                stroke.rim(|length, height, at| band(key, true, stroke.weight, length, height, at));
            }
        }
        let (Some(key), Some(pose)) = (&drawing.edging, pose) else {
            return;
        };
        for rule in pose.formation.relations() {
            match rule {
                rig::Relation::OnArc {
                    hub,
                    radius,
                    start,
                    sweep,
                    ..
                } => {
                    let height = 0.14 * radius;
                    let orbit = radius + height;
                    let span = sweep.to_radians().abs() * orbit;
                    band(key, false, 1., span, height, &|t| {
                        let up = Vec2::from_angle((start + sweep * t).to_radians());
                        // Draw the lip back to the seats at both open ends.
                        let taper = (t.min(1. - t) * span / (2. * height)).min(1.);
                        let p = Vec2::from(*hub) + up * orbit;
                        (
                            p,
                            up.perp() * sweep.signum(),
                            p + up * (0.8 * height * taper),
                        )
                    });
                }
                rig::Relation::Cell { seat, walls } => {
                    let Some(i) = pose.formation.seat_index(seat) else {
                        continue;
                    };
                    let disc = pose.satellites[i];
                    let center =
                        (d.rotation.inverse() * (disc.center - d.center)).truncate() / d.radius;
                    // Scaling the triangle toward its incircle offsets all
                    // walls equally, including both faces of a shared chord.
                    for &[path, segment] in walls {
                        let Some(edge) = strokes.get(path).and_then(|s| s.edges.get(segment))
                        else {
                            continue;
                        };
                        const INSET: f32 = 0.19;
                        let [a, b] = edge.map(|v| v.lerp(center, INSET));
                        let tangent = (b - a).normalize_or_zero();
                        // One height from the angle bisector. The inradius
                        // divided by the vertex distance is sin(half-angle).
                        let [left, right] = edge.map(|v| INSET * v.distance(center));
                        let length = a.distance(b) - left - right;
                        band(
                            key,
                            false,
                            strokes[path].weight,
                            length,
                            INSET * disc.radius / d.radius,
                            &|t| {
                                let p = a + tangent * (left + length * t);
                                let lip = edge[0].lerp(edge[1], t).lerp(center, 2. * INSET);
                                (p, tangent, lip)
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }

    // Planar overlap is controlled by masks and paint order alone.
    fn clearance(
        &self,
        pose: Option<&Pose>,
        d: Disc,
        corners: bool,
    ) -> impl Fn(Vec2, f32) -> f32 + use<> {
        let mask = pose.map(|p| clearance(self.camera, self.size, p, d, corners, self.parent));
        move |point, radius| mask.as_ref().map_or(1., |clear| clear(point, radius))
    }

    fn channel(
        &mut self,
        mut d: Disc,
        pose: Option<&Pose>,
        outer: f32,
        ticks: f32,
        slot: f32,
        sockets: &[Disc],
    ) {
        d.rotation *= bevy::math::Quat::from_rotation_z(d.spin);
        d.radius *= outer;
        let width = slot / outer;
        let radius = 1. - ticks / outer - width * 0.5;
        let pixels = self.camera.mounted(d).pixel_radius(self.size);
        let clear = self.clearance(pose, d, true);
        // Withdraw whole glyphs before the opaque cut reaches their strokes.
        let clear = |p, pad: f32| {
            sockets.iter().fold(clear(p, pad), |a, socket| {
                let gap = d.point(p * d.radius).distance(socket.center) - socket.radius;
                a.min((gap / (pad * d.radius) - 1.).clamp(0., 1.))
            })
        };
        let legible = legibility(pixels * width);
        self.dial(
            d,
            [
                TRACK,
                ticks / outer,
                width,
                if width > 0.11 { 16. } else { 32. },
            ],
        );
        let orbit = d.radius * radius;
        let height = width * d.radius;
        let span = PI * 0.5 - 3. * height / orbit;
        let repeats = (span * orbit / (5.6 * height)).ceil() as usize;
        for i in 0..4 {
            let axis = PI * 0.5 * i as f32;
            let p = polar(axis, orbit);
            let alpha = clear(p / d.radius, width * 1.2);
            let key = if i % 2 == 0 {
                "thorn"
            } else if self.style == Some(rig::Style::Amber) {
                "wing"
            } else {
                "spire"
            };
            self.stamp(key, d, p, axis, Vec2::new(2.4, 1.) * height, alpha);
            if legible > 0. {
                self.ribbon(
                    d,
                    if self.style == Some(rig::Style::Amber) && i % 2 == 0 {
                        ["A", "S", "T", "R", "A"]
                    } else {
                        super::RUNES
                    },
                    repeats,
                    0.,
                    |s| {
                        let up = Vec2::from_angle(axis - 1.5 * height / orbit - s / orbit);
                        let alpha = clear(up * radius, width * 0.72);
                        (up * (orbit - 0.23 * height), -up.perp(), alpha * legible)
                    },
                    span * orbit,
                );
            }
        }
    }

    fn area(
        &mut self,
        d: Disc,
        Disk { center, radius }: Disk,
        cut: Option<Disk>,
        fill: f32,
        reverse: bool,
    ) {
        let kind = if reverse && self.assembled && self.style.is_some() && cut.is_some() {
            CARVED
        } else if reverse {
            REVERSE
        } else {
            REGION
        };
        let mut params = [kind, 0., 0., 0.];
        if let Some(cut) = cut {
            if center.distance(cut.center) + radius <= cut.radius {
                return;
            }
            let delta = (cut.center - center) / radius;
            params = [kind, delta.x, delta.y, cut.radius / radius];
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

    pub(super) fn drawing(
        &mut self,
        mut d: Disc,
        drawing: &Drawing,
        pose: Option<&Pose>,
        wire: bool,
    ) {
        // Intensity belongs to this drawing, never to wire or the next cover.
        if !wire {
            self.intensity = drawing.intensity.unwrap_or(1.);
        }
        let sockets: Vec<_> = pose
            .into_iter()
            .flat_map(|p| p.sockets(d, drawing))
            .collect();
        let holes = pose.map_or_else(Vec::new, |p| hinges(p, d));
        let mut pixels = self.camera.mounted(d).pixel_radius(self.size);
        let assemble = self.assembled && self.style.is_some() && !wire;
        if drawing.border {
            if assemble {
                self.channel(d, pose, 0.99, 0.055, BORDER_SLOT, &sockets);
            } else if !wire && pixels > 80. {
                let border = detail_weight(pixels, 80.);
                match self.style {
                    Some(rig::Style::Frost) => {
                        let dense = detail_weight(pixels, 160.);
                        for (count, weight) in [(8, 1. - dense), (12, dense)] {
                            if weight > 0. {
                                self.inscription(
                                    Disc {
                                        opacity: d.opacity * border * weight,
                                        ..d
                                    },
                                    super::RUNES,
                                    count,
                                );
                            }
                        }
                    }
                    Some(rig::Style::Amber) => self.lace(d, &self.sprites["scroll"], border, 0.),
                    None => (),
                }
            }
            d.radius *= BORDER_SCALE;
            pixels *= BORDER_SCALE;
        }
        d.rotation *= bevy::math::Quat::from_rotation_z(d.spin);
        let areas: Vec<_> = drawing
            .regions
            .iter()
            .map(|r| Area::sample(r, Input(pose)))
            .collect();
        if assemble
            && pose.is_some()
            && let Some([outer, ticks, slot]) = rail_channel(drawing, &areas)
        {
            self.channel(Disc { spin: 0., ..d }, pose, outer, ticks, slot, &sockets);
        }
        let strokes = Stroke::trace(drawing, Input(pose), pixels);
        if assemble {
            self.edging(d, pose, &strokes, drawing, pixels, &holes);
        }
        let point = |xy: Vec2| d.point(xy * d.radius);
        let visibility = self.visibility;
        for (stroke, path) in strokes.iter().zip(&drawing.paths) {
            self.visibility = visibility.scaled(stroke.weight);
            let masks = Area::masks(path, &areas, &holes);
            let width = stroke_width(
                path,
                pixels,
                pose.is_some() && self.style.is_some() && !wire,
            );
            // Perspective: cut chords in the drawing plane. Planar: cut the
            // ink quad itself, so the pen cannot reach back into the mask.
            let (masks, clips) = if pose.is_some() {
                (masks, Vec::new())
            } else {
                let clips = masks
                    .into_iter()
                    .map(|area| Mask::new(area, d, self.size))
                    .collect();
                (Vec::new(), clips)
            };
            stroke.visible(&masks, |a, b| {
                // Cover the subpixel wedges between consecutive chords of a curve.
                let fringe = if pose.is_some()
                    && !matches!(
                        path.shape,
                        Shape::Ticks { .. }
                            | Shape::Fold(_)
                            | Shape::Polygon { .. }
                            | Shape::Star { .. }
                    ) {
                    (b - a).normalize_or_zero() / (d.radius * self.size.y)
                } else {
                    Vec2::ZERO
                };
                self.segment(point(a - fringe), point(b + fringe), 1., width, &clips)
            });
            if assemble
                && let Shape::Polygon { opening, sides, .. } = path.shape
                && opening > 0.
            {
                let clear = self.clearance(pose, d, false);
                // Keep the open edge free. Point each ornament along the bisector.
                for &[tip, _] in stroke.edges.iter().skip(1) {
                    let size = tip.length() * (PI / sides as f32).sin() * 0.14;
                    let p = tip * (1. - size / tip.length()) * d.radius;
                    let alpha = clear(p / d.radius, size * 0.7);
                    self.stamp(
                        "corner",
                        d,
                        p,
                        tip.to_angle(),
                        Vec2::splat(size * d.radius),
                        alpha,
                    );
                }
            }
            for &anchor in &stroke.anchors {
                self.area(d, anchor, None, 0., false);
                if !wire {
                    let axis = anchor.center.to_angle();
                    if self.style == Some(rig::Style::Amber)
                        && matches!(path.shape, Shape::Gears { .. })
                    {
                        self.stamp(
                            "wheel",
                            d,
                            anchor.center * d.radius,
                            axis,
                            Vec2::splat(1.8 * anchor.radius * d.radius),
                            1.,
                        );
                        continue;
                    }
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
            self.visibility = visibility.scaled(detail_weight(pixels, region.min_radius_px));
            if self.visibility.structure == 0. {
                continue;
            }
            self.area(
                d,
                area.outer,
                area.cut,
                if wire { 0. } else { region.fill },
                region.reverse && !wire,
            );
            if region.seals.is_empty() || (pose.is_none() && wire) {
                continue;
            }
            let seats = area.seats(region.seals.len());
            let opacity = self.clearance(pose.filter(|_| assemble), d, false);
            if assemble
                && region.reverse
                && let Some(hole) = area.cut
            {
                for pair in seats.windows(2) {
                    let p = pair[0].center.midpoint(pair[1].center);
                    let margin = (area.outer.radius - p.distance(area.outer.center))
                        .min(p.distance(hole.center) - hole.radius);
                    let free = pair
                        .iter()
                        .map(|s| s.center.distance(p) - s.radius)
                        .fold(margin, f32::min);
                    if free > 0. {
                        let axis = (p - area.outer.center).to_angle();
                        self.stamp(
                            "wisp",
                            d,
                            p * d.radius,
                            axis,
                            Vec2::new(1.6, 1.) * free * d.radius,
                            opacity(p, free) * ((pixels * free - 5.) / 6.).clamp(0., 1.),
                        );
                    }
                }
            }
            for (seat, key) in seats.into_iter().zip(&region.seals) {
                self.area(d, seat, None, 0., false);
                let weight = if self.style.is_some() {
                    detail_weight(pixels * seat.radius, MIN_SEAL_PX)
                } else {
                    1.
                };
                if wire || weight == 0. {
                    continue;
                }
                let center = seat.center * d.radius;
                let angle = (seat.center - area.outer.center).to_angle();
                let radius = seat.radius * d.radius * 0.7;
                let alpha = opacity(seat.center, seat.radius) * weight;
                if region.reverse {
                    self.intaglio(
                        Disc {
                            center: d.point(center),
                            spin: angle,
                            opacity: d.opacity * alpha,
                            radius,
                            ..d
                        },
                        key,
                    );
                } else {
                    self.stamp(key, d, center, angle, Vec2::splat(radius * 2.), alpha);
                }
            }
        }
        self.visibility = visibility;
        // A coplanar backing cuts all host ink, including the track and light.
        for socket in sockets {
            self.dial(socket, [super::PLATE, 0., 0., 0.]);
        }
        self.intensity = 1.;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Batch, INTAGLIO, PLATE, ROUND, RUNES, fixture_batch, fixture_pack as load, sprite_params,
    };
    use super::*;
    use crate::{Camera, Composition, Emphasis, POSTER_SIZE, Planar};
    use rig::{Formation, Motif, Phase, Rig};
    use serde_json::{Value, json};

    fn window() -> Value {
        serde_json::from_slice(include_bytes!("../../../rig/drawings/window.json")).unwrap()
    }

    fn dressed_config(plan: Value, mode: Emphasis) -> anyhow::Result<Vec<u8>> {
        let plan: Composition = serde_json::from_value(plan)?;
        Ok(plan.select_with(15, Some(0), Some(mode))?.winner.config)
    }

    fn dressed(plan: Value, mode: Emphasis) -> anyhow::Result<Pose> {
        Ok(load(&dressed_config(plan, mode)?)?.formation.initial_pose())
    }

    fn flares(batch: &Batch) -> Vec<Vec4> {
        batch
            .vertices
            .as_chunks::<6>()
            .0
            .iter()
            .filter(|v| v[0].params[0] == super::super::FLARE)
            .map(|q| (Vec4::from(q[0].clip) + Vec4::from(q[2].clip)) * 0.5)
            .collect()
    }

    #[test]
    fn eccentric_rim_never_cuts_into_its_plates() -> anyhow::Result<()> {
        // The origin is outside the far arc of this inverted pentagon.
        let pose = dressed(
            json!({"band":{"tiled":false,"hole":0.75,"rim":vec![0.95;5],
            "seats":vec![json!([null,null]);5],
            "inversion":{"pole":[0.38069988,-0.08466173],"radius":0.42}}}),
            Emphasis::Trace,
        )?;
        // Only the far arc would have room for a lip if turned inward.
        // Keep the complete wire without emitting that extra stroke.
        let bare = assembled_batch().build(&pose, POSTER_SIZE).len();
        assert_eq!(fixture_batch().build(&pose, POSTER_SIZE).len(), bare);
        Ok(())
    }

    #[test]
    fn tile_and_arm_only_dress_the_outer_wall_and_free_plates() -> anyhow::Result<()> {
        let pose = dressed(
            json!({"radial":{"hole":0.2,"rim":vec![1.;5],"sectors":[
                {"tile":[null,null]}, {"arm":{"mirror":true,"seat":null}},null,null,null
            ]}}),
            Emphasis::Echo,
        )?;
        let Some(Motif::Drawing(d)) = pose.motifs().next() else {
            unreachable!()
        };
        let outer: Vec<_> = d.paths.iter().filter(|p| p.engrave).collect();
        assert_eq!(outer.len(), 1);
        let Shape::Fold(points) = &outer[0].shape else {
            unreachable!()
        };
        assert!(points.iter().all(|p| Vec2::from(*p).length() > 0.99));
        let seats = pose.formation.children();
        assert_eq!(seats.len(), 5);
        assert!(seats[..2].iter().all(|s| s.seal.is_some()));
        assert!(seats[2..].iter().all(|s| s.seal.is_none()));
        Ok(())
    }

    #[test]
    fn frieze_ink_leaves_the_opposite_cells_alone() -> anyhow::Result<()> {
        let mut batch = fixture_batch();
        for mode in [Emphasis::Echo, Emphasis::Trace] {
            let mut render = |ornament: Value| -> anyhow::Result<_> {
                let pose = dressed(
                    json!({"radial":{"hole":0.21,"rim":vec![1.;5],"sectors":[
                        {"frieze":{"ornament":ornament,"seat":"blank"}},
                        null,{"tile":["blank","blank"]},null,null
                    ]}}),
                    mode,
                )?;
                batch.build(&pose, POSTER_SIZE);
                let left = stamps(&batch, &pose, RUNES[0])
                    .filter(|(p, _, alpha)| p.x < 0. && *alpha > 0.)
                    .collect::<Vec<_>>();
                let right = flares(&batch).iter().filter(|p| p.x > 0.).count();
                Ok((left, right))
            };
            let (cells, bare) = render(Value::Null)?;
            assert_eq!(cells.is_empty(), mode == Emphasis::Echo);
            for ornament in [json!("script"), json!({"stars":3})] {
                let (left, right) = render(ornament)?;
                assert_eq!(left, cells, "{mode:?}");
                assert!(right > bare);
            }
        }
        Ok(())
    }

    #[test]
    fn rim_follows_the_exposed_edge_and_drops_type_before_the_line() -> anyhow::Result<()> {
        let mut input = json!({"band":{"tiled":false,"hole":0.3,"rim":vec![0.8; 6],
            "seats":[[null,"blank"],null,null,null,null,null]}});
        let mut batch = fixture_batch();
        for inv in [false, true] {
            if inv {
                input["band"]["inversion"] = json!({"radius":0.43,"pole":[0.01,-0.02]});
            }
            let pose = dressed(input.clone(), Emphasis::Trace)?;
            let Some(Motif::Drawing(d)) = pose.motifs().next() else {
                unreachable!()
            };
            let key = d.edging.as_deref().unwrap();
            let rims: Vec<_> = d.paths.iter().filter(|p| p.engrave).collect();
            assert_eq!(rims.len(), 1);
            let rim = Stroke::sample(rims[0], &pose);
            assert_eq!(rim.edges.len() > 1, inv);
            let a = rim.edges.first().unwrap()[0];
            let b = rim.edges.last().unwrap()[1];
            let sign = a.perp_dot(b).signum();
            batch.build(&pose, POSTER_SIZE);
            let cam = Camera::new(&pose, POSTER_SIZE).mounted(pose.rings[0]);
            let lights = flares(&batch);
            assert_eq!(lights.len(), stamps(&batch, &pose, key).count());
            for symbol in [key, RUNES[0]] {
                let marks = stamps(&batch, &pose, symbol).collect::<Vec<_>>();
                assert!(!marks.is_empty());
                for (p, r, alpha) in marks {
                    if symbol == key {
                        let center = cam.clip(p.extend(0.));
                        assert!(lights.iter().any(|c| c.abs_diff_eq(center, 1e-5)));
                    }
                    assert!(alpha > 0. && p.length() + r < 1.);
                    assert!(sign * a.normalize().perp_dot(p) > r);
                    assert!(sign * p.perp_dot(b.normalize()) > r);
                    assert!(
                        rim.edges
                            .iter()
                            .any(|[x, y]| sign * (y - x).normalize().perp_dot(p - x) < -r)
                    );
                }
            }
            let small = [420, 300];
            let reduced = batch.build(&pose, small).len();
            assert!(flares(&batch).is_empty());
            assert!(sprite_params(&batch, RUNES[0], 5.).is_none());
            batch.assembled = true;
            assert!(batch.build(&pose, small).len() < reduced);
            batch.assembled = false;
            let echo = dressed(input.clone(), Emphasis::Echo)?;
            let plates = echo.formation.children();
            assert_eq!(plates[0].seal.as_deref(), Some(key));
            assert!(plates[1].seal.is_none());
        }
        Ok(())
    }

    #[test]
    fn a_bulging_rim_reserves_the_tip_of_its_longest_tick() {
        let mut checked = false;
        stroke(&[[0.6, -0.5], [0.99, 0.], [0.6, 0.5]]).rim(|_, h, at| {
            let (p, _, lip) = at(0.5);
            assert!(h > 0. && h <= 0.01 / 2.12);
            assert!((lip + (lip - p).normalize() * h * 0.32).length() <= 1.);
            checked = true;
        });
        assert!(checked);
        stroke(&[[0.4, 0.], [0.4, 0.]]).rim(|_, _, _| panic!("no arc length"));
    }

    #[test]
    fn imprint_light_and_seal_share_a_visible_star() -> anyhow::Result<()> {
        let pose = dressed(json!({"imprint":{"sectors":5,"gap":1}}), Emphasis::Trace)?;
        let Some(Motif::Drawing(d)) = pose.motifs().next() else {
            unreachable!()
        };
        let mut batch = fixture_batch();
        for (size, sealed) in [(POSTER_SIZE, true), ([336, 240], true), ([112, 80], false)] {
            batch.build(&pose, size);
            let mut lights = flares(&batch);
            assert!(!lights.is_empty());
            let cam = Camera::new(&pose, size).mounted(pose.rings[0]);
            let px = cam.pixel_radius(Vec2::from(size.map(|v| v as f32)));
            for path in &d.paths {
                if let Shape::Star { center, .. } = path.shape
                    && px > path.min_radius_px
                {
                    let clip = cam.clip(Vec2::from(center).extend(0.));
                    let index = lights
                        .iter()
                        .position(|c| c.abs_diff_eq(clip, 1e-5))
                        .unwrap();
                    lights.swap_remove(index);
                }
            }
            assert!(lights.is_empty());
            // Count even transparent quads: unreadable stamps should not be emitted.
            assert_eq!(
                stamps(&batch, &pose, d.edging.as_deref().unwrap())
                    .next()
                    .is_some(),
                sealed
            );
        }
        Ok(())
    }

    #[test]
    fn projected_star_fades_with_its_light_before_the_cut_rim() -> anyhow::Result<()> {
        let mut config = window();
        config["style"] = "amber".into();
        config["assembled"] = true.into();
        config["rings"][0]["motif"]["drawing"] = json!({
            "edging":"gate",
            "regions":[{"outer":{"radius":0.9},"cut":{"radius":0.25},"min_radius_px":40}],
            "paths":[{"shape":{"star":{"tips":5,"inner":0.5}}, "scale":0.6,
                      "angle_deg":0,"width":2,"engrave":true,"min_radius_px":80}]
        });
        let mut pose = load(&serde_json::to_vec(&config)?)?
            .formation
            .initial_pose();
        pose.yaw = 0.;
        let mut batch = fixture_batch();
        let mut sample = |height| {
            let vertices = batch.build(&pose, [height, height]);
            let weight = |kind| {
                vertices
                    .iter()
                    .find(|v| v.params[0] == kind)
                    .map_or(0., |v| v.visibility * v.ink[3])
            };
            let rim = vertices
                .iter()
                .find(|v| v.params[0] == REGION)
                .map_or(0., |v| {
                    assert!((v.params[3] - 0.25 / 0.9).abs() < 1e-6);
                    v.visibility
                });
            (weight(0.), weight(super::super::FLARE), rim)
        };
        let (line, light, rim) = sample(222); // 89.91 px
        assert!((0.48..0.51).contains(&line) && (line - light).abs() < 1e-5);
        assert_eq!(rim, 1.);
        assert_eq!(sample(180), (0., 0., 1.));
        assert!((0.48..0.51).contains(&sample(111).2));
        assert_eq!(sample(90), (0., 0., 0.));
        Ok(())
    }

    #[test]
    fn only_echo_marks_the_unoccupied_cell() -> anyhow::Result<()> {
        for mode in [Emphasis::Trace, Emphasis::Echo] {
            let pose = dressed(json!({"split":{"north":{"rail":{}}}}), mode)?;
            let [north, south] = pose.formation.children() else {
                unreachable!()
            };
            assert!(north.instance.is_some() && north.seal.is_none());
            assert_eq!(south.seal.is_some(), mode == Emphasis::Echo);
        }
        Ok(())
    }

    #[test]
    fn one_seal_can_guide_the_arc_or_pair_its_ends() -> anyhow::Result<()> {
        let arc = |mode| dressed(json!({"rail":{"sweep":-250}}), mode);
        let trace = arc(Emphasis::Trace)?;
        let echo = arc(Emphasis::Echo)?;
        assert_eq!(trace.satellites, echo.satellites);
        assert_eq!(trace.formation.relations(), echo.formation.relations());
        let seats = echo.formation.children();
        let seal = seats[0].seal.as_deref().unwrap();
        assert_eq!(seats[3].seal.as_deref(), Some(seal));
        for pose in [&trace, &echo] {
            let seats = pose.formation.children();
            assert!(seats[1].seal.is_none() && seats[2].seal.is_none());
        }
        assert!(trace.formation.children()[0].seal.is_none());

        let mut batch = fixture_batch();
        let arc = *batch
            .build(&echo, POSTER_SIZE)
            .iter()
            .find(|v| v.params[0] == 0.)
            .unwrap();
        assert!(sprite_params(&batch, seal, 5.).is_none());
        let same_arc = batch
            .build(&trace, POSTER_SIZE)
            .iter()
            .find(|v| v.params[0] == 0. && v.clip == arc.clip)
            .unwrap();
        assert!(same_arc.params[2] > arc.params[2]);
        assert!(sprite_params(&batch, seal, 5.).is_some());
        Ok(())
    }

    #[test]
    fn folded_seat_cuts_both_arc_and_graduations_at_the_rim() -> anyhow::Result<()> {
        let config = dressed_config(json!({"rail":{"sweep":197}}), Emphasis::Trace)?;
        let mut layout: Value = serde_json::from_slice(&config)?;
        layout["children"][2]["face"] = json!({"annulus":{"inner":0.6}});
        let mut scene = crate::Scene::from_formation(&serde_json::from_value(layout)?);
        scene.set_forms(serde_json::from_value(json!({
            "initial":"a","seconds":1,"redirect":"target",
            "forms":{"a":{"along_arc":{"start":[0.,22.],"relay":[0.,22.]}}}
        }))?)?;
        let pose = scene.pose();
        let inverse = Camera::new(pose, POSTER_SIZE)
            .plate(pose.rings[0])
            .inverse();
        let mut batch = fixture_batch();
        let vertices = batch.build(pose, POSTER_SIZE);
        for (i, inner) in [(0, 0.), (2, 0.6)] {
            let seat = pose.satellites[i];
            let mut nearest = f32::INFINITY;
            let mut through = false;
            for v in vertices.iter().filter(|v| v.params[0] == 0.) {
                let p = inverse * Vec4::from(v.clip).xyw();
                let r = (p.truncate() / p.z).distance(seat.center.truncate()) / seat.radius;
                through |= r < 0.05;
                if inner == 0. || r > inner + 0.05 {
                    nearest = nearest.min(r);
                }
            }
            assert_eq!(through, inner > 0., "seat {i}");
            assert!((nearest - 1.).abs() < 0.05, "seat {i}: {nearest}");
        }
        Ok(())
    }

    #[test]
    fn shortening_the_arc_drops_script_before_the_edging() -> anyhow::Result<()> {
        let mut batch = fixture_batch();
        let mut bare = assembled_batch();
        for (sweep, seal, script) in [(40, true, true), (25, true, false), (15, false, false)] {
            let pose = dressed(json!({"rail":{"sweep":sweep}}), Emphasis::Trace)?;
            let Some(Motif::Drawing(d)) = pose.formation.motifs().next() else {
                unreachable!()
            };
            let count = batch.build(&pose, POSTER_SIZE).len();
            let has = |key: &str| sprite_params(&batch, key, 5.).is_some();
            assert_eq!(RUNES.into_iter().any(has), script, "{sweep}°");
            assert_eq!(has(d.edging.as_deref().unwrap()), seal, "{sweep}°");
            if !seal {
                assert_eq!(count, bare.build(&pose, POSTER_SIZE).len());
            }
        }
        Ok(())
    }

    #[test]
    fn adjacent_walls_leave_the_acute_tip_clear() -> anyhow::Result<()> {
        // Keep the same walls without a nested arc's own terminal seal.
        let pose = dressed(json!({"split":{}}), Emphasis::Trace)?;
        let mut batch = fixture_batch();
        batch.build(&pose, POSTER_SIZE);
        let Some(rig::Motif::Drawing(drawing)) = pose.formation.motifs().next() else {
            unreachable!()
        };
        let marks: Vec<_> = stamps(&batch, &pose, drawing.edging.as_deref().unwrap())
            .filter(|&(_, _, alpha)| alpha > 0.5)
            .collect();
        assert!(marks.len() >= 2);
        let paths = Stroke::trace(drawing, &pose, f32::INFINITY);
        for (i, &(p, r, _)) in marks.iter().enumerate() {
            let fits = pose.formation.relations().iter().any(|rule| {
                let rig::Relation::Cell { seat, walls } = rule else {
                    unreachable!()
                };
                let [x, y, _] =
                    pose.formation.children()[pose.formation.seat_index(seat).unwrap()].offset;
                let mut gaps = walls.map(|[path, segment]| {
                    let [a, b] = paths[path].edges[segment];
                    let normal = (b - a).perp().normalize();
                    (p - a).dot(normal) * (Vec2::new(x, y) - a).dot(normal).signum()
                });
                // The whole stamp must be inside one cell and closer to
                // its own wall than to either neighbor, even at the tips.
                gaps.sort_by(f32::total_cmp);
                gaps[0] >= r && gaps[1] - gaps[0] >= 2. * r
            });
            assert!(fits, "stamp crosses a wall or crowds a tip at {p}");
            for &(q, s, _) in &marks[..i] {
                assert!(
                    p.distance(q) >= r + s,
                    "adjacent stamps overlap at {p} and {q}"
                );
            }
        }
        Ok(())
    }

    fn assembled_batch() -> Batch {
        let mut batch = fixture_batch();
        batch.assembled = true;
        batch
    }

    // Parallel planes keep both triangles intact. Recover each stamp's centre
    // and bounding radius from opposite corners in the base ring's coordinates.
    fn stamps<'a>(
        batch: &'a Batch,
        pose: &Pose,
        key: &str,
    ) -> impl Iterator<Item = (Vec2, f32, f32)> + 'a {
        let uv = &batch.sprites[key].uv[..2];
        let inverse = Camera::new(pose, POSTER_SIZE)
            .plate(pose.rings[0])
            .inverse();
        batch
            .vertices
            .as_chunks::<6>()
            .0
            .iter()
            .filter(move |q| q[0].uv == uv && matches!(q[0].params[0], 5. | 8. | INTAGLIO))
            .map(move |q| {
                let point = |i: usize| {
                    let p = inverse * Vec4::from(q[i].clip).xyw();
                    p.truncate() / p.z
                };
                let (a, b) = (point(0), point(2));
                (a.midpoint(b), a.distance(b) * 0.5, q[0].ink[3])
            })
    }

    #[test]
    fn seed_assembly_follows_the_pose_across_a_shared_batch() -> anyhow::Result<()> {
        let mut batch = fixture_batch();
        let sample = crate::generate::first_candidate(8, rig::Playback::Lunar)?;
        let score = Formation::parse(&sample.config)?;
        let mut legacy: Value = serde_json::from_slice(&sample.config)?;
        legacy.as_object_mut().unwrap().remove("assembled");
        let legacy = serde_json::from_value::<Formation>(legacy)?;
        let pose = |formation| Rig::with_formation(Phase::New, formation).pose(2.75);
        let (seed, legacy) = (pose(score), pose(legacy));
        for (toggle, expected) in [(false, CARVED), (true, REVERSE)] {
            batch.assembled = toggle;
            let vertices = batch.build(&seed, POSTER_SIZE);
            assert!(vertices.iter().any(|v| v.params[0] == expected));
            assert_eq!(
                vertices.iter().any(|v| v.params[0] == TRACK),
                expected == CARVED
            );
            let reference = bytemuck::cast_slice::<_, u8>(vertices).to_vec();
            batch.assembled = !toggle;
            let manual = batch.build(&legacy, POSTER_SIZE);
            assert!(
                reference == bytemuck::cast_slice::<_, u8>(manual),
                "toggle={toggle}"
            );
        }
        batch.assembled = true;
        let wire = pose(sample.wire);
        assert!(
            batch
                .build(&wire, POSTER_SIZE)
                .iter()
                .all(|v| !matches!(v.params[0], CARVED | TRACK | REVERSE))
        );
        Ok(())
    }

    #[test]
    fn a_neighbor_fades_seals_and_wisp_but_keeps_both_seat_rims() {
        let mut batch = fixture_batch();
        let mut config = window();
        config["style"] = "frost".into();
        for reverse in [true, false] {
            config["rings"][0]["motif"]["drawing"] = json!({"regions":[{
                "outer":{"radius":([1; 4])}, "cut":{"x":([0.3; 4]),"radius":([0.78; 4])},
                "reverse":reverse, "seals":["gate","oracle"]
            }]});
            // Both seals and the gap between them lie on the left of the cut.
            for (x, assembled, alpha) in [(-0.7, true, 0.), (0.7, true, 1.), (-0.7, false, 1.)] {
                config["children"] = json!([
                    {"id":"cover","parent":"base","offset":[x,0,0],"scale":0.38}
                ]);
                let score = serde_json::from_value(config.clone()).unwrap();
                let pose = Rig::with_formation(Phase::New, score).pose(0.);
                batch.assembled = assembled;
                batch.build(&pose, POSTER_SIZE);
                let ink = |key| stamps(&batch, &pose, key).next().map(|(_, _, a)| a);
                assert_eq!(ink("gate"), Some(alpha));
                assert_eq!(ink("oracle"), Some(alpha));
                assert_eq!(ink("wisp"), (reverse && assembled).then_some(alpha));
                let rims = batch
                    .vertices
                    .iter()
                    .filter(|v| v.params == [REGION, 0., 0., 0.]);
                assert_eq!(rims.count(), 2 * 6);
            }
        }
    }

    #[test]
    fn a_parent_beam_releases_the_mounted_channel_when_it_fades() {
        let mut config = window();
        config["assembled"] = true.into();
        config["rings"][0]["motif"]["drawing"] = json!({"regions":[{"outer":{"radius":([1; 4])}}]});
        let mut local = window();
        local["style"] = "frost".into();
        local["rings"][0]["motif"]["drawing"] =
            json!({"border": true, "regions":[{"outer":{"radius":([1; 4])}}]});
        config["formations"] = json!({"inner":local});
        config["children"] = json!([
            {"id":"plate","parent":"base","offset":[0,0,0],"scale":0.5,"instance":{"formation":"inner"}},
            {"id":"a","parent":"base","offset":[-0.8,0,0],"scale":0.1},
            {"id":"b","parent":"base","offset":[0.8,0,0],"scale":0.1}
        ]);
        config["links"] = json!([{"from":"a","to":"b","route":{"beam":{"gauge":0.035}},
            "power":{"lace":[true,false,true,false]}}]);
        let score = serde_json::from_value::<Formation>(config).unwrap();
        let mut batch = fixture_batch();
        for phase in [Phase::New, Phase::Quarter] {
            let pose = Rig::with_formation(phase, score.clone()).pose(0.);
            batch.build(&pose, POSTER_SIZE);
            assert_eq!(
                sprite_params(&batch, "thorn", 5.).is_some(),
                phase == Phase::Quarter
            );
            assert!(sprite_params(&batch, "spire", 5.).is_some());
        }
    }

    #[test]
    fn double_rail_scales_ticks_and_hides_unreadable_glyphs() {
        let mut config = window();
        config["style"] = "amber".into();
        config["rings"][0]["motif"]["drawing"] = json!({"regions":[
            {"outer":{"radius":[0.9,0.9,0.9,0.9]}},
            {"outer":{"radius":[0.86,0.84,0.86,0.84]}}
        ]});
        let formation: Formation = serde_json::from_value(config).unwrap();
        let mut batch = assembled_batch();
        for (phase, ticks, slot, divisions) in [
            (Phase::New, 0.04, 0.085, 32.),
            (Phase::Quarter, 0.06, 0.12, 16.),
        ] {
            let pose = Rig::with_formation(phase, formation.clone()).pose(0.);
            for size in [POSTER_SIZE, [336, 240]] {
                let track = batch
                    .build(&pose, size)
                    .iter()
                    .find(|v| v.params[0] == TRACK)
                    .unwrap();
                let [_, depth, width, count] = track.params;
                assert!((depth * 0.9 - ticks).abs() < 1e-6 && (width * 0.9 - slot).abs() < 1e-6);
                assert_eq!(count, divisions);
                assert_eq!(
                    sprite_params(&batch, "quill", 5.).is_some(),
                    size == POSTER_SIZE
                );
            }
        }
    }

    #[test]
    fn socket_withdraws_the_whole_letter_outside_its_rim() {
        let mut config = window();
        config["style"] = "frost".into();
        config["rings"][0]["motif"]["drawing"] = json!({
            "border":true, "regions":[{"outer":{"radius":1}}], "sockets":{"pin":4}
        });
        config["children"] = json!([
            {"id":"pin","parent":"base","offset":[0.47,-0.22,0.1],"scale":0.08}
        ]);
        let pose =
            Rig::with_formation(Phase::New, serde_json::from_value(config).unwrap()).pose(0.);
        let mut batch = assembled_batch();
        batch.build(&pose, POSTER_SIZE);
        let letters = || stamps(&batch, &pose, "quill");
        let (p, _, alpha) = letters().find(|(p, _, _)| p.x > 0.8).unwrap();
        assert!(p.distance(Vec2::new(0.47, -0.22)) > 0.32);
        assert_eq!(alpha, 0.);
        assert!(letters().any(|(p, _, a)| p.x < -0.8 && a > 0.9));
    }

    #[test]
    fn mounted_letters_only_yield_to_walls_at_or_in_front_of_them() {
        let mut channel = window();
        channel["style"] = "amber".into();
        channel["rings"][0]["motif"]["drawing"] =
            json!({"border":true,"regions":[{"outer":{"radius":1}}]});
        let mut config = window();
        config["formations"] = json!({"channel":channel});
        config["children"] = json!([
            {"id":"dial","parent":"base","offset":[0,0,0.2],"scale":0.8,"instance":{"formation":"channel"}},
            {"id":"ring","parent":"base","offset":[0.68,-0.18,0.2],"scale":1.1,"face":{"annulus":{"inner":0.45}}}
        ]);
        let mut batch = assembled_batch();
        for (z, expected) in [(0.35, 0.), (0.2, 0.), (0.05, 1.)] {
            config["children"][1]["offset"][2] = z.into();
            let pose =
                Rig::with_formation(Phase::New, serde_json::from_value(config.clone()).unwrap())
                    .pose(0.);
            batch.build(&pose, POSTER_SIZE);
            assert!(
                stamps(&batch, &pose, "A").any(|(p, _, a)| p.x > 0.6 && a > 0.9),
                "bore at {z}"
            );
            let (_, _, alpha) = stamps(&batch, &pose, "quill")
                .find(|(p, _, _)| p.y > 0.6)
                .unwrap();
            assert_eq!(alpha, expected, "wall at {z}");
        }
    }

    #[test]
    fn letters_ignore_only_the_rails_behind_their_plane() {
        let mut config = window();
        config["style"] = "frost".into();
        config["rings"][0]["motif"]["drawing"] =
            json!({"border":true,"regions":[{"outer":{"radius":1}}]});
        config["children"] = json!([
            {"id":"west","parent":"base","offset":[-1.2,-0.84,0],"scale":0.08},
            {"id":"east","parent":"base","offset":[1.2,-0.84,0],"scale":0.08}
        ]);
        config["links"] = json!([{"from":"west","to":"east","power":"always","route":{"beam":{}}}]);
        let mut batch = assembled_batch();
        for (z, expected) in [(-0.1, 1.), (0., 0.), (0.1, 0.)] {
            for end in config["children"].as_array_mut().unwrap() {
                end["offset"][2] = z.into();
            }
            let pose =
                Rig::with_formation(Phase::New, serde_json::from_value(config.clone()).unwrap())
                    .pose(0.);
            batch.build(&pose, POSTER_SIZE);
            let (_, _, alpha) = stamps(&batch, &pose, "quill")
                .find(|(p, _, _)| p.y < -0.8)
                .unwrap();
            assert_eq!(alpha, expected, "beam at {z}");
        }
    }

    #[test]
    fn open_frame_keeps_letters_clear_of_corners_seats_and_bridges() {
        let mut config = window();
        config["style"] = "frost".into();
        config["rings"][0]["motif"]["drawing"] = json!({"border":true,"paths":[{
            "shape":{"polygon":{"sides":4,"opening":0.5}},
            "scale":[1.1,1.1,1.1,1.1],"angle_deg":[45,45,45,45],"width":2
        }]});
        config["children"] = json!([
            {"id":"seat","parent":"base","offset":[0.84,-0.22,0],"scale":0.1},
            {"id":"west","parent":"base","offset":[-1.2,0.15,0],"scale":0.08},
            {"id":"hub","parent":"base","offset":[-0.22,0.15,0],"scale":0.08},
            {"id":"south","parent":"base","offset":[-0.22,-1.2,0],"scale":0.08}
        ]);
        config["links"] = json!([
            {"from":"west","to":"hub","power":"always"},
            {"from":"hub","to":"south","power":"always","route":{"beam":{"gauge":0.02}}}
        ]);
        let pose =
            Rig::with_formation(Phase::New, serde_json::from_value(config).unwrap()).pose(0.);
        let mut batch = assembled_batch();
        batch.build(&pose, POSTER_SIZE);
        let corners = stamps(&batch, &pose, "corner").collect::<Vec<_>>();
        assert_eq!(corners.len(), 4);
        for tip in super::super::unit_square() {
            assert!(
                corners
                    .iter()
                    .any(|(p, _, a)| p.distance(tip * 0.56) < 0.02 && *a > 0.9)
            );
        }
        let ink_at = |x, y| {
            stamps(&batch, &pose, "quill")
                .find(|(p, _, _)| p.distance(Vec2::new(x, y)) < 0.08)
                .unwrap()
                .2
        };
        assert!(ink_at(0.22, 0.84) > 0.9); // open arc
        assert!(ink_at(0.84, -0.22) < 0.1); // seat
        assert!(ink_at(-0.84, 0.23) < 0.1); // common tangent
        assert!(ink_at(-0.22, -0.84) < 0.1); // beam
        assert!(ink_at(0.62, 0.62) < 0.1); // corner after the border inset
    }

    #[test]
    fn wisps_fit_between_the_rims_and_seal_seats() {
        let mut config = window();
        config["style"] = "frost".into();
        let region = &mut config["rings"][0]["motif"]["drawing"]["regions"][0];
        region["outer"]["radius"] = [1.; 4].into();
        region["cut"] = json!({"x":[0.2,0.2,0.2,0.2],"radius":[0.48,1.1,0.48,1.1]});
        let formation: Formation = serde_json::from_value(config).unwrap();
        let mut batch = assembled_batch();
        // The seats limit the broad crescent, the outer rim limits the thin one.
        for (phase, hole) in [(Phase::New, 0.48), (Phase::Quarter, 1.1)] {
            let pose = Rig::with_formation(phase, formation.clone()).pose(0.);
            batch.build(&pose, POSTER_SIZE);
            let cut = Vec2::new(0.2, 0.);
            let seats = Area {
                outer: Disk {
                    center: Vec2::ZERO,
                    radius: 1.,
                },
                cut: Some(Disk {
                    center: cut,
                    radius: hole,
                }),
            }
            .seats(5);
            let wisps = stamps(&batch, &pose, "wisp").collect::<Vec<_>>();
            assert_eq!(wisps.len(), seats.len() - 1);
            for (p, r, alpha) in wisps {
                assert!(r > 0. && alpha > 0.);
                assert!(p.length() + r <= 1. && p.distance(cut) >= hole + r);
                assert!(seats.iter().all(|s| p.distance(s.center) >= s.radius + r));
            }
        }
        // The atlas also admits a single-channel vine in this slot.
        let sdf = fixture_batch().sprites.remove("cloud").unwrap();
        batch.sprites.insert("wisp".into(), sdf);
        batch.build(
            &Rig::with_formation(Phase::New, formation).pose(0.),
            POSTER_SIZE,
        );
        assert!(sprite_params(&batch, "wisp", 8.).is_some());
    }

    #[test]
    fn assembly_keeps_the_aperture_and_wire_geometry() {
        let mut config = window();
        config["style"] = "frost".into();
        config["rings"][0]["motif"]["drawing"]["border"] = true.into();
        let mut batch = fixture_batch();
        for wire in [false, true] {
            config["rings"][0]["motif"]["drawing"]["wireframe"] = wire.into();
            let formation = Formation::parse(&serde_json::to_vec(&config).unwrap()).unwrap();
            let pose = Rig::with_formation(Phase::New, formation).pose(2.75);
            let mut geometry = |assembled| {
                batch.assembled = assembled;
                let vertices = batch.build(&pose, crate::POSTER_SIZE);
                assert_eq!(
                    vertices.iter().any(|v| v.params[0] == TRACK),
                    assembled && !wire
                );
                let reverse = if assembled { CARVED } else { REVERSE };
                assert_eq!(vertices.iter().any(|v| v.params[0] == reverse), !wire);
                vertices
                    .iter()
                    .filter(|v| matches!(v.params[0], 0. | REGION | REVERSE | CARVED))
                    .map(|v| (v.clip, [v.params[1], v.params[2], v.params[3]]))
                    .collect::<Vec<_>>()
            };
            assert_eq!(geometry(false), geometry(true));
        }
    }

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
        for raw in [
            include_bytes!("../../../rig/drawings/tide.json").as_slice(),
            include_bytes!("../../../rig/drawings/eclipse.json"),
            include_bytes!("../../../rig/drawings/corners.json"),
            include_bytes!("../../../rig/drawings/fold.json"),
            include_bytes!("../../../rig/drawings/weave.json"),
            include_bytes!("../../../rig/drawings/braid.json"),
            include_bytes!("../../../rig/drawings/clockwork.json"),
            include_bytes!("../../../rig/drawings/window.json"),
        ] {
            let mut config: serde_json::Value = serde_json::from_slice(raw).unwrap();
            config["rings"][0]["motif"]["drawing"]["wireframe"] = true.into();
            let wire = serde_json::to_vec(&config).unwrap();
            let geometry = |bytes: &[u8], wireframe: bool| {
                let pack = load(bytes).unwrap();
                let mut batch = super::super::Batch::new(pack.atlas.sprites);
                let rig = Rig::with_formation(Phase::Quarter, pack.formation);
                let vertices = batch.build(&rig.pose(0.), crate::POSTER_SIZE);
                let lines: Vec<_> = vertices
                    .iter()
                    .filter_map(|v| {
                        let mut params = v.params;
                        if !wireframe && params[0] == REVERSE {
                            params[0] = REGION;
                        }
                        matches!(params[0], 0. | REGION).then_some((v.clip, params))
                    })
                    .collect();
                (vertices.len(), lines)
            };
            let (total, decorated) = geometry(raw, false);
            let (count, outlines) = geometry(&wire, true);
            assert!(total > count && count > 0);
            assert_eq!(count, outlines.len());
            assert_eq!(outlines, decorated);
        }
    }

    #[test]
    fn window_switches_cut_surface_and_seal_together() {
        let mut config = window();
        let mut batch = fixture_batch();
        for (reverse, wire, surface, seal) in [
            (true, false, REVERSE, Some(INTAGLIO)),
            (false, false, REGION, Some(5.)),
            (true, true, REGION, None),
        ] {
            let drawing = &mut config["rings"][0]["motif"]["drawing"];
            drawing["regions"][0]["reverse"] = reverse.into();
            drawing["wireframe"] = wire.into();
            let formation = Formation::parse(&serde_json::to_vec(&config).unwrap()).unwrap();
            let pose = Rig::with_formation(Phase::New, formation).pose(0.);
            let vertices = batch.build(&pose, crate::POSTER_SIZE);
            let has = |kind: f32| vertices.iter().any(|v| v.params[0] == kind);
            assert_eq!(has(REVERSE), surface == REVERSE);
            assert_eq!(has(INTAGLIO), seal == Some(INTAGLIO));
            assert_eq!(has(5.), seal == Some(5.));
            assert!(
                vertices
                    .iter()
                    .any(|v| v.params[0] == surface && v.params[3] > 0.)
            );
        }
    }

    #[test]
    fn pack_rejects_invalid_drawing_geometry_references_and_art() {
        let mut config = window();
        config["rings"][0]["motif"]["drawing"]["edging"] = "wing".into();
        let error = load(&serde_json::to_vec(&config).unwrap()).err().unwrap();
        assert!(error.to_string().contains("not a seal: wing"));

        let fold = include_bytes!("../../../rig/drawings/fold.json").as_slice();
        let mut drawing: Value = serde_json::from_slice(fold).unwrap();
        drawing["rings"][0]["motif"]["drawing"]["paths"][3]["seal"] = "wing".into();
        let error = load(&serde_json::to_vec(&drawing).unwrap()).err().unwrap();
        assert!(error.to_string().contains("not a seal: wing"));
        for (field, value) in [("engrave", json!(true)), ("seal", json!("gate"))] {
            let mut polygon: Value = serde_json::from_slice(fold).unwrap();
            polygon["rings"][0]["motif"]["drawing"]["paths"][0][field] = value;
            assert!(load(&serde_json::to_vec(&polygon).unwrap()).is_err());
        }
        let weave = include_bytes!("../../../rig/drawings/weave.json").as_slice();
        for (source, field, value) in [
            (fold, "", json!({})),
            (
                fold,
                "/paths/0/shape",
                json!({"knot":{"lobes":4,"inner":[0.4,0.4,0.4,0.4],"gap":0.1}}),
            ),
            (
                fold,
                "/paths/0/shape",
                json!({"gears":{"driver":18,"follower":0,"speed":1}}),
            ),
            (
                fold,
                "/paths/0/shape",
                json!({"ticks":{"count":12,"major":0,"inner":0.9}}),
            ),
            (
                fold,
                "/paths/0/shape",
                json!({"ticks":{"count":12,"major":5,"inner":0.9}}),
            ),
            (fold, "/regions/0/cut/radius/2", json!(0)),
            (fold, "/regions/0/fill", json!(1.1)),
            (fold, "/regions/1/seals/0", json!("wing")),
            (fold, "/paths/0/shape/polygon/sides", json!(2)),
            (
                fold,
                "/paths/0/shape",
                json!({"polygon":{"sides":6,"step":2}}),
            ),
            (
                fold,
                "/paths/0/shape",
                json!({"spiral":{"turns":0,"inner":0.2}}),
            ),
            (
                fold,
                "/paths/0/shape",
                json!({"polygon":{"sides":5,"step":6}}),
            ),
            (
                fold,
                "/paths/0/shape",
                json!({"hypotrochoid":{"lobes":6,"reach":0}}),
            ),
            (
                fold,
                "/paths/0/shape",
                json!({"arches":{"lobes":7,"inner":0,"shoulder":0.5}}),
            ),
            (fold, "/paths/0/shape", json!({"rose":{"frequency":0}})),
            (fold, "/paths/0/shape/polygon/opening", json!(1)),
            (fold, "/paths/1/behind/0", json!(3)),
            (fold, "/paths/1/scale/3", json!(-1)),
            (fold, "/paths/1/width", json!(0)),
            (weave, "/paths/0/shape/petals/inner", json!(0)),
            (weave, "/paths/1/shape/star/inner", json!(1)),
            (weave, "/paths/1/weave/with", json!(1)),
            (weave, "/paths/1/weave/gap", json!(0)),
        ] {
            let mut config: Value = serde_json::from_slice(source).unwrap();
            *config["rings"][0]["motif"]["drawing"]
                .pointer_mut(field)
                .unwrap() = value;
            assert!(
                load(&serde_json::to_vec(&config).unwrap()).is_err(),
                "{field}"
            );
        }
    }

    fn stroke(points: &[[f32; 2]]) -> Stroke {
        Stroke {
            weight: 1.,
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
    fn a_covering_cut_removes_both_fill_and_seats() {
        let pose = Rig::new(Phase::New).pose(0.);
        let outer = Disk {
            center: Vec2::ZERO,
            radius: 1.,
        };
        for (x, covered) in [(0.5, true), (3., false)] {
            let cut = Some(Disk {
                center: Vec2::X * x,
                radius: 1.5,
            });
            let seats = Area { outer, cut }.seats(3);
            assert_eq!(seats.len(), if covered { 0 } else { 3 });
            let layers = super::super::layers_at(&pose, None, 0, |pen| {
                pen.area(pose.core(), outer, cut, 0.5, false)
            });
            assert_eq!(layers.iter().all(Vec::is_empty), covered);
        }
    }

    #[test]
    fn gap_wraps_both_ways_across_a_closed_seam() {
        for (at, start, end) in [(0.125, 0.375, 0.125), (3.875, 0.125, 0.375)] {
            let mut ring = stroke(&[[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]]);
            ring.interrupt(at, 0.25, 4.);
            let mut ends = vec![];
            ring.visible(&[], |a, b| ends.push((a, b)));
            assert_eq!(ends[0].0, Vec2::X * start);
            assert_eq!(ends.last().unwrap().1, Vec2::Y * end);
        }
    }

    #[test]
    fn four_crossings_alternate_without_extending_earlier_edges() {
        let mut a = stroke(&[[-2., 0.], [0., 0.], [2., 0.]]);
        let mut b = stroke(&[
            [-1.5, -1.],
            [-1.5, 1.],
            [-0.5, 1.],
            [-0.5, -1.],
            [0.5, -1.],
            [0.5, 1.],
            [1.5, 1.],
            [1.5, -1.],
        ]);
        a.weave(&mut b, 0.25);
        let mut spans = vec![];
        a.visible(&[], |p, q| spans.push((p.x, q.x)));
        assert_eq!(spans, [(-2., -1.75), (-1.25, 0.), (0., 0.25), (0.75, 2.)]);
        let mut through = vec![];
        b.visible(&[], |p, q| {
            assert!(p.y.abs() <= 1. && q.y.abs() <= 1.);
            if p.y * q.y < 0. {
                through.push(p.x);
            }
        });
        assert_eq!(through, [-1.5, 0.5]);
    }

    fn sample(shape: Shape) -> Stroke {
        sample_scaled(1., shape)
    }

    fn sample_scaled(scale: f32, shape: Shape) -> Stroke {
        let path = Path {
            engrave: false,
            seal: None,
            min_radius_px: 0.,
            shape,
            scale: [scale; 4],
            angle_deg: [0.; 4],
            width: 1.,
            behind: vec![],
            weave: None,
        };
        Stroke::sample(&path, &Rig::new(Phase::New).pose(0.))
    }

    #[test]
    fn knot_visits_each_crossing_twice_and_breaks_only_the_underpass() {
        for (lobes, inner, scale) in [(3, 0.3, 1.), (5, 0.58, 0.81)] {
            let knot = sample_scaled(
                scale,
                Shape::Knot {
                    lobes,
                    inner: [inner; 4],
                    gap: 0.045,
                },
            );
            let n = knot.edges.len();
            assert_eq!(knot.edges[n - 1][1], knot.edges[0][0]);
            let mut visible = 0.;
            knot.visible(&[], |a, b| visible += a.distance(b));
            let mut length = 0.;
            for (i, (a, _, start, len)) in knot.segments().enumerate() {
                if i % (LOBE_STEPS / 2) == 0 {
                    assert!(a.distance(knot.edges[(i + n / 2) % n][0]) < 1e-5);
                    let cut = knot.gaps.iter().any(|&(lo, hi)| lo <= start && start < hi);
                    assert_eq!(cut, i % LOBE_STEPS == 0);
                }
                length += len;
            }
            assert!((length - visible - 0.09 * lobes as f32).abs() < 1e-4);
        }
    }

    #[test]
    fn ratchet_drops_radially_and_ticks_mark_each_fifth_division() {
        let ratchet = sample_scaled(
            0.8,
            Shape::Ratchet {
                teeth: 12,
                inner: 0.75,
            },
        );
        assert_eq!(ratchet.edges.len(), 24);
        for (i, pair) in ratchet.edges.as_chunks::<2>().0.iter().enumerate() {
            let [tip, root] = pair[0];
            assert!((tip.length() - 0.8).abs() < 1e-5);
            assert!(root.distance(tip * 0.75) < 1e-5);
            assert_eq!(pair[1], [root, ratchet.edges[(2 * i + 2) % 24][0]]);
        }
        let ticks = sample_scaled(
            0.8,
            Shape::Ticks {
                count: 30,
                major: 5,
                inner: 0.75,
            },
        );
        assert_eq!(ticks.edges.len(), 30);
        for (i, &[start, end]) in ticks.edges.iter().enumerate() {
            let axis = Vec2::from_angle(TAU * i as f32 / 30.);
            let radius = if i % 5 == 0 { 0.6 } else { 0.7 };
            assert!(start.distance(axis * radius) < 1e-5);
            assert!(end.distance(axis * 0.8) < 1e-5);
        }
    }

    #[test]
    fn changing_tooth_counts_keeps_pitch_contact_and_opposite_rotation() {
        for (driver, follower) in [(18, 30), (24, 19)] {
            let path = Path {
                engrave: false,
                seal: None,
                min_radius_px: 0.,
                shape: Shape::Gears {
                    driver,
                    follower,
                    speed: 1.,
                },
                scale: [0.75; 4],
                angle_deg: [0.; 4],
                width: 1.,
                behind: vec![],
                weave: None,
            };
            let rig = Rig::new(Phase::New);
            for time in [0., 0.07, 0.21] {
                let pair = Stroke::sample(&path, &rig.pose(time));
                let [left, right] = pair.anchors[..] else {
                    panic!()
                };
                assert!((left.center.distance(right.center) - 0.75).abs() < 1e-6);
                let pointer = |hub: Disk| {
                    let [a, b] = *pair.edges.iter().find(|e| e[0] == hub.center).unwrap();
                    (b - a).to_angle()
                };
                let a = pointer(left);
                let b = pointer(right);
                assert!((a - time as f32).abs() < 1e-5);
                let phase = a * driver as f32 + (b - PI) * follower as f32;
                assert!((phase.rem_euclid(TAU) - PI).abs() < 2e-5);
                let split = pair.edges.iter().position(|e| e[0] == left.center).unwrap();
                let mut first = stroke(&[]);
                let mut second = stroke(&[]);
                first.edges.extend_from_slice(&pair.edges[..split]);
                second.edges.extend_from_slice(&pair.edges[split + 1..]);
                first.weave(&mut second, 0.01);
                assert!(first.gaps.is_empty() && second.gaps.is_empty());
            }
        }
    }

    #[test]
    fn stepped_polygon_visits_each_vertex_and_spiral_stays_open() {
        let star = sample(Shape::Polygon {
            sides: 7,
            step: 3,
            opening: 0.,
            anchor: 0.,
        });
        assert_eq!(star.edges.len(), 7);
        for (edge, vertex) in star.edges.iter().zip([3, 6, 2, 5, 1, 4, 0]) {
            assert!(edge[1].abs_diff_eq(polar(TAU * vertex as f32 / 7., 1.), 1e-6));
        }
        let spiral = sample_scaled(
            0.5,
            Shape::Spiral {
                turns: -1.25,
                inner: 0.2,
            },
        );
        assert_eq!(spiral.edges[0][0], Vec2::X * 0.1);
        assert!(spiral.edges.last().unwrap()[1].abs_diff_eq(-Vec2::Y * 0.5, 1e-6));
    }

    #[test]
    fn odd_and_even_roses_trace_every_petal_once() {
        for (frequency, petals) in [(5, 5), (4, 8)] {
            let rose = sample(Shape::Rose { frequency });
            assert_eq!(rose.edges[0][0], rose.edges.last().unwrap()[1]);
            assert_eq!(
                rose.edges
                    .iter()
                    .filter(|[a, _]| a.length() > 0.9999)
                    .count(),
                petals
            );
        }
    }

    #[test]
    fn rolling_pen_and_arch_shoulders_preserve_their_radial_limits() {
        let radii = |shape, lobes| {
            let stroke = sample(shape);
            assert_eq!(stroke.edges[0][0], stroke.edges.last().unwrap()[1]);
            let r: Vec<_> = stroke.edges.iter().map(|[a, _]| a.length()).collect();
            assert!(r.iter().all(|&v| v <= 1. + 1e-6));
            assert_eq!(r.iter().filter(|&&v| v >= 1. - 1e-6).count(), lobes);
            r
        };
        for reach in [1., 2.8] {
            let r = radii(Shape::Hypotrochoid { lobes: 6, reach }, 6);
            // Halfway between tips the pen points back toward the centre.
            assert!((r[LOBE_STEPS / 2] - (5. - reach).abs() / (5. + reach)).abs() < 1e-6);
        }
        let shoulder_radius = |shoulder| {
            let r = radii(
                Shape::Arches {
                    lobes: 7,
                    inner: 0.38,
                    shoulder,
                },
                7,
            );
            assert!(r.iter().all(|&v| v >= 0.38 - 1e-6));
            assert_eq!(r.iter().filter(|&&v| v <= 0.38 + 1e-6).count(), 7);
            r[LOBE_STEPS / 4]
        };
        assert!(shoulder_radius(0.95) > shoulder_radius(0.));
    }

    #[test]
    fn editing_a_nested_rose_preserves_its_sibling_and_moving_seat() {
        let studies = crate::wireframes().unwrap();
        let rig = |name| {
            let (_, config) = studies.iter().find(|(key, _)| *key == name).unwrap();
            Rig::with_formation(
                Phase::New,
                Formation::parse(&serde_json::to_vec(config).unwrap()).unwrap(),
            )
        };
        let mut original = rig("local-nested");
        let mut edited = rig("local-edited");
        for r in [&mut original, &mut edited] {
            r.select(Phase::Quarter, 0.);
            let before = r.pose(1.6);
            r.select(Phase::Gibbous, 1.6);
            assert_eq!(before.satellites, r.pose(1.6).satellites);
        }
        let mut batch = super::super::fixture_batch();
        for t in [1.6, 2.4, 5.3] {
            let (a, b) = (original.pose(t), edited.pose(t));
            assert_eq!(a.satellites, b.satellites);
            assert_eq!(a.instances[0], b.instances[0]);
            assert_eq!(a.instances[1].1.satellites, b.instances[1].1.satellites);
            assert_ne!(
                batch.build(&a, crate::POSTER_SIZE).len(),
                batch.build(&b, crate::POSTER_SIZE).len()
            );
        }
    }

    #[test]
    fn axis_crosses_each_diamond_vertex_once() {
        let mut diamond = sample(Shape::Polygon {
            sides: 4,
            step: 1,
            opening: 0.,
            anchor: 0.,
        });
        assert_eq!(diamond.edges.len(), 4); // No extra seam when opening is zero.
        let mut axis = stroke(&[[0., -1.5], [0., 1.5]]);
        axis.weave(&mut diamond, 0.125);
        assert_eq!(axis.gaps, [(0.375, 0.625)]);
        assert_eq!(diamond.gaps.len(), 1);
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

    #[test]
    fn planar_intensity_applies_only_to_the_current_drawing() -> anyhow::Result<()> {
        let line = json!({"shape":{"fold":[[-1,0],[1,0]]},"scale":0.75,"width":4});
        let print = Planar::parse(&serde_json::to_vec(&json!({
            "size":[512,256],"index":0,"style":"frost","layers":[
                {"address":"","center":[-112,0],"radius":96,"cover":false,
                 "drawing":{"intensity":0.1,"paths":[line]}},
                {"address":"next","center":[112,0],"radius":80,"cover":true,
                 "detail":{"intensity":0.5,"paths":[line]},
                 "drawing":{"paths":[line]}}
            ]
        }))?)?;
        let mut batch = fixture_batch();
        // Frost and wire both have unit blue before the drawing's intensity.
        let mut ink = |wire| {
            batch
                .planar(&print, wire)
                .as_chunks::<6>()
                .0
                .iter()
                .map(|q| (q[0].params[0], q[0].ink[2]))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ink(false),
            [(ROUND, 0.1), (PLATE, 1.), (ROUND, 0.5), (ROUND, 1.)]
        );
        assert_eq!(ink(true), [(ROUND, 1.), (PLATE, 1.), (ROUND, 1.)]);
        Ok(())
    }

    #[test]
    fn planar_wire_keeps_each_child_cover_without_its_ornaments() -> anyhow::Result<()> {
        // An open arc with a nested knot, engraved crescents and a script band.
        let print = Planar::select(2078000, [1344, 960], Some(0), None)?.winner;
        let mut batch = fixture_batch();
        for wire in [false, true] {
            let vertices = batch.planar(&print, wire);
            let covers = vertices.iter().filter(|v| v.params[0] == PLATE).count();
            assert_eq!(covers, 6 * (print.layers().len() - 1));
            for kind in [TRACK, INTAGLIO, CARVED] {
                assert_eq!(vertices.iter().any(|v| v.params[0] == kind), !wire);
            }
        }
        Ok(())
    }

    #[test]
    fn planar_wire_preserves_the_hole_and_underpass_in_pixels() -> anyhow::Result<()> {
        let print = Planar::parse(&serde_json::to_vec(&json!({
            "size":[512,256],"index":0,"style":"frost","layers":[
                {"address":"","center":[0,0],"radius":96,"cover":false,"drawing":{
                    "regions":[
                        {"outer":{"radius":0.5},"cut":{"radius":0.09375},"reverse":true},
                        {"outer":{"x":-0.75,"radius":0.125},"cut":{"x":-0.5,"radius":0.25}}
                    ],
                    "paths":[
                        {"shape":{"fold":[[-1,0],[1,0]]},"scale":1,"width":20,"behind":[0,1]},
                        {"shape":{"fold":[[0.75,-0.5],[0.75,0.5]]},"scale":1,"width":4,
                         "weave":{"with":0,"gap":0.1875}},
                        {"shape":{"fold":[[-1,0.5],[1,0.5]]},"scale":1,"width":4,"behind":[0]}
                    ]
                }}
            ]
        }))?)?;
        let mut batch = fixture_batch();
        for wire in [false, true] {
            // Probe the emitted triangles, including the tips. The 18 px
            // bore is narrower than the stroke and the tangent grazes the rim.
            let vertices = batch.planar(&print, wire);
            let covered = |x, y| {
                vertices.as_chunks::<3>().0.iter().any(|t| {
                    if t[0].params[0] != ROUND {
                        return false;
                    }
                    let [a, b, c] = [0, 1, 2].map(|i| {
                        Vec4::from(t[i].clip).xy() * Vec2::new(256., 128.) - Vec2::new(x, y)
                    });
                    a.perp_dot(b) <= 0. && b.perp_dot(c) <= 0. && c.perp_dot(a) <= 0.
                })
            };
            assert!(covered(2., 3.) && covered(2., 49.) && covered(52., 1.));
            assert!(!covered(42., 1.) && !covered(10., 1.) && !covered(8., 8.));
            assert!(!covered(-78., 1.) && covered(-66., 1.));
            assert!(covered(72., 16.) && !covered(72., 14.));
        }
        Ok(())
    }

    #[test]
    fn wireframes_use_only_strokes_and_masks_in_the_same_projection() {
        let mut batch = super::super::fixture_batch();
        for (name, score) in crate::wireframes().unwrap() {
            let pack = load(&serde_json::to_vec(&score).unwrap()).unwrap();
            let pose = Rig::with_formation(Phase::Gibbous, pack.formation).pose(0.);
            assert_eq!((pose.tilt, pose.yaw), (0., 0.), "{name}");
            let vertices = batch.build(&pose, crate::POSTER_SIZE);
            assert!(!vertices.is_empty());
            for v in vertices {
                assert!(
                    matches!(
                        v.params[0],
                        0. | REGION | super::super::PLATE | super::super::BEAM
                    ),
                    "{name}: {:?}",
                    v.params
                );
            }
        }
    }

    #[test]
    fn each_star_tip_keeps_the_eight_crossings_after_recomposition() {
        let studies = crate::wireframes().unwrap();
        for (key, count) in [("g5-knot", 4), ("dic-19", 3)] {
            let (_, score) = studies.iter().find(|(name, _)| *name == key).unwrap();
            let formation = Formation::parse(&serde_json::to_vec(score).unwrap()).unwrap();
            let pose = Rig::with_formation(Phase::Gibbous, formation).pose(0.);
            let Some(Motif::Drawing(d)) = pose.formation.motifs().next() else {
                panic!()
            };
            let mut cuts = Vec::new();
            for (i, stroke) in Stroke::trace(d, &pose, f32::INFINITY).iter().enumerate() {
                for (lo, hi) in &stroke.gaps {
                    let mid = (lo + hi) * 0.5;
                    let p = stroke
                        .segments()
                        .find_map(|(a, b, start, len)| {
                            let t = (mid - start) / len;
                            (0.0..1.).contains(&t).then(|| a.lerp(b, t))
                        })
                        .unwrap();
                    // From the left valley through the tip to the right valley.
                    let angle = (p.x.atan2(p.y) + PI / count as f32).rem_euclid(TAU);
                    // Record S1..S8 separately from the two extra fold crossings.
                    cuts.push((
                        angle,
                        if i == 1 {
                            "under"
                        } else if stroke.edges.len() == 1 {
                            "wing"
                        } else {
                            "over"
                        },
                    ));
                }
            }
            cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
            let order: Vec<_> = cuts.iter().map(|c| c.1).collect();
            assert_eq!(
                order,
                [
                    "under", "over", "over", "wing", "under", "over", "wing", "under", "under",
                    "over"
                ]
                .repeat(count),
                "{key}"
            );
        }
    }
}
