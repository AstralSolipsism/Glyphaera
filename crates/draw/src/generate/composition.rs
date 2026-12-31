//! Compose ordinary formation JSON in local coordinates. No recipe or study
//! identifiers survive into the renderer.
use crate::geometry::spiral;
use anyhow::Result;
use bevy::math::Vec2;
use serde_json::{Value, json};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub(super) fn plane(mut drawing: Value, fold: f32, axis: f32) -> Value {
    drawing["wireframe"] = true.into();
    json!({"radius":([1; 4]), "depth":([0; 4]), "offset":0,"height":0,
        "fold_deg":([fold; 4]), "axis_deg":axis, "speed":0, "twist":0,
        "motif":{"drawing":drawing}})
}

pub(super) fn circle(radius: f32) -> Value {
    json!({"outer":{"radius":([radius; 4])}})
}

pub(super) fn offset_circle(center: Vec2, radius: f32) -> Value {
    let mut region = circle(radius);
    region["outer"]["x"] = [center.x; 4].into();
    region["outer"]["y"] = [center.y; 4].into();
    region
}

pub(super) fn path(shape: Value, scale: f32, angle: f32, width: f32) -> Value {
    json!({"shape":shape, "scale":([scale; 4]), "angle_deg":([angle; 4]), "width":width})
}

pub(super) fn polygon(sides: u8, scale: f32, angle: f32) -> Value {
    path(json!({"polygon":{"sides":sides}}), scale, angle, 1.8)
}

pub(super) fn line(points: &[Vec2], width: f32) -> Value {
    let fold: Vec<_> = points.iter().map(|p| p.to_array()).collect();
    path(json!({"fold":fold}), 1., 0., width)
}

pub(super) fn score(regions: Vec<Value>, paths: Vec<Value>) -> Value {
    json!({"tilt_deg":([0; 4]),"arc_turns":([0; 4]),"shell_xyz_deg":([0; 3]),
        "rings":[plane(json!({"regions":regions,"paths":paths}),0.,0.)],
        "children":[], "links":[]})
}

fn load(bytes: &[u8]) -> Result<Value> {
    let mut score: Value = serde_json::from_slice(bytes)?;
    for ring in score["rings"].as_array_mut().unwrap() {
        ring["motif"]["drawing"]["wireframe"] = true.into();
    }
    Ok(score)
}

pub(super) fn mount<'a>(
    score: &'a mut Value,
    id: &str,
    at: Vec2,
    radius: f32,
    depth: f32,
    local: Option<Value>,
) -> &'a mut Value {
    let mut seat = json!({"id":id,"parent":"base","offset":[at.x,at.y,depth],
        "scale":radius,"face":"plate"});
    if let Some(local) = local {
        seat["instance"] = json!({"formation":id});
        score["formations"][id] = local;
    }
    let seats = score["children"].as_array_mut().unwrap();
    seats.push(seat);
    seats.last_mut().unwrap()
}

// A chain can run along an open spiral or a chord. The caller supplies the
// trajectory and the local score, independently of how seats are linked.
pub(super) fn chain<const N: usize>(
    score: &mut Value,
    seats: [(f32, Option<Value>); N],
    at: impl Fn(f32) -> Vec2,
    gauge: Option<f32>,
) {
    for (i, (r, local)) in seats.into_iter().enumerate() {
        let t = i as f32 / (N - 1).max(1) as f32;
        let id = format!("node{i}");
        // A beam terminates at the rim only when both plates share its plane.
        let depth = if gauge.is_some() {
            0.1
        } else {
            0.06 + 0.06 * t
        };
        mount(score, &id, at(t), r, depth, local);
        if let Some(width) = gauge
            && i > 0
        {
            score["links"].as_array_mut().unwrap().push(json!({
                "from":format!("node{}",i-1),"to":id,"power":"always","route":{"beam":{"gauge":width}}
            }));
        }
    }
}

pub(super) fn dial(count: u8) -> Value {
    dial_at(count, 0.)
}

fn dial_at(count: u8, angle: f32) -> Value {
    let paths = (0..count)
        .map(|i| {
            let axis = Vec2::from_angle(angle.to_radians() + TAU * f32::from(i) / f32::from(count));
            line(&[axis * 0.36, axis * 0.85], 1.6)
        })
        .chain([
            polygon(count, 0.75, angle),
            polygon(count, 0.48, angle + 180. / f32::from(count)),
        ])
        .collect();
    score([0.96, 0.85, 0.36, 0.23].map(circle).into(), paths)
}

const STRAND_INNER: f64 = 0.34;
const STRAND_SCALE: f32 = 0.92;

fn strand(k: &[u8; 32], angle: f32) -> Value {
    score(
        vec![],
        vec![path(
            json!({"knot":{"lobes":3 + 2 * (k[1] % 3),"inner":STRAND_INNER,"gap":0.045}}),
            STRAND_SCALE,
            angle + f32::from(k[2] % 60),
            7.,
        )],
    )
}

pub(super) fn insert(k: &[u8; 32]) -> Value {
    insert_at(k, 0.)
}

pub(super) fn insert_at(k: &[u8; 32], angle: f32) -> Value {
    if k[4] & 1 == 0 {
        dial_at(6 + k[3] % 5, angle)
    } else {
        strand(k, angle)
    }
}

pub(super) fn structure(kind: u8, k: &[u8; 32], cast: bool) -> Option<(&'static str, Value)> {
    match kind {
        2 => {
            let mut layout = strand(k, 0.);
            if cast {
                // Inscribe the hinge in the knot's open eye. Offset gives it a tangent.
                let eye = STRAND_SCALE * STRAND_INNER as f32;
                let axis = Vec2::from_angle(f32::from(k[2] % 60).to_radians());
                mount(
                    &mut layout,
                    "eyelet",
                    axis * (eye * 0.2),
                    eye * 0.7,
                    0.,
                    Some(insert(k)),
                );
            }
            Some(("strand", layout))
        }
        3 => {
            let mut layout = dial(8);
            let shell = 0.44 + f32::from(k[1] % 8) * 0.01;
            let height = shell + 0.16;
            layout["tilt_deg"] = json!(-42.);
            layout["rings"][0]["depth"] = json!(0.2 - height);
            for (radius, fold) in [(shell, 0.), (shell - 0.1, 90.)] {
                let mut layer = plane(json!({"regions":[circle(1.)]}), fold, 0.);
                layer["radius"] = json!(radius);
                layer["depth"] = json!(0.2);
                layout["rings"].as_array_mut().unwrap().push(layer);
            }
            mount(
                &mut layout,
                "watch",
                Vec2::X * (shell + 0.38),
                0.26,
                if cast { 0. } else { height },
                Some(insert(k)),
            )["fold_deg"] = json!(if cast { 0 } else { 22 + k[3] % 24 });
            layout["relations"] = json!([{"orthogonal_rims":["meridian","crown"]}]);
            Some(("shell", layout))
        }
        _ => None,
    }
}

// A closed fold with an explicit seam, also for off-centre eyes. Equal
// radii give a regular polygon. Reuse vertex zero exactly for gap wrapping.
fn radial(center: Vec2, start: f32, pairs: usize, radii: [f32; 2], width: f32) -> Value {
    let vertices: Vec<_> = (0..=pairs * 2)
        .map(|i| {
            let j = i % (2 * pairs);
            center + Vec2::from_angle(start + PI * j as f32 / pairs as f32) * radii[j % 2]
        })
        .collect();
    line(&vertices, width)
}

pub(super) const MIN_RIM_PX: f32 = 3.;

pub(super) fn star(center: Vec2, axis: Vec2, reach: f32, tips: u8, inner: f32) -> Value {
    path(
        json!({"star":{"center":center.to_array(),"tips":tips,"inner":inner}}),
        reach,
        axis.to_angle().to_degrees(),
        2.2,
    )
}

// Imprints and interstitial eyes share the same projected detail levels.
pub(super) fn eye(
    center: Vec2,
    axis: Vec2,
    radius: f32,
    rim: f32,
    reach: f32,
    tips: u8,
    inner: f32,
) -> [Value; 2] {
    let mut outline = offset_circle(center, rim);
    outline["min_radius_px"] = (MIN_RIM_PX / radius).into();
    let mut mark = star(center, axis, reach, tips, inner);
    mark["engrave"] = true.into();
    mark["min_radius_px"] = (crate::mesh::MIN_SEAL_PX / radius).into();
    [outline, mark]
}

// At eight sectors the half chord is 0.68 sin(π/8) > 0.24.
// Keep the central star inside the remaining radius (0.44).
pub(super) fn satellites(axis: Vec2, sectors: u8) -> impl Iterator<Item = (u8, Vec2)> {
    (0..sectors).map(move |i| {
        (
            i,
            axis.rotate(Vec2::from_angle(TAU * f32::from(i) / f32::from(sectors))),
        )
    })
}

pub(super) const MARK_ORBIT: f32 = 0.68;
pub(super) const MARK_SCALE: f32 = 0.24;

// Expand in the drawing's unit disc. Only the resulting circles and strokes
// survive export, so a branch never owns a plane, clock or bridge endpoint.
pub(super) fn imprint(key: &[u8; 32], axis: Vec2, sectors: u8, gap: Option<u8>) -> Value {
    #[derive(Default)]
    struct Marks {
        regions: Vec<Value>,
        paths: Vec<Value>,
    }

    impl Marks {
        fn grow(
            &mut self,
            key: &[u8; 32],
            center: Vec2,
            axis: Vec2,
            radius: f32,
            sectors: u8,
            gap: Option<u8>,
        ) {
            let reach = radius * if sectors > 0 { 0.37 } else { 0.79 };
            let [rim, star] = eye(
                center,
                axis,
                radius,
                0.94 * radius,
                reach,
                4 + key[0] % 3,
                0.38 + 0.001 * f32::from(key[1]),
            );
            self.regions.push(rim);
            self.paths.push(star);

            for (i, dir) in satellites(axis, sectors) {
                if gap == Some(i) {
                    continue;
                }
                let child = blake3::keyed_hash(key, &[i]);
                let &[op, count, hole, ..] = child.as_bytes();
                // A branch needs space for its own centre on the smallest
                // supported mount. Its children can still reduce to outlines.
                let child_radius = radius * MARK_SCALE;
                let n = if child_radius * crate::mesh::MIN_INSTANCE_RADIUS_PX
                    >= crate::mesh::MIN_SEAL_PX
                    && op & 1 != 0
                {
                    3 + count % 4
                } else {
                    0
                };
                let open = (n > 0 && op & 2 != 0).then(|| hole % n);
                self.grow(
                    child.as_bytes(),
                    center + dir * (MARK_ORBIT * radius),
                    dir,
                    child_radius,
                    n,
                    open,
                );
            }
        }
    }

    let mut marks = Marks::default();
    marks.grow(key, Vec2::ZERO, axis, 1., sectors, gap);
    marks.regions.push(circle(0.41));
    marks.paths.push(polygon(
        sectors,
        0.31,
        axis.to_angle().to_degrees() + 180. / f32::from(sectors),
    ));
    score(marks.regions, marks.paths)
}

fn woven(mut path: Value, with: usize) -> Value {
    path["weave"] = json!({"with":with,"gap":0.026});
    path
}

// Follow the star counterclockwise from a valley. Each strand has its own
// seam: on the right arm the star passes below the petal and eye, above
// the belt and inner frame. The left arm sees the opposite order.
pub(super) fn knot(count: u8, reach: f32, eye_radius: f32, lobe: f32, teeth: usize) -> Value {
    let n = usize::from(count);
    let half = PI / n as f32;
    let valley = FRAC_PI_2 - half;
    let petals = path(
        json!({"petals":{"lobes":count,"inner":0.55/lobe}}),
        lobe,
        valley.to_degrees(),
        2.6,
    );
    let star = radial(Vec2::ZERO, valley, n, [0.28, reach], 4.);
    let mut paths = vec![
        petals,
        woven(star, 0),
        woven(polygon(96, 0.73, valley.to_degrees()), 1),
        woven(polygon(count * 4, 0.35, valley.to_degrees()), 1),
    ];
    for i in 0..n {
        let angle = FRAC_PI_2 + 2. * half * i as f32;
        let axis = Vec2::from_angle(angle);
        let center = axis * 0.76;
        // Both wings of the folded band run below the star, including
        // the right-hand crossing where the neighbouring petal runs above it.
        for sign in [-1., 1.] {
            let wing = axis.rotate(Vec2::from_angle(sign * half)) * 0.46;
            paths.push(woven(line(&[axis * 0.68, wing], 2.), 1));
        }
        paths.push(woven(radial(center, angle, 48, [eye_radius; 2], 4.), 1));
        if teeth > 0 {
            paths.push(radial(
                center,
                angle,
                teeth,
                [eye_radius * 0.72, eye_radius * 0.52],
                2.1,
            ));
        }
    }
    paths.extend([
        polygon(count, 0.27, 90.),
        polygon(count, 0.27, valley.to_degrees()),
    ]);
    score(vec![circle(0.12)], paths)
}

fn astrolabe(slope: f32, offset: f32, floor: Value, floor_angle: f32) -> Value {
    let mut sky = score(
        vec![circle(0.09)],
        vec![line(&[Vec2::NEG_Y * 0.94, Vec2::Y * 1.09], 2.8)],
    );
    let rings = sky["rings"].as_array_mut().unwrap();
    rings.push(plane(json!({"regions":[circle(0.37)]}), 0., 0.));
    for axis in [0., 60., 120.] {
        rings.push(plane(
            json!({"regions":[circle(0.37),circle(0.348)]}),
            68.,
            axis,
        ));
    }
    mount(&mut sky, "floor", Vec2::NEG_Y * 0.65, 1., 0., Some(floor))["fold_deg"] =
        floor_angle.into();
    // Use the second ring's local axes so the tilted disc also has roll.
    let high = mount(
        &mut sky,
        "ecliptic",
        Vec2::new(offset, 0.535),
        0.395,
        -0.09,
        Some(dial(7)),
    );
    high["parent"] = "meridian".into();
    high["fold_deg"] = slope.into();
    mount(&mut sky, "apex", Vec2::Y * 1.04, 0.19, 0., Some(dial(6)))["fold_deg"] = 65.into();
    sky
}

fn tangent_row(radii: &[f32], direction: Vec2) -> Value {
    let mut row = score(vec![circle(1.), circle(0.92)], vec![]);
    let mut cursor = -radii.iter().sum::<f32>();
    for (i, &r) in radii.iter().enumerate() {
        let id = format!("gear{i}");
        mount(
            &mut row,
            &id,
            direction * (cursor + r),
            r,
            0.,
            Some(dial(6 + i as u8 * 2)),
        );
        cursor += 2. * r;
    }
    row
}

fn scallop(n: usize, wheel: Value) -> Value {
    let mut cusp = score(vec![circle(0.83), circle(0.72)], vec![]);
    cusp["formations"]["wheel"] = wheel;
    for i in 0..n {
        let angle = FRAC_PI_2 + TAU * i as f32 / n as f32;
        let id = format!("seat{i}");
        let via = format!("joint{i}");
        mount(
            &mut cusp,
            &id,
            Vec2::from_angle(angle) * 0.8,
            0.24,
            0.08,
            None,
        )["instance"] = json!({"formation":"wheel"});
        let p = Vec2::from_angle(angle + PI / n as f32) * 0.39;
        mount(&mut cusp, &via, p, 0.033, 0.08, None);
        cusp["links"].as_array_mut().unwrap().push(json!({
            "from":id,"to":format!("seat{}",(i+1)%n),"power":"always","route":{"arc":{"via":via,"width":3}}
        }));
    }
    cusp
}

// The reference fixes the stack, not its motion. Retract the floor toward
// the axis as it levels so its lower edge stays inside the common camera.
fn instrument(slope: f32, offset: f32, floor: Value, angle: f32) -> Value {
    let mut sky = astrolabe(0., offset, floor, 0.);
    for (i, ring) in sky["rings"].as_array_mut().unwrap()[2..]
        .iter_mut()
        .enumerate()
    {
        let n = i as i32;
        ring["fold_deg"] = json!([12 * n, 45 - 44 * n, 68, 65 * n - 65]);
    }
    let seats = sky["children"].as_array_mut().unwrap();
    let floor = &mut seats[0];
    floor["offset"] = json!([0, 0, 0]);
    floor["unfold"] = json!([
        [0, -0.12, -0.42],
        [0, -0.4, -0.26],
        [0, -0.65, 0],
        [0, -0.55, 0.18]
    ]);
    floor["fold_delta_deg"] = json!([10, 43, angle, 58]);
    floor["speed"] = 0.18.into();
    floor["face"] = json!({"open":{"gap_deg":32}});
    let high = &mut seats[1];
    high["scale"] = 0.34.into();
    high["shift"] = json!([[-offset, -0.26], [0.14, -0.32], [0, 0], [-offset, 0.1]]);
    high["unfold"] = json!([[0, 0, 0.46], [0, 0, 0.22], [0, 0, 0], [0, 0, -0.22]]);
    high["fold_delta_deg"] = json!([-12, -36, slope, -51]);
    high["speed"] = (-0.43).into();
    let crown = &mut seats[2];
    crown["speed"] = 0.56.into();
    crown["scale"] = 0.24.into();
    crown["fold_delta_deg"] = json!([-65, -53, -40, -35]);
    sky["formations"]["apex"]["rings"][0]["motif"]["drawing"]["paths"] =
        json!([radial(Vec2::ZERO, FRAC_PI_2, 8, [0.95, 0.33], 3.)]);
    sky
}

fn tiers() -> Value {
    let mut row = tangent_row(&[0.28, 0.32, 0.32], Vec2::new(-1., -0.25).normalize());
    // Unstack along the common normal and counter-tilt to expose each dial.
    for (i, dial) in row["children"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        let rise = (i as f32 - 1.) * 0.12;
        dial["fold_delta_deg"] = json!([0, -15, -30, -22]);
        dial["unfold"] = json!([[0, 0, 0], [0, 0, -rise], [0, 0, rise], [0, 0, 0]]);
        dial["speed"] = (-0.25 - rise).into();
    }
    let mut tiers = instrument(49., -0.42, row, 69.);
    tiers["children"][0]["speed"] = (-0.11).into();
    tiers["children"][0]["scale"] = 0.86.into();
    tiers["children"][1]["axis_deg"] = (-46).into();
    tiers
}

fn swarm() -> Value {
    let mut swarm = dial(8);
    swarm["rings"][0]["radius"] = json!([0.76, 0.88, 0.82, 0.83]);
    swarm["rings"][0]["fold_deg"] = json!([0, -24, 18, 38]);
    swarm["rings"][0]["speed"] = 0.13.into();
    chain(
        &mut swarm,
        [
            (0.29, Some(dial(5))),
            (0.21, Some(dial(7))),
            (0.13, None),
            (0.08, None),
        ],
        spiral(Vec2::ZERO, 158., -142., [0.87, 0.66]),
        None,
    );
    for (i, seat) in swarm["children"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        let side = if i % 2 == 0 { 1. } else { -1. };
        seat["orbit_speed"] = (0.24 * side).into();
        seat["speed"] = (-0.62 * side).into();
        seat["axis_deg"] = (i * 45).into();
        seat["fold_delta_deg"] = json!([0, 28. * side, -48. * side, 35. * side]);
        seat["unfold"] = json!([
            [0, 0, 0],
            [0, 0, 0.24 * side],
            [0, 0, 0.46 * side],
            [0, 0, -0.33 * side]
        ]);
    }
    swarm
}

/// Expanded as ordinary four-phase scores, independent of the seed sampler.
pub fn motions() -> Result<Vec<(&'static str, Value)>> {
    let mut vault = load(include_bytes!("../../../rig/routes/vault.json"))?;
    for seat in &mut vault["children"].as_array_mut().unwrap()[3..] {
        seat["unfold"] = json!([[0, 0, 0], [0, 0, 0.08], [0, 0, 0.14], [0, 0, 0.21]]);
    }
    let mut fork = load(include_bytes!("../../../rig/routes/fork.json"))?;
    fork["rings"][0]["fold_deg"] = json!([0, 32, -38, 54]);
    let mut fold = load(include_bytes!("../../../rig/drawings/fold.json"))?;
    fold["rings"][0]["fold_deg"] = json!([0, -38, 51, 26]);
    fold["rings"][0]["axis_deg"] = (-32).into();
    fold["rings"][0]["speed"] = (-0.09).into();
    Ok(vec![
        ("g10", instrument(62., 0.55, dial(12), 74.)),
        ("dic-20", tiers()),
        ("swarm", swarm()),
        ("g7", vault),
        ("fork", fork),
        ("g8", fold),
    ])
}

/// Editable control scores followed by the held-out compositions.
pub fn wireframes() -> Result<Vec<(&'static str, Value)>> {
    let bough = load(include_bytes!("../../../rig/routes/bough.json"))?;
    let mut vault = load(include_bytes!("../../../rig/routes/vault.json"))?;
    let mut dense = load(include_bytes!("../../../rig/routes/junction.json"))?;
    let tide = load(include_bytes!("../../../rig/drawings/tide.json"))?;
    let corners = load(include_bytes!("../../../rig/drawings/corners.json"))?;
    let fold = load(include_bytes!("../../../rig/drawings/fold.json"))?;
    let hinge = load(include_bytes!("../../../rig/routes/hinge.json"))?;
    let drift = load(include_bytes!("../../../rig/routes/drift.json"))?;
    let crossing = load(include_bytes!("../../../rig/routes/crossing.json"))?;
    // Hold the two front plates still for the rear-beam occlusion control.
    for seat in vault["children"].as_array_mut().unwrap() {
        seat.as_object_mut().unwrap().remove("shift");
    }
    dense["formations"]["orrery"] = vault.clone();
    let core = dense["children"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["id"] == "core")
        .unwrap();
    core["instance"] = json!({"formation":"tide"});
    dense["formations"]["tide"] = tide.clone();
    let mut nested = tide.clone();
    nested["children"] = json!([]);
    mount(
        &mut nested,
        "inner",
        Vec2::new(0.265, 0.08),
        0.44,
        0.06,
        Some(hinge.clone()),
    );
    let hub = Vec2::new(0.19, -0.15);
    let mut curl = score(vec![offset_circle(hub, 0.53)], vec![]);
    chain(
        &mut curl,
        [
            (0.28, Some(knot(4, 0.9, 0.31, 0.93, 0))),
            (0.26, Some(dial(6))),
            (0.19, Some(dial(10))),
            (0.08, None),
        ],
        spiral(hub, 215., -192., [0.98, 0.66]),
        None,
    );
    mount(&mut curl, "hub", hub, 0.49, 0.15, Some(tide.clone()));
    let mut chord = score(vec![circle(0.78), circle(0.68)], vec![]);
    chain(
        &mut chord,
        [
            (0.17, None),
            (0.08, None),
            (0.22, Some(dial(7))),
            (0.1, None),
        ],
        |t| Vec2::new(-1., 0.38).lerp(Vec2::new(0.84, -0.87), t),
        Some(0.035),
    );
    let mut studies = vec![
        ("wf09-bough", bough),
        ("g5-knot", knot(4, 0.9, 0.31, 0.93, 0)),
        ("wf04-vault", vault.clone()),
        ("e-nest", dense),
        ("wf12-sky", astrolabe(62., 0.47, dial(12), 74.)),
        ("wf01-dial", dial(12)),
        ("wf02-corners", corners),
        ("wf03-nested", nested),
        ("wf05-hinge", hinge),
        ("wf06-crossing", crossing),
        ("wf07-chord", chord),
        ("wf08-fold", fold),
        ("wf10-drift", drift),
        ("wf11-curl", curl),
    ];
    studies.extend(transfers(&vault, &tide));
    studies.extend(contours());
    Ok(studies)
}

// Keep the rim and two seats fixed while changing only the interior.
fn contours() -> Vec<(&'static str, Value)> {
    let frame = |paths| {
        let mut base = score(vec![circle(0.96), circle(1.)], paths);
        for (id, x) in [("west", -0.98), ("east", 0.98)] {
            mount(&mut base, id, Vec2::new(x, 0.), 0.065, 0.04, None);
        }
        base
    };
    let mut studies = Vec::new();
    for (name, shape) in [
        ("local-polygon", json!({"polygon":{"sides":7}})),
        ("local-step2", json!({"polygon":{"sides":7,"step":2}})),
        ("local-step3", json!({"polygon":{"sides":7,"step":3}})),
        ("local-star", json!({"star":{"tips":9,"inner":0.48}})),
        ("local-rose5", json!({"rose":{"frequency":5}})),
        ("local-rose8", json!({"rose":{"frequency":4}})),
        ("local-cusp", json!({"hypotrochoid":{"lobes":6,"reach":1}})),
        (
            "local-loop",
            json!({"hypotrochoid":{"lobes":6,"reach":2.8}}),
        ),
        ("local-loose", json!({"spiral":{"turns":2.5,"inner":0.08}})),
        ("local-tight", json!({"spiral":{"turns":6.5,"inner":0.36}})),
        ("local-petals", json!({"petals":{"lobes":6,"inner":0.35}})),
        ("local-buds", json!({"petals":{"lobes":10,"inner":0.72}})),
        (
            "local-narrow",
            json!({"arches":{"lobes":7,"inner":0.38,"shoulder":0.1}}),
        ),
        (
            "local-wide",
            json!({"arches":{"lobes":7,"inner":0.38,"shoulder":0.95}}),
        ),
    ] {
        studies.push((name, frame(vec![path(shape, 0.86, 90., 3.)])));
    }
    let layers = vec![polygon(3, 0.86, 90.), polygon(3, 0.86, -90.)];
    studies.push(("local-pair", frame(layers.clone())));
    let mut crossed = layers;
    crossed[1] = woven(crossed[1].take(), 0);
    studies.push(("local-woven", frame(crossed)));

    let mut pair = frame(vec![]);
    let mut flower = path(json!({"rose":{"frequency":5}}), 0.86, 90., 2.);
    flower["angle_deg"] = json!([90, 144, 180, 216]);
    let local = score(vec![], vec![flower]);
    let mut carrier = score(vec![circle(0.92)], vec![]);
    mount(
        &mut carrier,
        "bud",
        Vec2::ZERO,
        0.83,
        0.04,
        Some(local.clone()),
    );
    mount(
        &mut pair,
        "left",
        Vec2::new(-0.46, 0.),
        0.36,
        0.06,
        Some(local),
    )["shift"] = json!([[0, 0], [0, 0.26], [0, -0.2], [0, 0]]);
    mount(
        &mut pair,
        "right",
        Vec2::new(0.46, 0.),
        0.43,
        0.06,
        Some(carrier),
    );
    studies.push(("local-nested", pair.clone()));
    pair["formations"]["right"]["formations"]["bud"]["rings"][0]["motif"]["drawing"]["paths"][0]
        ["shape"]["rose"]["frequency"] = 4.into();
    studies.push(("local-edited", pair));
    studies
}

// Run the same operators with different neighbours, spacing and occupancy.
// The sample key is only an export label.
fn transfers(vault: &Value, tide: &Value) -> Vec<(&'static str, Value)> {
    let motifs = &vault["formations"];
    let mut split = score(
        vec![circle(1.), circle(0.94)],
        vec![
            polygon(3, 0.42, 90.),
            polygon(3, 0.42, -90.),
            line(&[Vec2::new(-0.96, -0.28), Vec2::new(0.28, 0.96)], 2.5),
        ],
    );
    chain(
        &mut split,
        [(0.32, Some(tide.clone())), (0.24, Some(dial(8)))],
        |t| Vec2::new(-0.42, 0.42).lerp(Vec2::new(0.48, -0.48), t),
        None,
    );

    let diagonal = Vec2::new(-1., 1.).normalize();
    let mut poles = score(vec![circle(0.82), circle(0.75), circle(0.47)], vec![]);
    chain(
        &mut poles,
        [
            (0.24, Some(motifs["iris"].clone())),
            (0.35, Some(motifs["rose"].clone())),
        ],
        |t| diagonal * (0.58 - 1.4 * t),
        Some(0.04),
    );

    let clock = tangent_row(&[0.16, 0.23, 0.31, 0.21], diagonal.perp());
    let mut rings = vec![circle(0.94), circle(0.81)];
    rings.extend((0..3).map(|i| {
        offset_circle(
            Vec2::from_angle(FRAC_PI_2 + TAU * i as f32 / 3.) * 0.21,
            0.38,
        )
    }));
    let mut venn = score(rings, vec![]);
    chain(
        &mut venn,
        [(0.105, None), (0.043, None), (0.076, None)],
        |t| Vec2::from_angle(0.2 + 3.9 * t) * 0.69,
        None,
    );

    let void = Vec2::new(0.27, -0.23);
    let mut open = score(vec![offset_circle(void, 0.55)], vec![]);
    chain(
        &mut open,
        [
            (0.21, Some(dial(6))),
            (0.14, None),
            (0.26, Some(motifs["rose"].clone())),
            (0.12, None),
            (0.22, Some(tide.clone())),
            (0.13, None),
        ],
        spiral(Vec2::new(0.19, -0.15), 226., -170., [0.98, 0.70]),
        Some(0.028),
    );
    mount(&mut open, "void", void, 0.51, 0.18, None);
    mount(&mut open, "rim", Vec2::ZERO, 1.06, -0.02, None)["face"] = json!({"open":{"gap_deg":72}});

    let mut cloud = score(vec![circle(0.14), circle(0.22)], vec![]);
    chain(
        &mut cloud,
        [
            (0.48, Some(motifs["iris"].clone())),
            (0.36, Some(motifs["lune"].clone())),
            (0.54, Some(motifs["rose"].clone())),
            (0.41, Some(dial(8))),
        ],
        spiral(Vec2::ZERO, 165., -267., [0.63, 0.39]),
        None,
    );

    let trefoil = knot(3, 0.87, 0.33, 0.65, 12);
    let tiered = astrolabe(49., -0.34, clock.clone(), 59.);
    vec![
        ("s1-01", split),
        ("s1-07", poles),
        ("s1-08", clock),
        ("s1-13", venn),
        ("s1-18", open),
        ("dic-02", scallop(5, motifs["rose"].clone())),
        ("dic-08", cloud),
        ("dic-19", trefoil),
        ("dic-20", tiered),
    ]
}

/// Dress a generated drawing tree before export. Keep the seat count and
/// region polarity. Empty plates may accept a seal, occupied ones never do.
pub fn dress(score: &mut Value, style: rig::Style) -> Result<()> {
    use serde::Deserialize;
    rig::Formation::deserialize(&*score)?;
    let _ = dress_from(score, style, 0, true);
    Ok(())
}

// Continue the same seal sequence when fitting additional seats.
pub(super) fn dress_from(
    score: &mut Value,
    style: rig::Style,
    start: u8,
    fill_plates: bool,
) -> impl Iterator<Item = &'static str> + use<> {
    use crate::mesh::SEALS;
    let mut seals = SEALS.into_iter().cycle().skip(
        usize::from(start) % SEALS.len()
            + match style {
                rig::Style::Frost => 0,
                rig::Style::Amber => SEALS.len() / 2,
            },
    );
    fn apply(
        score: &mut Value,
        style: rig::Style,
        seals: &mut impl Iterator<Item = &'static str>,
        fill_plates: bool,
    ) {
        score["style"] = json!(style);
        for ring in score["rings"].as_array_mut().unwrap() {
            let Some(d) = ring.pointer_mut("/motif/drawing") else {
                continue;
            };
            d["wireframe"] = false.into();
            if let Some(regions) = d.get_mut("regions").and_then(Value::as_array_mut) {
                for region in regions {
                    if let Some(keys) = region.get_mut("seals").and_then(Value::as_array_mut) {
                        for key in keys {
                            *key = json!(seals.next().unwrap());
                        }
                    }
                }
            }
        }
        if fill_plates
            && let Some(children) = score.get_mut("children").and_then(Value::as_array_mut)
        {
            for seat in children {
                if seat["face"] == "plate"
                    && seat["instance"].is_null()
                    && seat["etch"].is_null()
                    // An explicit null reserves a blank plate.
                    && seat.get("seal") != Some(&Value::Null)
                    && seat["scale"].as_f64().unwrap() >= 0.06
                {
                    seat["seal"] = json!(seals.next().unwrap());
                }
            }
        }
        if let Some(locals) = score.get_mut("formations").and_then(Value::as_object_mut) {
            for local in locals.values_mut() {
                apply(local, style, seals, fill_plates);
            }
        }
    }
    apply(score, style, &mut seals, fill_plates);
    seals
}

/// Matching large and nested examples for the same style pass.
pub fn studies() -> Result<Vec<(&'static str, Value)>> {
    let framed = |shape| {
        let mut s = score(vec![circle(1.)], vec![path(shape, 0.94, 90., 3.)]);
        s["rings"][0]["motif"]["drawing"]["border"] = true.into();
        s
    };
    let star = |tips| framed(json!({"star":{"tips":tips,"inner":0.44}}));
    let rose = |frequency| framed(json!({"rose":{"frequency":frequency}}));
    let knot = load(include_bytes!("../../../rig/drawings/braid.json"))?;
    let gears = load(include_bytes!("../../../rig/drawings/clockwork.json"))?;
    let window = load(include_bytes!("../../../rig/drawings/window.json"))?;
    let mut small_knot = knot.clone();
    small_knot["rings"][0]["motif"]["drawing"]["paths"][0]["shape"]["knot"]["lobes"] = 3.into();
    let mut small_gears = gears.clone();
    let train = &mut small_gears["rings"][0]["motif"]["drawing"]["paths"];
    train[0]["shape"]["gears"]["follower"] = 22.into();
    train[2]["shape"]["ticks"]["count"] = 60.into();
    let mut cluster = score(vec![circle(0.57), circle(0.54)], vec![]);
    chain(
        &mut cluster,
        [
            (0.45, Some(star(11))),
            (0.32, Some(rose(4))),
            (0.39, Some(small_knot)),
            (0.47, Some(small_gears)),
        ],
        |t| Vec2::new((t - 0.5) * 2.32, 0.37 * (t * 3. * PI).cos()),
        Some(0.044),
    );
    mount(
        &mut cluster,
        "lower",
        Vec2::new(-1.09, -0.62),
        0.21,
        -0.26,
        None,
    );
    cluster["links"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":"node0","to":"lower","power":"always","bend":0.26}));
    Ok(vec![
        ("star", star(7)),
        ("rose", rose(5)),
        ("knot", knot),
        ("gears", gears),
        ("window", window),
        ("cluster", cluster),
        (
            "vault",
            load(include_bytes!("../../../rig/routes/vault.json"))?,
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use rig::{Formation, Phase, Rig};

    #[test]
    fn the_open_chain_leaves_the_lower_right_disc_clear() {
        let (_, score) = wireframes()
            .unwrap()
            .into_iter()
            .find(|(key, _)| *key == "s1-18")
            .unwrap();
        let formation = Formation::parse(&serde_json::to_vec(&score).unwrap()).unwrap();
        let pose = Rig::with_formation(Phase::Gibbous, formation).pose(0.);
        let index = pose
            .formation
            .children()
            .iter()
            .position(|s| s.id == "void")
            .unwrap();
        let void = pose.satellites[index];
        assert_eq!(pose.routes().len(), 5);
        let center = void.center.truncate();
        assert!(center.x > 0. && center.y < 0. && void.radius >= 0.5);
        for (link, _) in pose.routes() {
            assert_eq!(link.start.center.z, link.end.center.z);
            let a = link.start.center.truncate();
            let b = link.end.center.truncate();
            let t = ((center - a).dot(b - a) / (b - a).length_squared()).clamp(0., 1.);
            assert!(a.lerp(b, t).distance(center) > void.radius);
            for node in [link.start, link.end] {
                assert!(node.center.truncate().distance(center) > void.radius + node.radius);
            }
        }
    }
}
