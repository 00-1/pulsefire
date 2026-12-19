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
    let ((az_sin, az_cos), (el_sin, el_cos)) = (sin_cos(az_deg), sin_cos(el_deg));
    v3(dist * el_cos * az_sin, eye_height + dist * el_sin, -dist * el_cos * az_cos)
}

/// Sine and cosine of an angle in degrees. Where targets and obstacles are
/// follows from these, so a replay needs the same bits on every device. As
/// with [`length`], the platform's maths library does not promise that;
/// sums and products do.
pub fn sin_cos(deg: f32) -> (f32, f32) {
    let deg = f64::from(deg);
    let quarter = (deg / 90.0).round();
    let x = (deg - quarter * 90.0) * (std::f64::consts::PI / 180.0);
    // Taylor series, good to 1e-13 within an eighth of a turn.
    let y = x * x;
    let s = x * (1.0 - y / 6.0 * (1.0 - y / 20.0 * (1.0 - y / 42.0 * (1.0 - y / 72.0 * (1.0 - y / 110.0 * (1.0 - y / 156.0))))));
    let c = 1.0 - y / 2.0 * (1.0 - y / 12.0 * (1.0 - y / 30.0 * (1.0 - y / 56.0 * (1.0 - y / 90.0 * (1.0 - y / 132.0 * (1.0 - y / 182.0))))));
    let (s, c) = match (quarter as i64).rem_euclid(4) {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    };
    (s as f32, c as f32)
}

/// Length of (x, y) for anything that decides a chart. `f32::hypot` comes from
/// the platform's own maths library and may round its last bit differently on
/// a headset than on a desktop; sums, products and square roots may not.
pub fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

#[cfg(test)]
mod tests {
    /// A chart that differed between devices would refuse its own replays,
    /// and a judge that did would score them differently.
    #[test]
    fn chart_and_judge_rules_use_no_platform_maths() {
        for (name, source) in [
            ("song.rs", include_str!("../../audio/src/song.rs")),
            ("figures.rs", include_str!("../../audio/src/song/figures.rs")),
            ("moments.rs", include_str!("../../audio/src/song/moments.rs")),
            ("bursts.rs", include_str!("../../audio/src/song/bursts.rs")),
            ("twins.rs", include_str!("../../audio/src/song/twins.rs")),
            ("hats.rs", include_str!("../../audio/src/song/hats.rs")),
            ("modifier.rs", include_str!("modifier.rs")),
            ("geom.rs", include_str!("geom.rs")),
            ("judge.rs", include_str!("judge.rs")),
            ("obstacle.rs", include_str!("obstacle.rs")),
            ("slug.rs", include_str!("obstacle/slug.rs")),
            ("score.rs", include_str!("score.rs")),
            ("chart.rs", include_str!("chart.rs")),
            ("tempo.rs", include_str!("tempo.rs")),
        ] {
            for (n, line) in source.split("mod tests {").next().unwrap().lines().enumerate() {
                // Decibels are loudness, which is no part of a chart.
                if line.contains("10f32.powf(") && line.contains(" / 20.0)") {
                    continue;
                }
                for call in ["hypot", "sin", "cos", "tan", "sin_cos", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "exp", "exp2", "ln", "log", "log2", "log10", "powf", "powi", "cbrt"] {
                    // `x.sin()` and `f32::sin(x)` alike.
                    assert!(!line.contains(&format!(".{call}(")) && !line.contains(&format!("::{call}(")), "{name}:{}: {call}", n + 1);
                }
                assert!(!line.contains("libm::"), "{name}:{}", n + 1);
            }
        }
    }

    use super::*;

    #[test]
    fn lengths_and_angles_have_the_same_bits_everywhere() {
        assert_eq!(length(3.0, 4.0).to_bits(), 5.0f32.to_bits());
        for (deg, sc) in [(0.0, (0.0, 1.0)), (90.0, (1.0, 0.0)), (-90.0, (-1.0, 0.0)), (180.0, (0.0, -1.0)), (30.0, (0.5, 0.866_025_4)), (-420.0, (-0.866_025_4, 0.5))] {
            assert_eq!(sin_cos(deg), sc, "{deg}");
        }
        for k in -7_200..7_200 {
            let (deg, x) = (k as f32 * 0.1, f64::from(k as f32 * 0.1).to_radians());
            let (s, c) = sin_cos(deg);
            assert!((f64::from(s) - x.sin()).abs() < 4e-8 && (f64::from(c) - x.cos()).abs() < 4e-8, "{deg}");
        }
    }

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
