//! Minimal vector math for hit tests (no external deps).
//! Coordinate frame: OpenXR stage space, metres. +Y up, -Z forward.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

impl Vec3 {
    pub const ZERO: Vec3 = v3(0.0, 0.0, 0.0);
    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: Vec3) -> Vec3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> Vec3 {
        let l = self.len();
        if l > 0.0 {
            self * (1.0 / l)
        } else {
            self
        }
    }
    pub fn lerp(self, o: Vec3, t: f32) -> Vec3 {
        self + (o - self) * t
    }
}

impl core::ops::Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl core::ops::Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl core::ops::Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f32) -> Vec3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
}
impl core::ops::Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        v3(-self.x, -self.y, -self.z)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    /// Need not be normalised.
    pub dir: Vec3,
}

/// Distance along the (normalised) ray to the closest approach to `center`,
/// if the ray passes within `radius` in front of the origin.
pub fn ray_sphere(ray: Ray, center: Vec3, radius: f32) -> Option<f32> {
    let d = ray.dir.norm();
    let oc = center - ray.origin;
    let t = oc.dot(d);
    if t < 0.0 {
        return None;
    }
    let closest = oc - d * t;
    (closest.dot(closest) <= radius * radius).then_some(t)
}

/// Point from player-centred spherical coordinates. Azimuth 0 is straight
/// ahead (-Z), positive to the right; elevation positive up.
pub fn spherical(az_deg: f32, el_deg: f32, dist: f32, eye_height: f32) -> Vec3 {
    let (az, el) = (az_deg.to_radians(), el_deg.to_radians());
    v3(dist * el.cos() * az.sin(), eye_height + dist * el.sin(), -dist * el.cos() * az.cos())
}

/// Length of (x, y) for anything that decides a chart. `f32::hypot` comes from
/// the platform's own maths library and may round its last bit differently on
/// a headset than on a desktop; sums, products and square roots may not.
pub fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

#[cfg(test)]
mod tests {
    /// A chart that differed between devices would refuse its own replays.
    #[test]
    fn chart_rules_use_no_platform_maths() {
        for (name, source) in [
            ("song.rs", include_str!("../../audio/src/song.rs")),
            ("figures.rs", include_str!("../../audio/src/song/figures.rs")),
            ("moments.rs", include_str!("../../audio/src/song/moments.rs")),
            ("bursts.rs", include_str!("../../audio/src/song/bursts.rs")),
            ("twins.rs", include_str!("../../audio/src/song/twins.rs")),
            ("modifier.rs", include_str!("modifier.rs")),
            ("chart.rs", include_str!("chart.rs")),
            ("tempo.rs", include_str!("tempo.rs")),
        ] {
            for (n, line) in source.split("mod tests {").next().unwrap().lines().enumerate() {
                // Decibels are loudness, which is no part of a chart.
                if line.contains("10f32.powf(") && line.contains(" / 20.0)") {
                    continue;
                }
                for call in [".hypot(", ".sin(", ".cos(", ".tan(", ".sin_cos(", ".atan2(", ".acos(", ".exp(", ".ln(", ".log2(", ".log10(", ".powf(", ".powi(", ".cbrt("] {
                    assert!(!line.contains(call), "{name}:{}: {call}", n + 1);
                }
            }
        }
    }

    use super::*;

    #[test]
    fn ray_hits_and_misses() {
        let r = Ray { origin: Vec3::ZERO, dir: v3(0.0, 0.0, -2.0) };
        assert_eq!(ray_sphere(r, v3(0.0, 0.0, -5.0), 0.3), Some(5.0));
        assert!(ray_sphere(r, v3(0.29, 0.0, -5.0), 0.3).is_some());
        assert!(ray_sphere(r, v3(0.31, 0.0, -5.0), 0.3).is_none());
        assert!(ray_sphere(r, v3(0.0, 0.0, 5.0), 0.3).is_none());
    }

    #[test]
    fn spherical_axes() {
        let p = spherical(0.0, 0.0, 10.0, 1.6);
        assert!((p.z + 10.0).abs() < 1e-4 && (p.y - 1.6).abs() < 1e-4);
        let r = spherical(90.0, 0.0, 10.0, 0.0);
        assert!((r.x - 10.0).abs() < 1e-4);
    }
}
