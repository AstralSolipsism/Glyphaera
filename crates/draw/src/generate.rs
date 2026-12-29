mod composition;
mod quality;
use composition::{
    chain, circle, dial, dress_from, knot, mount, offset_circle, path, plane, polygon, score,
};
pub use composition::{dress, motions, studies, wireframes};

use crate::{Formation, Style, geometry::spiral, mesh::SEALS};
use anyhow::Result;
use bevy::math::Vec2;
use serde::Deserialize;
use serde_json::{Value, json};

/// Game and batch callers use the same selection, independent of batch history.
pub fn generate(seed: u64) -> Result<Vec<u8>> {
    Ok(sample(seed)?.config)
}

pub struct Sample {
    pub config: Vec<u8>,
    pub wire: Formation,
    pub first_rejected: Option<Formation>,
    pub distribution: &'static str,
    pub rejected: Vec<&'static str>,
    pub skeleton: quality::Skeleton,
}

pub fn sample(seed: u64) -> Result<Sample> {
    let mut stream = blake3::Hasher::new()
        .update(&seed.to_le_bytes())
        .finalize_xof();
    let mut rejected = Vec::new();
    let mut first_rejected = None;
    for _ in 0..128 {
        let mut key = [0; 32];
        stream.fill(&mut key);
        let (distribution, mut layout) = compose(&key);
        let wire = Formation::deserialize(&layout)?;
        match quality::inspect(&wire) {
            Err(reason) => {
                first_rejected.get_or_insert(wire);
                rejected.push(reason);
            }
            Ok(skeleton) => {
                let style = if key[0] & 1 == 0 {
                    Style::Amber
                } else {
                    Style::Frost
                };
                dress_from(&mut layout, style, key[1] as usize % SEALS.len());
                return Ok(Sample {
                    config: serde_json::to_vec_pretty(&layout)?,
                    wire,
                    first_rejected,
                    distribution,
                    rejected,
                    skeleton,
                });
            }
        }
    }
    anyhow::bail!("seed {seed} exhausted candidates: {rejected:?}")
}

fn local(kind: u8, n: u8, nested: bool) -> Value {
    let mut disc = match kind {
        0 => dial(n),
        1 => knot(n, 0.96, 0.13, 0.9, 0),
        2 => score(
            vec![circle(0.98)],
            vec![path(
                json!({"knot":{"lobes":n|1,"inner":[0.38,0.55,0.44,0.32],"gap":0.04}}),
                0.87,
                0.,
                4.,
            )],
        ),
        3 => score(
            vec![circle(0.99)],
            vec![
                path(
                    json!({"gears":{"driver":18,"follower":18+n,"speed":0.65}}),
                    0.74,
                    0.,
                    1.8,
                ),
                path(
                    json!({"ticks":{"count":n*10,"major":5,"inner":0.91}}),
                    0.97,
                    0.,
                    2.,
                ),
            ],
        ),
        4 => {
            let mut rim = circle(0.98);
            rim["cut"] = offset_circle(Vec2::X * 0.32, 0.64)["outer"].take();
            rim["reverse"] = true.into();
            rim["seals"] = json!(&SEALS[..3]);
            score(vec![rim], vec![polygon(n, 0.86, 0.)])
        }
        _ => {
            let shape = match kind {
                5 => json!({"star":{"tips":n,"inner":0.47}}),
                6 => json!({"arches":{"lobes":n,"inner":0.56,"shoulder":0.85}}),
                _ => json!({"hypotrochoid":{"lobes":n,"reach":1.8}}),
            };
            score(
                vec![circle(0.96)],
                vec![path(shape, 0.91, 90., 3.), polygon(n, 0.61, 90.)],
            )
        }
    };
    let drawing = &mut disc["rings"][0]["motif"]["drawing"];
    if !matches!(kind, 3 | 4) {
        drawing["border"] = true.into();
        if nested {
            let core = score(
                vec![circle(0.95)],
                vec![polygon(n + 1, 0.73, 0.), polygon(n + 1, 0.73, 30.)],
            );
            mount(&mut disc, "core", Vec2::ZERO, 0.22, 0.06, Some(core))["speed"] = (-0.53).into();
        }
    }
    disc
}

fn subtree(primary: bool, radius: f32, [a, b, c]: [u8; 3]) -> Value {
    let n = 4 + c % 6;
    if primary && a & 1 == 1 {
        // A second, local trajectory inside the focal plate.
        let mut group = score(vec![circle(0.97), circle(0.9)], vec![]);
        chain(
            &mut group,
            [
                (0.48, Some(local(b % 8, n, true))),
                (0.29, Some(local((b % 8 + 3) % 8, n + 1, false))),
                (0.14, None),
            ],
            spiral(Vec2::ZERO, f32::from(a), 246., [0.32, 0.72]),
            (a & 4 != 0).then_some(0.03),
        );
        group
    } else {
        local(b % 8, n, primary || (radius > 0.3 && a & 1 == 1))
    }
}

fn compose(k: &[u8; 32]) -> (&'static str, Value) {
    // Two material bytes, nine layout choices, then three bytes per seat.
    // Give sparse arrangements half weight since they pass screening more often.
    let count = 3 + usize::from((k[2] % 9).div_ceil(2));
    let family = k[3] % 4;
    let axis = Vec2::from_angle((f32::from(k[4]) / 255. - 0.5) * 1.25);
    let hub = axis * (f32::from(k[5]) / 255. - 0.5) * 0.68;
    let mut base = match k[6] % 4 {
        0 => score(
            vec![],
            vec![path(
                json!({"polygon":{"sides":count,"opening":0.72}}),
                0.94,
                45.,
                2.,
            )],
        ),
        1 => {
            let mut rim = circle(1.);
            rim["cut"] = offset_circle(hub + axis * 0.32, 0.89)["outer"].take();
            rim["fill"] = 0.18.into();
            score(vec![rim], vec![])
        }
        2 => score(
            vec![offset_circle(hub, 0.81), circle(1.)],
            vec![polygon(3, 0.98, 90.)],
        ),
        _ => score(vec![offset_circle(hub, 0.5)], vec![]),
    };
    if k[7] & 1 != 0 {
        let mut halo = plane(
            json!({"regions":[circle(1.),circle(0.965)]}),
            0.,
            f32::from(k[4]),
        );
        halo["fold_deg"] = json!([26, 58, -63, 38]);
        base["rings"].as_array_mut().unwrap().push(halo);
    }
    base["rings"][0]["fold_deg"] = json!([0, 12, -18, 8]);
    let curl = spiral(
        hub,
        f32::from(k[8]),
        140. + f32::from(k[9]) * 0.65,
        [0.63, 1.07],
    );
    let main = 0.39 + f32::from(k[10] % 28) * 0.01;
    let (seats, _) = k[11..].as_chunks::<3>();
    for (i, &[a, b, c]) in seats.iter().take(count).enumerate() {
        let t = (i as f32 - 1.) / (count - 2) as f32;
        let reach = 0.62 + f32::from(b) * 0.0017;
        let side = if i % 2 == 0 { 1. } else { -1. };
        let at = if i == 0 {
            hub
        } else {
            match family {
                0 => curl(t),
                1 => {
                    // Keep the ends within reach and open up the turns beside
                    // the focal plate. Reuse the spiral's two trajectory bytes.
                    let along = 2. * t - 1.;
                    let span = 0.76 + f32::from(k[8]) / 255. * 0.31;
                    let flare = 0.18 + f32::from(k[9]) / 255. * 0.2;
                    let across = reach * (0.55 + flare * (1. - along.abs()));
                    axis * (along * span) + axis.perp() * (side * across)
                }
                2 => hub + axis.rotate(Vec2::from_angle(f32::from(a) * 0.025)) * reach,
                _ => axis * side * reach + axis.perp() * (t - 0.5) * 1.24,
            }
        };
        let radius = if i == 0 {
            main
        } else if i == count - 1 {
            0.12
        } else {
            0.16 + f32::from(c % 23) * 0.01
        };
        let child = (i != count - 1).then(|| subtree(i == 0, radius, [a, b, c]));
        let seat = mount(&mut base, &format!("node{i}"), at, radius, 0.06, child);
        let sign = if a & 2 == 0 { 1. } else { -1. };
        seat["speed"] = (sign * (0.08 + f32::from(c) * 0.001)).into();
        seat["axis_deg"] = a.into();
        seat["fold_delta_deg"] = json!([0, sign * 25., -sign * 38., sign * 15.]);
        seat["unfold"] = json!([
            [0, 0, 0],
            [0, 0, sign * 0.12],
            [0, 0, -sign * 0.18],
            [0, 0, 0]
        ]);
        if i > 0 && a % 4 != 0 {
            let from = if a & 4 == 0 { 0 } else { i - 1 };
            let mut link =
                json!({"from":format!("node{from}"),"to":format!("node{i}"),"power":"always"});
            if a & 8 != 0 {
                link["power"] = json!({"lace":[true,false,true,false]});
            }
            if a & 16 != 0 {
                link["route"] = json!({"beam":{"gauge":0.035,"rim":true}});
            } else {
                link["bend"] = 0.12.into();
            }
            base["links"].as_array_mut().unwrap().push(link);
        }
    }
    (
        ["spiral", "zigzag", "scatter", "flanks"][usize::from(family)],
        base,
    )
}
