//! Fit the outer silhouette in the composition plane, with all root links active.
use super::{
    composition::{circle, line, offset_circle, polygon},
    quality,
};
use crate::{Camera, Formation, POSTER_SIZE};
use bevy::math::Vec2;
use serde_json::{Value, json};
use std::f32::consts::{PI, TAU};

const RIM: f32 = 0.70;

// Angular shadow of the part of a disc beyond RIM. If the tangent falls
// inside the rim, use the circle intersection instead.
fn shadow(center: Vec2, radius: f32) -> Option<(f32, f32)> {
    let d = center.length();
    if d + radius <= RIM {
        return None;
    }
    let half = if d * d - radius * radius >= RIM * RIM {
        (radius / d).asin()
    } else {
        ((d * d + RIM * RIM - radius * radius) / (2. * d * RIM))
            .clamp(-1., 1.)
            .acos()
    };
    let start = (center.to_angle() - half).rem_euclid(TAU);
    Some((start, start + 2. * half))
}

fn widest_gap(blocked: &mut [(f32, f32)]) -> (f32, f32) {
    blocked.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    // Carry the last covered angle across the seam, including nested spans.
    let mut end = blocked.iter().map(|&(_, b)| b).fold(0., f32::max) - TAU;
    let mut best = (0., 0.);
    for &(a, b) in blocked.iter() {
        let half = (a - end) * 0.5;
        if half > best.1 {
            best = (a - half, half);
        }
        end = end.max(b);
    }
    best
}

pub(super) fn apply(
    layout: &mut Value,
    key: u8,
    optional: &[String],
) -> anyhow::Result<Option<Formation>> {
    let Some(score) = Formation::candidate(layout, optional)? else {
        return Ok(None);
    };
    let Some(drawing) = fit(&score, key) else {
        return Ok(Some(score));
    };
    // The contour and its partition share one plane. A complete second
    // halo would close the gap again.
    layout["rings"].as_array_mut().unwrap().truncate(1);
    layout["rings"][0]["motif"]["drawing"] = drawing;
    // Keep the engraved core in front of that plane throughout the fold.
    // Lift and angle share a phase weight, and |sin t| <= |t|.
    for (i, seat) in score.children().iter().enumerate() {
        if seat.fold_delta_deg == [0.; 4] {
            continue;
        }
        let mut unfold = seat.unfold;
        for (delta, angle) in unfold.iter_mut().zip(seat.fold_delta_deg) {
            delta[2] = delta[2].max(seat.scale * quality::INK * angle.to_radians().abs());
        }
        layout["children"][i]["unfold"] = unfold.into();
    }
    Formation::candidate(layout, optional)
}

fn fit(score: &Formation, key: u8) -> Option<Value> {
    // The low two bits already select the fallback layout. Use the
    // remaining bits for the contour without advancing the seed stream.
    let kind = (key / 4) % 3;
    if kind == 0 {
        return None;
    }
    let pose = score.initial_pose();
    let mut obstacles: Vec<_> = pose
        .satellites
        .iter()
        .map(|disc| (disc.center.truncate(), disc.radius + 0.025))
        .collect();
    quality::visit_bridges(
        &pose,
        Camera::new(&pose, POSTER_SIZE),
        &mut Default::default(),
        |point, _| {
            obstacles.push((point.truncate(), 0.035));
            Ok(())
        },
    )
    .ok()?;
    let mut blocked: Vec<_> = obstacles
        .iter()
        .filter_map(|&(p, r)| shadow(p, r))
        .collect();
    let (angle, half) = widest_gap(&mut blocked);
    if kind == 1 {
        arc(angle, half, &obstacles)
    } else {
        let sides = 3 + key % 4;
        let companion = (pose.rings.len() > 1).then_some(4 + key / 12 % 3);
        chamber(angle, half, sides, companion)
    }
}

fn arc(angle: f32, half: f32, obstacles: &[(Vec2, f32)]) -> Option<Value> {
    if half < 30_f32.to_radians() {
        return None;
    }
    let axis = Vec2::from_angle(angle);
    let half = half.min(105_f32.to_radians());
    // A shorter arc carries less mass. Let mounts overlapping the back
    // cover up to half the belly without collapsing it into a hairline.
    let full = 0.44 - 0.065 * half;
    let room = obstacles
        .iter()
        .map(|&(p, r)| p.distance(-axis) - r)
        .fold(full, f32::min)
        .max(0.);
    let width = (full + room) * 0.5;
    // Fix the two tips first. For unit outer radius and belly width w,
    // the cutting circle has radius 1 + d - w at offset d.
    let d = width * (2. - width) / (2. * (1. - width + half.cos()));
    let mut arc = circle(1.);
    arc["cut"] = offset_circle(axis * d, 1. + d - width)["outer"].take();
    arc["fill"] = 0.18.into();
    Some(json!({"wireframe":true,"regions":[arc]}))
}

fn chamber(angle: f32, half: f32, sides: u8, companion: Option<u8>) -> Option<Value> {
    // Point a vertex into the gap. A chord ends on its flanks, while a
    // second frame continues beyond both intersections.
    let slope = (PI / f32::from(sides)).tan();
    let mut frame = polygon(sides, 1., angle.to_degrees());
    frame["width"] = 3.6.into();
    let partition = if let Some(other) = companion {
        let turn = PI / f32::from(other);
        let foot = (turn.cos() * (1.04 - 0.14 * half / PI)).max(0.72);
        let span = (1. - foot) / slope;
        if span.atan2(foot) > half.min(turn) {
            return None;
        }
        let mut boundary = polygon(other, foot / turn.cos(), (angle - turn).to_degrees());
        boundary["width"] = 2.6.into();
        boundary
    } else {
        // Intersect the flanks with the two limiting rays of the clear
        // sector. Keep the chord beyond RIM and leave a legible pocket.
        let foot = (1. / (1. + half.min(PI / 4.).tan() * slope)).max(0.72);
        if foot > 0.88 {
            return None;
        }
        let axis = Vec2::from_angle(angle);
        let side = axis.perp() * ((1. - foot) / slope);
        line(&[axis * foot - side, axis * foot + side], 2.6)
    };
    Some(json!({"wireframe":true,"paths":[frame,partition]}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rig::{Motif, Phase, Rig, Shape};
    use serde::Deserialize;

    #[test]
    fn shadow_ends_at_rim_intersections_or_outer_tangents() {
        // A disc covering the origin has no real tangent from the origin.
        let center = Vec2::X * 0.22;
        let (start, end) = shadow(center, 0.675).unwrap();
        assert!(start < TAU && end > TAU);
        for angle in [start, end] {
            let hit = Vec2::from_angle(angle) * RIM;
            assert!((hit.distance(center) - 0.675).abs() < 1e-5);
        }

        // At unit distance a radius of 0.5 gives a 30° tangent half-angle.
        let (start, end) = shadow(Vec2::Y, 0.5).unwrap();
        assert!((start - PI / 3.).abs() < 1e-5);
        assert!((end - 2. * PI / 3.).abs() < 1e-5);
    }

    #[test]
    fn rear_obstacle_narrows_the_arc_without_moving_its_tips() {
        let angle = 0.4;
        let half = PI / 3.;
        let width = |obstacles: &[_]| {
            let drawing = rig::Drawing::deserialize(arc(angle, half, obstacles).unwrap()).unwrap();
            let region = &drawing.regions[0];
            let cut = region.cut.as_ref().unwrap();
            let center = Vec2::new(cut.x[0], cut.y[0]);
            let belly = region.outer.radius[0] + center.length() - cut.radius[0];
            assert!(belly > 0. && belly <= 0.44);
            for tip in [angle - half, angle + half] {
                let point = Vec2::from_angle(tip) * region.outer.radius[0];
                assert!((point.distance(center) - cut.radius[0]).abs() < 1e-5);
            }
            belly
        };
        assert!(width(&[(-Vec2::from_angle(angle), 0.2)]) < width(&[]));
    }

    #[test]
    fn occupied_intervals_merge_across_zero() {
        let (axis, half) = widest_gap(&mut [(6., TAU + 1.), (0.1, 0.2), (2., 3.)]);
        assert_eq!((axis, half), (4.5, 1.5));
        assert!(arc(axis, 0.2, &[]).is_none());
        assert!(chamber(axis, 0.1, 4, None).is_none());
    }

    #[test]
    fn bridge_changes_the_gap_with_the_same_seats() -> anyhow::Result<()> {
        let sample = super::super::lunar_candidate(26, 7);
        let mut layout: Value = serde_json::from_slice(&sample.config)?;
        let drawing = &layout["rings"][0]["motif"]["drawing"];
        let cut = &drawing["regions"][0]["cut"];
        let Some(Motif::Drawing(wire)) = sample.wire.motifs().next() else {
            panic!()
        };
        let arc = wire.regions[0].cut.as_ref().unwrap();
        assert_eq!(cut["radius"][0], arc.radius[0]);
        assert!(arc.y[0] < 0. && arc.x[0].abs() < 0.01);

        layout["links"] = json!([]);
        let no_links = Formation::parse(&serde_json::to_vec(&layout)?)?;
        let open = fit(&no_links, 4).unwrap();
        assert!(open["regions"][0]["cut"]["x"][0].as_f64().unwrap() > 0.1);
        Ok(())
    }

    #[test]
    fn folded_plates_keep_their_engraving_above_the_contour() -> anyhow::Result<()> {
        use bevy::math::Vec3;
        for (seed, index) in [(1, 11), (26, 7), (8, 1), (30, 2)] {
            let (_, wire) = quality::cluster(seed, index, crate::Playback::Lunar);
            let pose = Rig::with_formation(Phase::Gibbous, wire).pose(0.);
            let normal = pose.rings[0].rotation * Vec3::Z;
            for disc in pose.satellites {
                let axis = disc.rotation.inverse() * normal;
                let reach = disc.radius * quality::INK * axis.truncate().length();
                assert!(normal.dot(disc.center) > reach, "seed {seed}");
            }
        }
        Ok(())
    }

    #[test]
    fn chord_meets_both_flanks_and_a_second_frame_crosses_them() -> anyhow::Result<()> {
        for (seed, index) in [(30, 2), (8, 1)] {
            let sample = super::super::lunar_candidate(seed, index);
            let Some(Motif::Drawing(wire)) = sample.wire.motifs().next() else {
                panic!()
            };
            let [frame, partition] = &wire.paths[..] else {
                panic!()
            };
            let Shape::Polygon { sides, .. } = frame.shape else {
                panic!()
            };
            let angle = frame.angle_deg[0].to_radians();
            let tip = Vec2::from_angle(angle);
            let span = PI / f32::from(sides);
            match &partition.shape {
                Shape::Fold(points) if seed == 30 => {
                    for (i, sign) in [-1., 1.].into_iter().enumerate() {
                        let p = Vec2::from(points[i]);
                        let normal = Vec2::from_angle(angle + sign * span);
                        assert!((p.dot(normal) - span.cos()).abs() < 1e-5);
                        assert!((RIM..0.9).contains(&p.dot(tip)));
                    }
                }
                Shape::Polygon { sides, .. } if seed == 8 => {
                    let turn = PI / f32::from(*sides);
                    let foot = partition.scale[0] * turn.cos();
                    assert!((RIM..0.9).contains(&foot));
                    assert!((angle - partition.angle_deg[0].to_radians() - turn).abs() < 1e-5);
                    assert!((1. - foot) / span.tan() < foot * turn.tan());
                }
                _ => panic!("unexpected partition for seed {seed}"),
            }
        }
        Ok(())
    }
}
