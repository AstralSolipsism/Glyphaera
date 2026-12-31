use bevy::math::{Mat3, Mat4, Quat, Vec2, Vec3, Vec3Swizzles, Vec4, Vec4Swizzles};
use rig::{Disc, Pose};

pub(crate) fn beam_side(start: Disc, end: Disc, gauge: f32) -> Vec3 {
    let normal = start.rotation * Vec3::Z;
    normal
        .cross(end.center - start.center)
        .try_normalize()
        .unwrap_or_else(|| normal.any_orthonormal_vector())
        * (gauge * 0.5)
}

// Rendering and both clearance passes use the same chords.
pub(crate) fn rail_steps() -> impl Iterator<Item = f32> {
    (0..=40).map(|i| i as f32 / 40.)
}

/// The same chords for rendering, screening and inscription clearance.
/// Only the renderer extends the ends by a pixel to cover seams.
pub(crate) fn arc_segments(
    a: Vec3,
    via: Vec3,
    b: Vec3,
    height: Option<f32>,
) -> impl Iterator<Item = [Vec3; 2]> {
    let u = via - a;
    let v = b - a;
    let n = u.cross(v);
    let flat = n.length_squared() <= 1e-8 * u.length_squared() * v.length_squared();
    // Circumcenter in the three moving mounts' plane. Split at the
    // middle seat so even the major arc passes through it exactly.
    let center = if flat {
        a
    } else {
        a + (v.cross(n) * u.length_squared() + n.cross(u) * v.length_squared())
            / (2. * n.length_squared())
    };
    // The renderer draws collinear mounts with two lines. Clearance still
    // needs samples along the full length of each straight segment.
    let steps = match (flat, height) {
        (false, _) => 48,
        (true, Some(_)) => 1,
        (true, None) => 40,
    };
    [(a, via, b), (via, b, a)]
        .into_iter()
        .flat_map(move |(start, end, opposite)| {
            let radius = start - center;
            let tangent = n.normalize_or_zero().cross(radius);
            // Twice the inscribed angle stays positive even when roundoff
            // would wrap a tiny signed central angle to a full turn.
            let sweep = 2. * n.length().atan2((start - opposite).dot(end - opposite));
            let mut prev = start;
            (1..=steps).map(move |i| {
                let next = if i == steps {
                    end
                } else if flat {
                    start.lerp(end, i as f32 / steps as f32)
                } else {
                    let (sin, cos) = (sweep * i as f32 / steps as f32).sin_cos();
                    start + radius * (cos - 1.) + tangent * sin
                };
                let fringe = match height {
                    Some(h) if !flat => (next - prev).normalize_or_zero() / h,
                    _ => Vec3::ZERO,
                };
                let segment = [prev - fringe, next + fringe];
                prev = next;
                segment
            })
        })
}

pub(crate) fn arc_points(a: Vec3, via: Vec3, b: Vec3) -> impl Iterator<Item = Vec3> {
    std::iter::once(a).chain(arc_segments(a, via, b, None).map(|[_, p]| p))
}

/// Follow both seats, including their folds. Both rails share the same
/// outward deflection so the interval ends control the taper.
pub(crate) fn rib(link: rig::Link, spec: rig::Rib) -> impl Fn(f32) -> [Vec3; 2] {
    let anchors = |seat: Disc, angles: [f32; 2]| {
        angles.map(|a| seat.point(Vec2::from_angle(a.to_radians()) * seat.radius))
    };
    let foot = anchors(link.start, spec.from_deg);
    let head = anchors(link.end, spec.to_deg);
    let center = foot[0].midpoint(foot[1]);
    let span = center.distance(head[0].midpoint(head[1]));
    let sag = (center - link.start.center).normalize_or_zero() * (spec.bow * span);
    move |t| [0, 1].map(|i| foot[i].lerp(head[i], t) + sag * (4. * t * (1. - t)))
}

pub const GAUGE: f32 = 0.013;

pub struct Bridge {
    a: Vec3,
    b: Vec3,
    first: Vec3,
    last: Vec3,
    radial: Vec3,
    bend: f32,
    start_fold: Vec3,
    end_fold: Vec3,
}

impl Bridge {
    pub fn new(a: Disc, b: Disc) -> Self {
        Self::arc(a, b, 0.)
    }

    /// Bend is half the sweep, from zero (straight) to π/2 (semicircle).
    pub fn arc(a: Disc, b: Disc, bend: f32) -> Self {
        debug_assert!((0.0..=std::f32::consts::FRAC_PI_2).contains(&bend));
        // Rotate the seat normals oppositely about the chord normal. Only
        // the projected radii enter the common tangent in the flat frame.
        let offset = (b.center - a.center).xy();
        let dir = offset.try_normalize().unwrap_or(Vec2::X);
        let k =
            ((a.radius - b.radius) * bend.cos() / offset.length().max(f32::EPSILON)).clamp(-1., 1.);
        let radial = dir * k + dir.perp() * (1. - k * k).sqrt();
        let left = Vec2::from_angle(bend).rotate(radial);
        let right = Vec2::from_angle(-bend).rotate(radial);
        let start = a.point(left * a.radius);
        let end = b.point(right * b.radius);
        // Hermite derivative for a circular arc of sweep 2 * bend.
        let span = start.distance(end) * 2. / (1. + bend.cos());
        Self {
            a: start,
            b: end,
            first: a.rotation * -left.perp().extend(0.) * span,
            last: b.rotation * -right.perp().extend(0.) * span,
            radial: radial.extend(0.),
            bend,
            start_fold: a.rotation.to_scaled_axis(),
            end_fold: b.rotation.to_scaled_axis(),
        }
    }

    pub fn rails(&self, t: f32) -> [Vec3; 2] {
        // Hermite endpoint derivatives are the transformed local tangents.
        // Smooth the side interpolation too, so neither offset introduces a kink.
        let u = 1. - t;
        let blend = t * t * (3. - 2. * t);
        let center = self.a.lerp(self.b, blend) + (self.first * u - self.last * t) * (t * u);
        // Interpolate authored folds from the shared flat frame. Opposite
        // radii cancel in a vector lerp, and shortest-arc selection swaps
        // branches at 180°. Rotation keeps the rail spacing constant.
        let turn = Quat::from_scaled_axis(self.start_fold.lerp(self.end_fold, blend));
        let sweep = Quat::from_rotation_z(self.bend * (1. - 2. * blend));
        let offset = turn * (sweep * self.radial) * (GAUGE * 0.5);
        [center - offset, center + offset]
    }
}

pub(crate) const COPLANAR: f32 = 1e-5;

// Zero-thickness faces. Tangencies don't occupy any length on the common line.
pub(crate) fn intersect(a: Disc, b: Disc, bores: [f32; 2], coplanar: bool) -> bool {
    let [ia, ib] = [a.radius * bores[0], b.radius * bores[1]];
    let na = a.rotation * Vec3::Z;
    let nb = b.rotation * Vec3::Z;
    let axis = na.cross(nb);
    let delta = b.center - a.center;
    let sin_sq = axis.length_squared();
    if sin_sq <= 1e-12 {
        let d = na.cross(delta).length();
        return coplanar
            && na.dot(delta).abs() <= COPLANAR
            && d < a.radius + b.radius
            && d + a.radius > ib
            && d + b.radius > ia;
    }
    let dir = axis / sin_sq.sqrt();
    // Subtract each inner chord before comparing the surviving intervals.
    let spans = |mid: f32, distance: f32, outer: f32, inner: f32| {
        let half = |r: f32| (r * r - distance * distance / sin_sq).max(0.).sqrt();
        let (x, y) = (half(outer), half(inner));
        [(mid - x, mid - y), (mid + y, mid + x)]
    };
    let left = spans(0., nb.dot(delta), a.radius, ia);
    let right = spans(delta.dot(dir), na.dot(delta), b.radius, ib);
    left.iter()
        .any(|&(lo, hi)| right.iter().any(|&(x, y)| lo.max(x) < hi.min(y)))
}

pub(crate) fn in_frame(plate: Mat3, size: [u32; 2]) -> bool {
    frame_violation(plate, size).is_none()
}

/// Outward normal and excess in the plate's local coordinates.
pub(crate) fn frame_violation(plate: Mat3, size: [u32; 2]) -> Option<(Vec2, f32)> {
    let half = Vec2::from(size.map(|v| v as f32)) * 0.5;
    // A screen half-plane pulled back onto a unit disc reaches its
    // maximum at the length of the two radial coefficients.
    for axis in 0..2 {
        for sign in [-1., 1.] {
            let edge = plate.row(axis) * sign - plate.row(2) * (1. - 2. / half[axis]);
            let length = edge.truncate().length();
            if length + edge.z >= 0. {
                return Some((edge.truncate(), length + edge.z));
            }
        }
    }
    None
}

#[derive(Clone, Copy)]
pub struct Camera {
    projection: Mat4,
}

impl Camera {
    // Pixel coordinates relative to the centre of a 2D target. No view or lens.
    pub(crate) fn pixels(size: [u32; 2]) -> Self {
        let scale = 2. / Vec2::from(size.map(|n| n as f32));
        Self {
            projection: Mat4::from_scale(scale.extend(1.)),
        }
    }

    pub fn new(pose: &Pose, [width, height]: [u32; 2]) -> Self {
        let turn = Quat::from_rotation_y(pose.yaw) * Quat::from_rotation_x(pose.tilt);
        let aspect = width as f32 / height as f32;
        // w = 1 - z/5. Keep the vertical shift constant after division by w.
        let lens = Mat4::from_cols(
            Vec4::X * (0.81 / aspect),
            Vec4::Y * 0.81,
            Vec4::new(0., 0.016, -0.25, -0.2),
            Vec4::new(0., -0.08, 0.5, 1.),
        );
        Self {
            projection: lens * Mat4::from_quat(turn),
        }
    }

    /// Compose before projection, so bridges and engravings share the mount
    /// frame and every instance still sorts in the same clip space.
    pub(crate) fn mounted(self, seat: Disc) -> Self {
        let local = Mat4::from_scale_rotation_translation(
            Vec3::splat(seat.radius),
            seat.rotation * Quat::from_rotation_z(seat.spin),
            seat.center,
        );
        Self {
            projection: self.projection * local,
        }
    }

    // Projected area of a parallel insert varies as 1/w³.
    pub(crate) fn w_gradient(self) -> Vec2 {
        self.projection.row(3).xy()
    }

    // The smallest apparent size occurs at maximum w.
    pub(crate) fn swept_mount(self, mut seat: Disc) -> Self {
        if let Some(direction) = self.w_gradient().try_normalize() {
            let xy = direction * seat.center.xy().length();
            seat.center = xy.extend(seat.center.z);
        }
        self.mounted(seat)
    }

    // Homography from the unit plate to homogeneous screen coordinates.
    pub(crate) fn plate(self, seat: Disc) -> Mat3 {
        let m = self.mounted(seat).projection;
        Mat3::from_cols(m.x_axis.xyw(), m.y_axis.xyw(), m.w_axis.xyw())
    }

    pub(crate) fn beam_span(self, a: Disc, b: Disc, rim: rig::Rim) -> Option<[Vec3; 2]> {
        if let rig::Rim::Sockets([ra, rb]) = rim {
            // Keep sockets on the physical plates even when the camera turns.
            let socket = |seat: Disc, other: Disc, radius| {
                let dir = (seat.rotation.inverse() * (other.center - seat.center)).truncate();
                Some(seat.point(dir.try_normalize()? * (seat.radius * radius)))
            };
            let start = socket(a, b, ra)?;
            let end = socket(b, a, rb)?;
            return ((end - start).dot(b.center - a.center) > 0.).then_some([start, end]);
        }
        if rim == rig::Rim::Trim(false) {
            return Some([a.center, b.center]);
        }
        let (start, end) = (self.trim(a, b.center), self.trim(b, a.center));
        (start + end < 1.).then(|| [a.center.lerp(b.center, start), b.center.lerp(a.center, end)])
    }

    // Pulling the far end back into the near plate gives (t*x,t*y,1-t+t*w)
    // along the chord. Solve for the unit rim.
    fn trim(self, seat: Disc, other: Vec3) -> f32 {
        let plate = self.plate(seat);
        if plate.determinant() == 0. {
            return 0.; // Edge-on plate has no projected interior.
        }
        let p = plate.inverse() * self.clip(other).xyw();
        1. / (1. + (p.truncate().length() - p.z).max(0.))
    }

    // The plate homography maps the unit disc to (x,y,w). Pull a screen
    // ray back to that plane before comparing depths, including on folds.
    fn plate_depth(self, seat: Disc, ray: Vec3, bore: f32) -> Option<f32> {
        let plate = self.plate(seat);
        if plate.determinant() == 0. {
            return None;
        }
        let p = plate.inverse() * ray;
        if !((bore * p.z).powi(2)..=p.z * p.z).contains(&p.truncate().length_squared()) {
            return None;
        }
        let clip = self.mounted(seat).clip((p.truncate() / p.z).extend(0.));
        Some(clip.z / clip.w)
    }

    pub(crate) fn covers(self, seat: Disc, bore: f32, point: Vec3) -> bool {
        let clip = self.clip(point);
        self.plate_depth(seat, clip.xyw(), bore)
            .is_some_and(|z| z < clip.z / clip.w)
    }

    pub(crate) fn check_layer(self, front: Disc, back: Disc) -> Result<bool, &'static str> {
        if intersect(front, back, [0.; 2], true) {
            return Err("intersecting plates");
        }
        // In a convex overlap the order cannot change without an intersection.
        // Probe the common part of the projected center chord in clip space.
        let lo = 1. - self.trim(back, front.center);
        let hi = self.trim(front, back.center);
        if lo >= hi {
            return Ok(false);
        }
        let ray = self
            .clip(front.center.lerp(back.center, (lo + hi) * 0.5))
            .xyw();
        let a = self.plate_depth(front, ray, 0.).ok_or("unscreened layer")?;
        let b = self.plate_depth(back, ray, 0.).ok_or("unscreened layer")?;
        if a >= b {
            return Err("reversed plate order");
        }
        Ok(true)
    }

    /// Radius of an equal-area circle, from the projected unit axes at the seat.
    pub(crate) fn pixel_radius(self, size: Vec2) -> f32 {
        let c = self.projection.w_axis;
        if c.w <= 0. {
            return 0.;
        }
        let axis = |v: Vec4| (v.xy() - c.xy() * (v.w / c.w)) * size / (2. * c.w);
        axis(self.projection.x_axis)
            .perp_dot(axis(self.projection.y_axis))
            .abs()
            .sqrt()
    }

    pub fn clip(self, point: Vec3) -> Vec4 {
        self.projection * point.extend(1.)
    }

    /// In clip space a ray has fixed x/w and y/w. Orient every plane so
    /// approaching the camera (decreasing z/w) increases its signed distance.
    pub(crate) fn plane_projector(self) -> impl Fn(&Disc) -> Vec4 {
        let transform = self.projection.inverse().transpose();
        move |d| {
            let normal = d.rotation * Vec3::Z;
            let plane = transform * normal.extend(-normal.dot(d.center));
            if plane.z > 0. { -plane } else { plane }
        }
    }

    pub(crate) fn planes(self, pose: &Pose) -> impl Iterator<Item = Vec4> + '_ {
        pose.rings
            .iter()
            .chain(&pose.satellites)
            .chain(&pose.bowl)
            .map(self.plane_projector())
    }
}

pub(crate) fn spiral(hub: Vec2, start: f32, sweep: f32, reach: [f32; 2]) -> impl Fn(f32) -> Vec2 {
    move |t| {
        let radial = Vec2::from_angle((start + sweep * t).to_radians());
        hub + radial * (reach[0] + (reach[1] - reach[0]) * t)
    }
}
