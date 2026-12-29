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

#[derive(Clone, Copy)]
pub struct Camera {
    projection: Mat4,
}

impl Camera {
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

    // A generated insert is parallel to its spinning parent. Projected area
    // varies as 1/w³, so its smallest apparent size occurs at maximum w.
    pub(crate) fn swept_mount(self, mut seat: Disc) -> Self {
        let gradient = self.projection.row(3).xy();
        if let Some(direction) = gradient.try_normalize() {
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

    /// Intersect the projected chord with both rims. Pulling the far end
    /// back into the near plate gives (t*x,t*y,1-t+t*w) along the chord.
    pub(crate) fn beam_span(self, a: Disc, b: Disc, rim: bool) -> Option<[Vec3; 2]> {
        if !rim {
            return Some([a.center, b.center]);
        }
        let trim = |seat, other| {
            let plate = self.plate(seat);
            if plate.determinant() == 0. {
                return 0.; // Edge-on plate has no projected interior.
            }
            let p = plate.inverse() * self.clip(other).xyw();
            1. / (1. + (p.truncate().length() - p.z).max(0.))
        };
        let (start, end) = (trim(a, b.center), trim(b, a.center));
        (start + end < 1.).then(|| [a.center.lerp(b.center, start), b.center.lerp(a.center, end)])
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
    pub(crate) fn planes(self, pose: &Pose) -> impl Iterator<Item = Vec4> + '_ {
        let transform = self.projection.inverse().transpose();
        pose.rings
            .iter()
            .chain(&pose.satellites)
            .chain(&pose.bowl)
            .map(move |d| {
                let normal = d.rotation * Vec3::Z;
                let plane = transform * normal.extend(-normal.dot(d.center));
                if plane.z > 0. { -plane } else { plane }
            })
    }
}

pub(crate) fn spiral(hub: Vec2, start: f32, sweep: f32, reach: [f32; 2]) -> impl Fn(f32) -> Vec2 {
    move |t| {
        let radial = Vec2::from_angle((start + sweep * t).to_radians());
        hub + radial * (reach[0] + (reach[1] - reach[0]) * t)
    }
}
