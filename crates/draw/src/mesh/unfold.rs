//! Native study. A sheet can borrow the carriers of a spatial score only
//! when every non-root layer has its own seat. Neither file is rewritten.
use super::{Batch, Corner, Vertex, fade_in, partition};
use crate::{
    Camera, Formation, POSTER_SIZE, Planar, Pose, Spatial, Stage,
    generate::{planar::Layer, quality},
};
use anyhow::{Context, Result, bail, ensure};
use bevy::math::{Quat, Vec2, Vec3, Vec4};
use rig::{Disc, Track};
use std::{collections::BTreeSet, ops::Range};

struct Patch {
    address: String,
    seat: Option<usize>,
    triangles: Range<usize>,
    center: Vec2,
    radius: f32,
    flat: Disc,
    gathered: Disc,
}

/// Reversible correspondence experiment for the native unfold example.
pub struct Unfold {
    ink: Vec<Vertex>,
    patches: Vec<Patch>,
    raised: Pose,
    space: Pose,
    yaw: [f32; 2],
    start: Track,
    goal: Vec4,
    elapsed: f64,
}

const SECONDS: f64 = 2.;
const SIZE: Vec2 = Vec2::new(POSTER_SIZE[0] as f32, POSTER_SIZE[1] as f32);

// Compare azimuths in the base ring's own plane, before folds or projection.
// An open fan can send two otherwise valid seats to the same sector.
fn sector(layers: &[Layer], offset: [f32; 3], pin: Option<&str>) -> Option<usize> {
    let [x, y, _] = offset;
    let axis = Vec2::new(x, y).try_normalize();
    let mut best = f32::NEG_INFINITY;
    let mut chosen = None;
    for (j, layer) in layers.iter().enumerate() {
        let dir = Vec2::from(layer.center).try_normalize();
        if dir.is_some() != axis.is_some() || pin.is_some_and(|id| id != layer.address) {
            continue;
        }
        let score = axis.zip(dir).map_or(1., |(a, b)| a.dot(b));
        if (score - best).abs() < 1e-5 {
            chosen = None;
        } else if score > best {
            best = score;
            chosen = Some(j);
        }
    }
    chosen
}

fn correspondence(
    print: &Planar,
    space: &Formation,
    order: Option<&[String]>,
) -> Result<Vec<usize>> {
    let (root, layers) = print.layers().split_first().unwrap();
    let seats = space.children();
    ensure!(
        print.size() == POSTER_SIZE
            && root.address.is_empty()
            && root.center == [0.; 2]
            && print.form_target().is_none()
            && !print.is_animating(),
        "expected a centered static poster print"
    );
    ensure!(
        space.chains().next().is_none()
            && !seats.is_empty()
            && seats.iter().all(|s| space.ring_index(&s.parent) == Some(0)),
        "expected direct spatial seats"
    );
    ensure!(
        layers.len() == seats.len(),
        "{} regions for {} seats",
        layers.len(),
        seats.len()
    );
    let mut names = BTreeSet::new();
    for layer in layers {
        ensure!(
            !layer.address.is_empty() && !layer.address.contains('/'),
            "nested or unnamed region"
        );
        ensure!(names.insert(&layer.address), "duplicate /{}", layer.address);
    }
    if let Some(ids) = order {
        ensure!(
            ids.len() == seats.len(),
            "one layer address per seat required"
        );
    }
    let mut slots = vec![None; layers.len()];
    for (i, child) in seats.iter().enumerate() {
        let j = sector(layers, child.offset, order.map(|ids| ids[i].as_str()))
            .with_context(|| format!("no unique layer for {}", child.id))?;
        ensure!(
            slots[j].replace(i).is_none(),
            "ambiguous /{} at {}",
            layers[j].address,
            child.id
        );
    }
    Ok(slots.into_iter().map(Option::unwrap).collect())
}

impl Unfold {
    pub(crate) fn bind(
        batch: &mut Batch,
        mut print: Planar,
        space: &Formation,
        view: Spatial,
        order: Option<&[String]>,
    ) -> Result<Self> {
        let slots = correspondence(&print, space, order)?;
        let mut scene = view.scene(space)?;
        let space = scene.pose().clone();
        // Pull screen pixels onto z=0 using the same lens as the space renderer.
        let mut front = space.clone();
        front.tilt = 0.;
        front.yaw = 0.;
        let camera = Camera::new(&front, POSTER_SIZE);
        let origin = camera.clip(Vec3::ZERO).truncate().truncate() * SIZE * 0.5;
        let scale = camera.pixel_radius(SIZE);
        let discs = |p: &Planar| {
            p.placements()
                .zip(p.layers())
                .map(|((_, center, angle), layer)| Disc {
                    center: ((Vec2::from(center) - origin) / scale).extend(0.),
                    radius: layer.radius / scale,
                    rotation: Quat::from_rotation_z(angle),
                    spin: 0.,
                    opacity: 1.,
                })
                .collect::<Vec<_>>()
        };

        // Freeze the original masks, round strokes and decorations together,
        // retaining a range per layer in the shared print tessellation.
        let mut ends = Vec::new();
        batch.print_layers(&print, false, |n| ends.push(n));
        let flat = discs(&print);
        // The two fitted 'rise' poses supply the interior Bézier controls.
        print.set_cast()?;
        scene.set_cast()?;
        for stage in [&mut print as &mut dyn Stage, &mut scene] {
            stage.select_form("rise")?;
            stage.advance(SECONDS);
        }
        let gathered = discs(&print);
        let mut start = 0;
        let patches = print
            .layers()
            .iter()
            .enumerate()
            .map(|(i, layer)| {
                let triangles = start..ends[i];
                start = ends[i];
                Patch {
                    address: layer.address.clone(),
                    seat: i.checked_sub(1).map(|j| slots[j]),
                    triangles,
                    center: layer.center.into(),
                    radius: layer.radius,
                    flat: flat[i],
                    gathered: gathered[i],
                }
            })
            .collect();
        Ok(Self {
            ink: std::mem::take(&mut batch.vertices),
            patches,
            raised: scene.pose().clone(),
            space,
            yaw: view.yaw_deg.map(f32::to_radians),
            start: Track::at(Vec4::ZERO),
            goal: Vec4::ZERO,
            elapsed: SECONDS,
        })
    }

    pub fn mapping(&self) -> impl Iterator<Item = (&str, usize)> {
        self.patches
            .iter()
            .filter_map(|p| Some((p.address.as_str(), p.seat?)))
    }

    fn track(&self) -> Track {
        if self.elapsed >= SECONDS {
            Track::at(self.goal)
        } else {
            self.start.towards(self.goal, self.elapsed, SECONDS)
        }
    }

    pub fn progress(&self) -> f32 {
        self.track().position.x
    }

    pub fn pose(&self) -> Pose {
        self.sample(self.track().position)
    }

    fn sample(&self, state: Vec4) -> Pose {
        let t = state.x;
        let mut pose = self.space.clone();
        pose.yaw = state.y;
        if t == 1. {
            return pose;
        }
        let u = 1. - t;
        pose.tilt *= t;
        // Unfold the guide and its orthogonal meridian as a single frame.
        let root = self.patches[0].flat;
        let base = pose.rings[0];
        let turn = base.rotation.slerp(Quat::IDENTITY, u) * base.rotation.inverse();
        let scale = t + u * root.radius / base.radius;
        for ring in &mut pose.rings {
            ring.center =
                base.center.lerp(root.center, u) + turn * (ring.center - base.center) * scale;
            ring.rotation = turn * ring.rotation;
            ring.radius *= scale;
        }
        for patch in &self.patches {
            let Some(i) = patch.seat else { continue };
            let a = patch.flat;
            let b = patch.gathered;
            let c = self.raised.satellites[i];
            let d = &mut pose.satellites[i];
            d.center = a.center * u.powi(3)
                + b.center * (3. * u * u * t)
                + c.center * (3. * u * t * t)
                + d.center * t.powi(3);
            d.radius = u * a.radius + t * d.radius;
            d.rotation = a
                .rotation
                .slerp(b.rotation, t)
                .slerp(c.rotation.slerp(d.rotation, t), t);
            d.spin *= t;
        }
        pose
    }
}

impl Stage for Unfold {
    fn advance(&mut self, delta: f64) {
        self.elapsed = (self.elapsed + delta).min(SECONDS);
    }

    fn select_form(&mut self, name: &str) -> Result<()> {
        let goal = match name {
            "print" => Vec4::ZERO,
            "space" => Vec4::new(1., self.yaw[0], 0., 0.),
            "side" => Vec4::new(1., self.yaw[1], 0., 0.),
            _ => bail!("unknown destination {name}"),
        };
        if goal == self.goal {
            return Ok(());
        }
        let start = self.track();
        if let Some(v) = start.turning_point(goal, SECONDS, 0) {
            ensure!(
                (0.0..=1.0).contains(&v.x),
                "redirect would pass the endpoint"
            );
        }
        if let Some(v) = start.turning_point(goal, SECONDS, 1) {
            let [a, b] = self.yaw;
            ensure!(
                (a.min(b).min(0.)..=a.max(b).max(0.)).contains(&v.y),
                "redirect would pass the viewing interval"
            );
        }
        for step in 1..=48 {
            let v = start
                .towards(goal, SECONDS * step as f64 / 48., SECONDS)
                .position;
            quality::check(&self.sample(v))
                .map_err(anyhow::Error::msg)
                .with_context(|| format!("to {name} at {step}/48"))?;
        }
        self.start = start;
        self.goal = goal;
        self.elapsed = 0.;
        Ok(())
    }
}

impl Batch {
    pub(crate) fn unfold(&mut self, study: &Unfold) -> &[Vertex] {
        let t = study.progress();
        if t == 0. {
            self.vertices.clone_from(&study.ink);
            return &self.vertices;
        }
        let pose = study.pose();
        if t == 1. {
            return self.build(&pose, POSTER_SIZE);
        }
        let views = self.views(&pose, POSTER_SIZE);
        let camera = views[0].camera;
        // Bridges follow the moving sockets. Sub-arrays appear inside the
        // new seats as the original engravings retract into their centres.
        for mut view in views {
            let start = if view.parent.is_some() { 0.48 } else { 0.15 };
            view.visibility = view.visibility.scaled(fade_in(t, start, 0.9));
            self.paint(view, POSTER_SIZE);
        }
        for patch in &study.patches {
            let disc = patch.seat.map_or(pose.rings[0], |i| pose.satellites[i]);
            let mount = camera.mounted(disc);
            let shrink = 1. - fade_in(t, if patch.seat.is_some() { 0.55 } else { 0.28 }, 1.);
            for tri in study.ink[patch.triangles.clone()].as_chunks::<3>().0 {
                let face = tri.map(|v| {
                    let px = Vec2::new(v.clip[0], v.clip[1]) * SIZE * 0.5;
                    let local = (px - patch.center) * (shrink / patch.radius);
                    let clip = mount.clip(local.extend(0.));
                    Corner {
                        anchor: clip,
                        clip,
                        uv: v.uv.into(),
                        local: v.local.into(),
                    }
                });
                let v = tri[0];
                partition(
                    &face,
                    &mut self.planes,
                    &mut self.layers,
                    v.ink,
                    v.params,
                    v.visibility * fade_in(shrink, 0., 0.42),
                );
            }
        }
        self.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Source, mesh::fixture_batch};

    const FRONT: Spatial = Spatial {
        yaw_deg: [0., 0.],
        spine: None,
    };

    fn pair(seed: u64, index: usize) -> Result<(Planar, Formation)> {
        let print = Planar::select(seed, POSTER_SIZE, Some(index), None)?.winner;
        let spatial = Source::Spatial(FRONT)
            .select(seed, Some(index), None)?
            .winner;
        Ok((print, Formation::parse(&spatial.config)?))
    }

    #[test]
    fn regions_follow_the_same_carriers_through_a_redirect_and_return() -> Result<()> {
        let (print, space) = pair(2078010, 2)?;
        let mut batch = fixture_batch();
        let original = bytemuck::cast_slice::<_, u8>(batch.planar(&print, false)).to_owned();
        let view = Spatial {
            yaw_deg: [0., 1.],
            ..FRONT
        };
        let mut study = Unfold::bind(&mut batch, print, &space, view, None)?;
        assert_eq!(
            study.mapping().collect::<Vec<_>>(),
            [
                ("0", 7),
                ("1", 1),
                ("2", 2),
                ("3", 3),
                ("4", 4),
                ("5", 5),
                ("6", 6),
                ("eye", 0)
            ]
        );
        let start = study.pose();
        let camera = Camera::new(&start, POSTER_SIZE);
        for patch in &study.patches[1..] {
            let d = start.satellites[patch.seat.unwrap()];
            let px = camera.clip(d.center).truncate().truncate() * SIZE * 0.5;
            assert!(px.distance(patch.center) < 0.001);
            assert!((camera.mounted(d).pixel_radius(SIZE) - patch.radius).abs() < 0.001);
        }
        study.select_form("space")?;
        let dt = 0.001;
        study.advance(1. - dt);
        let before = study.pose();
        study.advance(dt);
        let mid = study.pose();
        assert!(mid.satellites[3].center.z > 0. && mid.satellites[6].center.z < 0.);
        assert_ne!(
            bytemuck::cast_slice::<_, u8>(batch.unfold(&study)),
            original
        );
        for (link, route) in mid.routes() {
            let rig::Route::Beam { rim, .. } = route else {
                panic!("expected socket beam")
            };
            let [a, b] = camera.beam_span(link.start, link.end, rim).unwrap();
            for (p, d) in [(a, link.start), (b, link.end)] {
                assert!((p.distance(d.center) - d.radius).abs() < 1e-5);
            }
        }
        study.select_form("print")?;
        assert_eq!(study.pose(), mid);
        study.advance(dt);
        let after = study.pose();
        for (i, d) in mid.satellites.iter().enumerate() {
            let incoming = d.center - before.satellites[i].center;
            let outgoing = after.satellites[i].center - d.center;
            assert!(incoming.distance(outgoing) < 0.005 * dt as f32);
        }
        study.advance(SECONDS);
        assert_eq!(start, study.pose());
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(batch.unfold(&study)),
            original
        );
        study.select_form("space")?;
        study.advance(1.8);
        // Retargeting the view this late would carry the lift beyond 1.
        assert!(study.select_form("side").is_err());
        study.advance(0.2);
        assert_eq!(study.pose(), space.initial_pose());
        Ok(())
    }

    #[test]
    fn ambiguous_helix_needs_a_unique_order_and_clear_socket_paths() -> Result<()> {
        let (print, space) = pair(2092402, 3)?;
        assert!(
            correspondence(&print, &space, None)
                .unwrap_err()
                .to_string()
                .contains("ambiguous")
        );
        let mut order = ["eye", "0", "1", "2", "3", "4", "5", "6"].map(str::to_owned);
        assert_eq!(
            correspondence(&print, &space, Some(&order))?,
            [1, 2, 3, 4, 5, 6, 7, 0]
        );
        order[1..].rotate_left(1);
        let mut study = Unfold::bind(&mut fixture_batch(), print, &space, FRONT, Some(&order))?;
        let err = study.select_form("space").unwrap_err();
        assert_eq!(err.root_cause().to_string(), "reversed socket beam");
        study.advance(SECONDS);
        assert_eq!(study.progress(), 0.);
        Ok(())
    }
}
