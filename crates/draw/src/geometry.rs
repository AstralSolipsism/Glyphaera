use bevy::math::{Quat, Vec2, Vec3, Vec3Swizzles, Vec4};
use rig::{Disc, Pose};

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
    turn: Quat,
    aspect: f32,
}

impl Camera {
    pub fn new(pose: &Pose, [width, height]: [u32; 2]) -> Self {
        Self {
            turn: Quat::from_rotation_y(pose.yaw) * Quat::from_rotation_x(pose.tilt),
            aspect: width as f32 / height as f32,
        }
    }

    pub fn clip(self, point: Vec3) -> Vec4 {
        let p = self.turn * point;
        let w = 1. - p.z / 5.;
        // Leave room for the upper finial as the rear dial tilts toward the lens.
        Vec4::new(p.x * 0.81 / self.aspect, p.y * 0.81 - 0.08 * w, 0.5 * w, w)
    }
}
