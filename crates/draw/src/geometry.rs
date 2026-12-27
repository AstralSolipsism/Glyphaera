use bevy::math::{Quat, Vec2, Vec3, Vec3Swizzles, Vec4};
use rig::{Disc, Pose};

pub const GAUGE: f32 = 0.023;

pub struct Bridge {
    a: Vec3,
    b: Vec3,
    first: Vec3,
    last: Vec3,
    radial: Vec3,
    start_fold: Vec3,
    end_fold: Vec3,
}

impl Bridge {
    pub fn new(a: Disc, b: Disc) -> Self {
        // Choose a single external tangent branch in the unfolded plane. For
        // nested circles, retain a pair of distinct anchors on the curved route.
        let offset = (b.center - a.center).xy();
        let dir = offset.try_normalize().unwrap_or(Vec2::X);
        let k = ((a.radius - b.radius) / offset.length().max(f32::EPSILON)).clamp(-1., 1.);
        let radial = dir * k + dir.perp() * (1. - k * k).sqrt();
        let along = -radial.perp().extend(0.);
        let radial = radial.extend(0.);
        let start = a.center + a.rotation * radial * a.radius;
        let end = b.center + b.rotation * radial * b.radius;
        let span = start.distance(end);
        Self {
            a: start,
            b: end,
            first: a.rotation * along * span,
            last: b.rotation * along * span,
            radial,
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
        let offset = turn * self.radial * (GAUGE * 0.5);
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
