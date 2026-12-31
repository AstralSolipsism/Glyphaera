//! Rigid regions in the ordered print. Children travel with the entire
//! parent drawing, including its negative spaces and underpasses.
use super::{CastMount, Flight, Forms, Graph, Spin, Vec2, Vec4};
use crate::{Planar, Rotation, Stage, generate::planar::Layer};
use anyhow::{Context, Result, ensure};

#[derive(Default)]
pub(crate) struct Motion {
    graph: Option<Graph>,
    spin: Option<Spin>,
}

fn parent(layers: &[Layer], i: usize) -> Option<usize> {
    let id = &layers[i].address;
    if id.is_empty() {
        return None;
    }
    let prefix = id.rsplit_once('/').map_or("", |(prefix, _)| prefix);
    layers[..i].iter().position(|l| l.address == prefix)
}

impl Stage for Planar {
    fn advance(&mut self, delta: f64) {
        self.advance(delta);
    }
    fn select_form(&mut self, name: &str) -> Result<()> {
        self.select_form(name)
    }
}

impl Planar {
    // Translation in parent pixels, revolution about its origin and local
    // rotation in degrees. Compose the flat transforms in document order.
    fn place(&self, offsets: &[Vec4], spin: Option<&Spin>, dt: f64) -> Vec<(Vec2, f32)> {
        let layers = self.layers();
        let mut poses: Vec<(Vec2, f32)> = Vec::with_capacity(layers.len());
        for (i, layer) in layers.iter().enumerate() {
            let center = Vec2::from(layer.center);
            let (origin, delta, inherited) =
                parent(layers, i).map_or((Vec2::ZERO, Vec2::ZERO, 0.), |j| {
                    let at = Vec2::from(layers[j].center);
                    (at, poses[j].0 - at, poses[j].1)
                });
            let shift = offsets.get(i).copied().unwrap_or_default();
            let orbit = inherited + shift.z.to_radians();
            let relative = center - origin;
            let travel = Vec2::from_angle(orbit).rotate(relative) - relative
                + Vec2::from_angle(inherited).rotate(shift.truncate().truncate());
            let angle = orbit + shift.w.to_radians() + spin.map_or(0., |s| s.angle(i, dt));
            poses.push((center + delta + travel, angle));
        }
        poses
    }

    fn check(&self, offsets: &[Vec4], spin: Option<&Spin>, dt: f64) -> Result<()> {
        let half = Vec2::from(self.size().map(|n| n as f32 * 0.5));
        for (layer, (center, angle)) in self.layers().iter().zip(self.place(offsets, spin, dt)) {
            // Rigid motion preserves widths, masks and weave gaps. Near a
            // sheet edge check the actual rotated ink, not the bounding circle.
            if layer.reach > (half - center.abs()).min_element() {
                layer.check(center, angle, half).with_context(|| {
                    let mut branch = Vec::new();
                    let mut id = layer.address.as_str();
                    loop {
                        branch.push(id.to_owned());
                        let Some((prefix, _)) = id.rsplit_once('/') else {
                            break;
                        };
                        id = prefix;
                    }
                    crate::generate::quality::Affected(branch)
                })?;
            }
        }
        Ok(())
    }

    fn check_path(&self, graph: &Graph, f: &Flight, spin: Option<&Spin>) -> Result<()> {
        graph.check_path(f, spin, |dt| {
            let offsets = graph.positions(f, f.elapsed + dt);
            self.check(&offsets, spin, dt)
        })
    }

    fn validate(&self, graph: Option<&Graph>, spin: Option<&Spin>) -> Result<()> {
        let endpoint = |offsets: &[Vec4]| {
            self.check(offsets, None, 0.)?;
            if let Some(s) = spin {
                let steps = s.rotation.steps();
                for i in 0..steps {
                    self.check(offsets, spin, s.rotation.period * i as f64 / steps as f64)?;
                }
            }
            Ok(())
        };
        match graph {
            Some(g) => g.validate(
                |name, offsets| endpoint(offsets).with_context(|| format!("form {name}")),
                |f| self.check_path(g, f, spin),
            ),
            None => endpoint(&[]),
        }
    }

    /// Ordered layer addresses, pixel centers and orientations in radians.
    pub fn placements(&self) -> impl Iterator<Item = (&str, [f32; 2], f32)> {
        let offsets = self
            .motion
            .graph
            .as_ref()
            .map(|g| g.positions(&g.flight, g.flight.elapsed));
        let posed = self.place(
            offsets.as_deref().unwrap_or_default(),
            self.motion.spin.as_ref(),
            0.,
        );
        self.layers()
            .iter()
            .zip(posed)
            .map(|(l, (p, a))| (l.address.as_str(), p.into(), a))
    }

    pub fn set_rotation(&mut self, rotation: Option<Rotation>) -> Result<()> {
        if let Some(r) = rotation {
            r.validate()?;
        }
        let spin = rotation.map(|r| Spin::new(r, self.layers().len()));
        self.validate(self.motion.graph.as_ref(), spin.as_ref())?;
        self.motion.spin = spin;
        Ok(())
    }

    pub fn set_forms(&mut self, asset: Forms) -> Result<()> {
        self.mount(&asset)
    }

    fn mount(&mut self, asset: &Forms) -> Result<()> {
        ensure!(
            asset.front_of.is_empty(),
            "print layers follow document order"
        );
        let layers = self.layers();
        let index = |id: &str| {
            layers
                .iter()
                .position(|l| l.address == id)
                .with_context(|| format!("unknown layer {id}"))
        };
        let graph = Graph::bind(asset, layers.len(), index, |name, form, offsets| {
            ensure!(
                form.offsets.is_empty()
                    && form.tangent_fold.is_empty()
                    && form.along_arc.is_empty()
                    && form.cell_tip.is_empty(),
                "form {name}: spatial mounts require a formation"
            );
            for (id, &shift) in &form.regions {
                offsets[index(id)?] = Vec4::from_array(shift);
            }
            Ok(())
        })?;
        self.validate(Some(&graph), self.motion.spin.as_ref())?;
        self.motion.graph = Some(graph);
        Ok(())
    }

    /// Keep the graph if the original layers cannot rotate at the current phase.
    pub fn clear_forms(&mut self) -> Result<()> {
        if let (Some(_), Some(spin)) = (&self.motion.graph, &self.motion.spin) {
            self.validate(None, Some(spin))?;
        }
        self.motion.graph = None;
        Ok(())
    }

    pub fn select_form(&mut self, name: &str) -> Result<()> {
        let g = self.motion.graph.as_ref().context("no forms mounted")?;
        let spin = self.motion.spin.as_ref();
        if let Some(f) = g.next(name, spin, |f| self.check_path(g, f, spin))? {
            self.motion.graph.as_mut().unwrap().flight = f;
        }
        Ok(())
    }

    pub fn form_target(&self) -> Option<&str> {
        Some(&self.motion.graph.as_ref()?.flight.target)
    }

    pub fn form_names(&self) -> impl Iterator<Item = &str> {
        self.motion
            .graph
            .iter()
            .flat_map(|g| g.nodes.keys().map(String::as_str))
    }

    pub fn is_animating(&self) -> bool {
        self.motion.spin.is_some() || self.motion.graph.as_ref().is_some_and(Graph::transitioning)
    }

    pub fn advance(&mut self, delta: f64) {
        if let Some(g) = &mut self.motion.graph {
            g.advance(delta);
        }
        if let Some(s) = &mut self.motion.spin {
            s.elapsed += delta;
        }
    }

    /// Draw each region in toward its parent's center, then let it pass
    /// along the rim. Small distant seats lead, large ones turn less.
    pub fn set_cast(&mut self) -> Result<Forms> {
        let mut mounts = Vec::new();
        let layers = self.layers();
        for (i, layer) in layers.iter().enumerate() {
            let Some(j) = parent(layers, i) else { continue };
            let at = Vec2::from(layer.center) - Vec2::from(layers[j].center);
            let span = at.length();
            if span == 0. {
                continue;
            }
            let beat = (span / layers[j].radius).min(1.);
            let arc = (layer.radius / span).atan().to_degrees().min(40.);
            let shift = -at * (0.22 * beat);
            let lag = 0.7 * f64::from(beat);
            mounts.push(CastMount {
                id: layer.address.clone(),
                joint: None,
                offsets: [shift.extend(0.).extend(arc), Vec4::new(0., 0., -arc, -arc)],
                arrive: [1.5 - lag, 0.8 + lag],
                halvings: 0,
            });
        }
        Forms::fit(mounts, |g| self.mount(g))
    }
}
