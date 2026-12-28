mod composition;
pub use composition::{dress, motions, studies, wireframes};

use crate::mesh::{CROWN, LACE, SEALS, TILES};
use anyhow::Result;
use serde_json::{Value, json};
use std::f64::consts::{FRAC_PI_2, TAU};

/// Compose an editable four-phase score. Trine supplies the motion tracks.
/// Only the exported bytes are inputs to the runtime and its release ID.
pub fn generate(seed: u64) -> Result<Vec<u8>> {
    let mut score: Value = serde_json::from_slice(include_bytes!("../../rig/trine.json"))?;
    let key = blake3::hash(&seed.to_le_bytes());
    let [count, width, scale, lace, layers, turn, tip, sectors @ ..] = *key.as_bytes();
    let arms = 2 + count % 5;
    let step = TAU / f64::from(arms);
    let start = if arms == 2 {
        0.
    } else {
        FRAC_PI_2 - f64::from(turn % 2) * step * 0.5
    };
    let radius = 0.61 + 0.03 * f64::from(scale % 4);
    arrange_rings(&mut score, radius, layers, lace);
    let mut layout = Layout::default();
    let tip = CROWN[tip as usize % CROWN.len()];
    // Fixed four-byte choices per sector. Walk clockwise for outside tangents.
    let (styles, _) = sectors.as_chunks::<4>();
    for (i, &style) in (0..arms).zip(styles) {
        let angle = start - step * f64::from(i);
        layout.arm(i, angle, radius, width, tip, style);
        layout.bridge(i, arms, angle, radius, style);
    }
    score["children"] = layout.children.into();
    score["links"] = layout.links.into();
    score["bands"] = layout.bands.into();
    Ok(serde_json::to_vec_pretty(&score)?)
}

fn arrange_rings(score: &mut Value, radius: f64, layers: u8, lace: u8) {
    let rings = score["rings"].as_array_mut().unwrap();
    for (i, ring) in rings.iter_mut().take(3).enumerate() {
        ring["radius"] = [radius - i as f64 * 0.065; 4].into();
    }
    rings[2]["motif"] = json!({"slice": LACE[lace as usize % LACE.len()]});
    match layers % 3 {
        0 => {
            rings.remove(1);
        }
        1 => rings[1]["motif"] = json!("knot"),
        _ => {}
    }
}

#[derive(Default)]
struct Layout {
    children: Vec<Value>,
    links: Vec<Value>,
    bands: Vec<Value>,
}

impl Layout {
    fn arm(
        &mut self,
        i: u8,
        angle: f64,
        radius: f64,
        width: u8,
        tip: &str,
        [weight, depth, detail, seal]: [u8; 4],
    ) {
        let a = format!("arm{i}");
        let (sin, cos) = angle.sin_cos();
        // The perspective view has more room at the sides than below the moon.
        let size = 0.16 + 0.03 * f64::from(weight % 3) + 0.07 * cos.abs();
        let reach = radius + size + 0.07;
        let x = cos * (reach + 0.09 * f64::from(width % 3)).min(1.14);
        let y = sin * reach.min(if sin > 0. { 0.94 } else { 0.81 });
        let mut disc = json!({
            "id":a, "parent":"frame", "scale":size/radius,
            "offset":[x/radius, y/radius, 0.14 + 0.06 * f64::from(depth % 3)],
            "fold_deg":-12 - depth as i32 % 16,
            "tile":TILES[detail as usize % TILES.len()]
        });
        if cos.abs() > 0.75 {
            disc["finial"] = json!({"sprite":tip, "angle":angle});
        }
        self.children.push(disc);

        // Only wide seats can carry two readable seals. Keep their margins
        // free of lettering and separate their centers along the tangent.
        let twin = size > 0.225 && detail & 4 != 0;
        for j in 0..=usize::from(twin) {
            let shift = if twin { j as f64 - 0.5 } else { 0. };
            self.children.push(json!({
                "id":format!("{a}-{j}"), "parent":a,
                "offset":[-shift * sin, shift * cos, 0.09],
                "scale":if twin { 0.42 } else { 0.73 },
                "seal":SEALS[(seal as usize + j) % SEALS.len()],
                "speed":if i % 2 == 0 { 0.12 } else { -0.12 }
            }));
        }
        if !twin && self.bands.len() < 4 {
            self.bands
                .push(json!({"seat":a,"tracks":[a,a,a,a],"angle":angle,"scale":0.88}));
        }
    }

    fn link(&mut self, from: &str, to: &str, bend: f64) {
        self.links
            .push(json!({"from":from, "to":to, "power":"always", "bend":bend}));
    }

    fn bridge(
        &mut self,
        i: u8,
        arms: u8,
        angle: f64,
        radius: f64,
        [weight, depth, detail, _]: [u8; 4],
    ) {
        let step = TAU / f64::from(arms);
        let a = format!("arm{i}");
        let b = format!("arm{}", (i + 1) % arms);
        // In dense sectors the hub tangent would cross an intervening seal.
        // Reserve one clear approach to the hub even on a closed rim.
        let anchor = i + 1 == arms;
        let gap = arms < 6 && (arms < 4 || !anchor) && depth & 8 != 0;
        let rim = arms > 2 && detail & 8 != 0;
        if anchor || (!gap && (!rim || weight & 4 != 0)) {
            self.link("frame", &b, 0.08);
        }
        if gap {
            let mid = angle - step * 0.5;
            let id = format!("gap{i}");
            self.children.push(json!({
                "id":id, "parent":"frame", "scale":0.115/radius,
                "offset":[1.38 * mid.cos(), 1.23 * mid.sin(), 0.09],
                "seal":SEALS[weight as usize % SEALS.len()]
            }));
            self.link(&a, &id, 0.12);
            self.link(&id, &b, 0.12);
        } else if rim {
            self.link(&a, &b, step * 0.19);
        }
    }
}
