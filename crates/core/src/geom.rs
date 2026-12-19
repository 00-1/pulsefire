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
/// Targets, holds and slugs are placed and judged from these, so they use
/// [`sin_cos_deg`] and come out the same on every device.
pub fn spherical(az_deg: f32, el_deg: f32, dist: f32, eye_height: f32) -> Vec3 {
    let ((az_s, az_c), (el_s, el_c)) = (sin_cos_deg(az_deg), sin_cos_deg(el_deg));
    v3(dist * el_c * az_s, eye_height + dist * el_s, -dist * el_c * az_c)
}

/// Sine and cosine of an angle in degrees, from sums and products alone.
/// `f32::sin` comes from the platform's maths library and may round its last
/// bit differently on a headset than on a desktop; this may not. Exact at
/// multiples of 90 degrees, within an ulp of `sin` and `cos` elsewhere.
pub fn sin_cos_deg(deg: f32) -> (f32, f32) {
    let d = f64::from(deg);
    // Quarter turns and the rest, within 45 degrees.
    let q = (d / 90.0).round();
    let r = (d - 90.0 * q) * (std::f64::consts::PI / 180.0);
    let r2 = r * r;
    // Taylor series to r^13 and r^14: past f32's precision within 45 degrees.
    let s = r * (1.0 + r2 * (-1.0 / 6.0 + r2 * (1.0 / 120.0 + r2 * (-1.0 / 5040.0 + r2 * (1.0 / 362_880.0 + r2 * (-1.0 / 39_916_800.0 + r2 / 6_227_020_800.0))))));
    let c = 1.0 + r2 * (-0.5 + r2 * (1.0 / 24.0 + r2 * (-1.0 / 720.0 + r2 * (1.0 / 40_320.0 + r2 * (-1.0 / 3_628_800.0 + r2 * (1.0 / 479_001_600.0 - r2 / 87_178_291_200.0))))));
    let (sin, cos) = match (q as i64).rem_euclid(4) {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    };
    (sin as f32, cos as f32)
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
            ("mines.rs", include_str!("../../audio/src/song/mines.rs")),
            ("bursts.rs", include_str!("../../audio/src/song/bursts.rs")),
            ("twins.rs", include_str!("../../audio/src/song/twins.rs")),
            ("runs.rs", include_str!("../../audio/src/song/runs.rs")),
            ("hats.rs", include_str!("../../audio/src/song/hats.rs")),
            ("modifier.rs", include_str!("modifier.rs")),
            ("chart.rs", include_str!("chart.rs")),
            ("tempo.rs", include_str!("tempo.rs")),
            ("geom.rs", include_str!("geom.rs")),
            ("judge.rs", include_str!("judge.rs")),
            ("obstacle.rs", include_str!("obstacle.rs")),
            ("slug.rs", include_str!("obstacle/slug.rs")),
            ("score.rs", include_str!("score.rs")),
        ] {
            for (n, line) in source.split("mod tests {").next().unwrap().lines().enumerate() {
                // Decibels are loudness, which is no part of a chart.
                if line.contains("10f32.powf(") && line.contains(" / 20.0)") {
                    continue;
                }
                assert!(!line.contains("libm::"), "{name}:{}: libm", n + 1);
                // As methods, and as `f32::hypot(x, y)` and the like.
                for call in ["hypot(", "sin(", "cos(", "tan(", "sin_cos(", "asin(", "atan(", "atan2(", "acos(", "exp(", "ln(", "log2(", "log10(", "powf(", "powi(", "cbrt("] {
                    for how in [".", "::"] {
                        assert!(!line.contains(&format!("{how}{call}")), "{name}:{}: {how}{call}", n + 1);
                    }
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
    fn length_is_exact_where_it_can_be() {
        assert_eq!(length(3.0, 4.0).to_bits(), 5.0f32.to_bits());
        assert_eq!(length(-0.6, 0.8).to_bits(), 1.0f32.to_bits());
    }

    #[test]
    fn sin_cos_deg_matches_the_library_and_is_exact_on_the_axes() {
        for k in -8..=8 {
            let (s, c) = sin_cos_deg(45.0 * k as f32);
            if k % 2 == 0 {
                let want = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][(k as i64).rem_euclid(8) as usize / 2];
                assert_eq!((s, c), want, "{} degrees", 45 * k);
            } else {
                assert_eq!(s.abs(), c.abs(), "{} degrees", 45 * k);
            }
        }
        assert_eq!(sin_cos_deg(30.0).0, 0.5);
        assert_eq!(sin_cos_deg(60.0).1, 0.5);
        // A quarter-degree sweep over the angles targets, holds and slugs use, and past them.
        for k in -2880..=2880 {
            let deg = k as f32 / 4.0;
            let (s, c) = sin_cos_deg(deg);
            let (ws, wc) = (f64::from(deg).to_radians().sin(), f64::from(deg).to_radians().cos());
            let ulp = |w: f64| f64::from(f32::EPSILON) * w.abs().max(f64::from(f32::MIN_POSITIVE));
            assert!((f64::from(s) - ws).abs() <= ulp(ws).max(1e-9), "sin {deg}: {s} against {ws}");
            assert!((f64::from(c) - wc).abs() <= ulp(wc).max(1e-9), "cos {deg}: {c} against {wc}");
        }
    }

    #[test]
    fn spherical_axes() {
        let p = spherical(0.0, 0.0, 10.0, 1.6);
        assert!((p.z + 10.0).abs() < 1e-4 && (p.y - 1.6).abs() < 1e-4);
        let r = spherical(90.0, 0.0, 10.0, 0.0);
        assert!((r.x - 10.0).abs() < 1e-4);
    }
}
