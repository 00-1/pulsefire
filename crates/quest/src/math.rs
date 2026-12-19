//! Small column-major matrix and quaternion helpers for the renderer.
//! Conventions: OpenXR stage space (+Y up, -Z forward, metres); Vulkan clip
//! space (+Y down, depth 0..1) with reverse-Z and an infinite far plane.

pub type Mat4 = [[f32; 4]; 4]; // m[col][row]
pub type Quat = [f32; 4]; // x, y, z, w

pub const IDENTITY: Mat4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
pub const QUAT_ID: Quat = [0.0, 0.0, 0.0, 1.0];
/// Near plane (metres). Reverse-Z puts it at depth 1, infinity at 0.
pub const NEAR: f32 = 0.05;

pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut r = [[0.0; 4]; 4];
    for c in 0..4 {
        for row in 0..4 {
            r[c][row] = (0..4).map(|k| a[k][row] * b[c][k]).sum();
        }
    }
    r
}

pub fn transform(m: &Mat4, p: [f32; 3]) -> [f32; 4] {
    let mut o = [0.0; 4];
    for (row, out) in o.iter_mut().enumerate() {
        *out = m[0][row] * p[0] + m[1][row] * p[1] + m[2][row] * p[2] + m[3][row];
    }
    o
}

/// Asymmetric projection from OpenXR field-of-view angles (radians;
/// left/down negative), Vulkan clip conventions, reverse-Z infinite far.
pub fn projection(left: f32, right: f32, up: f32, down: f32) -> Mat4 {
    let (l, r, u, d) = (left.tan(), right.tan(), up.tan(), down.tan());
    let xs = 2.0 / (r - l);
    let xo = (r + l) / (r - l);
    let ys = 2.0 / (u - d);
    let yo = (u + d) / (u - d);
    [[xs, 0.0, 0.0, 0.0], [0.0, -ys, 0.0, 0.0], [xo, -yo, 0.0, -1.0], [0.0, 0.0, NEAR, 0.0]]
}

pub fn quat_rotate(q: Quat, v: [f32; 3]) -> [f32; 3] {
    let u = [q[0], q[1], q[2]];
    let c1 = cross(u, v);
    let t = [c1[0] + q[3] * v[0], c1[1] + q[3] * v[1], c1[2] + q[3] * v[2]];
    let c2 = cross(u, t);
    [v[0] + 2.0 * c2[0], v[1] + 2.0 * c2[1], v[2] + 2.0 * c2[2]]
}

pub fn quat_conj(q: Quat) -> Quat {
    [-q[0], -q[1], -q[2], q[3]]
}

pub fn quat_mul(a: Quat, b: Quat) -> Quat {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

pub fn quat_axis_angle(axis: [f32; 3], angle: f32) -> Quat {
    let n = normalize(axis);
    let (s, c) = (0.5 * angle).sin_cos();
    [n[0] * s, n[1] * s, n[2] * s, c]
}

/// Rotation taking local -Z onto `dir` (shortest arc).
pub fn quat_look(dir: [f32; 3]) -> Quat {
    let d = normalize(dir);
    let f = [0.0, 0.0, -1.0];
    let dot = f[0] * d[0] + f[1] * d[1] + f[2] * d[2];
    if dot < -0.9999 {
        return [0.0, 1.0, 0.0, 0.0];
    }
    let c = cross(f, d);
    let q = [c[0], c[1], c[2], 1.0 + dot];
    let l = (q.iter().map(|x| x * x).sum::<f32>()).sqrt();
    [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
}

/// World-to-eye matrix for an eye pose (orientation q, position p).
pub fn view(q: Quat, p: [f32; 3]) -> Mat4 {
    let qi = quat_conj(q);
    let x = quat_rotate(qi, [1.0, 0.0, 0.0]);
    let y = quat_rotate(qi, [0.0, 1.0, 0.0]);
    let z = quat_rotate(qi, [0.0, 0.0, 1.0]);
    let t = quat_rotate(qi, [-p[0], -p[1], -p[2]]);
    // Columns are the images of the world basis vectors.
    [[x[0], x[1], x[2], 0.0], [y[0], y[1], y[2], 0.0], [z[0], z[1], z[2], 0.0], [t[0], t[1], t[2], 1.0]]
}

pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 0.0 { [v[0] / l, v[1] / l, v[2] / l] } else { v }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn projection_maps_fov_edges_and_reverse_z() {
        let deg = |d: f32| d.to_radians();
        let p = projection(deg(-45.0), deg(45.0), deg(45.0), deg(-45.0));
        // Point on the right edge, 2 m ahead.
        let c = transform(&p, [2.0, 0.0, -2.0]);
        assert!(close(c[0] / c[3], 1.0));
        // Up in the world is -Y in Vulkan clip space.
        let c = transform(&p, [0.0, 2.0, -2.0]);
        assert!(close(c[1] / c[3], -1.0));
        // Near plane -> depth 1, far -> towards 0.
        let c = transform(&p, [0.0, 0.0, -NEAR]);
        assert!(close(c[2] / c[3], 1.0));
        let c = transform(&p, [0.0, 0.0, -1000.0]);
        assert!(c[2] / c[3] < 1e-4 && c[2] / c[3] > 0.0);
        // Counter-clockwise to the eye is Vulkan's counter-clockwise: positive
        // by its area formula, so what faces the player is not culled.
        let q = [[0.0, 0.0, -2.0], [1.0, 0.0, -2.0], [0.0, 1.0, -2.0]].map(|v| {
            let c = transform(&p, v);
            [c[0] / c[3], c[1] / c[3]]
        });
        let sum: f32 = (0..3).map(|i| q[i][0] * q[(i + 1) % 3][1] - q[(i + 1) % 3][0] * q[i][1]).sum();
        assert!(-0.5 * sum > 0.0);
        // Asymmetric: centre ray of a skewed frustum lands off-centre.
        let p = projection(deg(-50.0), deg(40.0), deg(45.0), deg(-45.0));
        let c = transform(&p, [0.0, 0.0, -1.0]);
        assert!(c[0] / c[3] > 0.0);
    }

    #[test]
    fn view_inverts_pose() {
        let q = quat_axis_angle([0.0, 1.0, 0.0], 0.7);
        let p = [0.3, 1.6, -0.2];
        let v = view(q, p);
        // The eye position maps to the origin; a point 1 m ahead of the eye maps to -Z.
        let o = transform(&v, p);
        assert!(o[..3].iter().all(|x| x.abs() < 1e-5));
        let ahead = quat_rotate(q, [0.0, 0.0, -1.0]);
        let o = transform(&v, [p[0] + ahead[0], p[1] + ahead[1], p[2] + ahead[2]]);
        assert!(close(o[2], -1.0) && o[0].abs() < 1e-5 && o[1].abs() < 1e-5);
    }

    #[test]
    fn quat_helpers() {
        let q = quat_look([1.0, 0.0, 0.0]);
        let r = quat_rotate(q, [0.0, 0.0, -1.0]);
        assert!(close(r[0], 1.0) && close(r[1], 0.0) && close(r[2], 0.0));
        let a = quat_axis_angle([0.0, 0.0, 1.0], 0.5);
        let b = quat_mul(a, a);
        let r = quat_rotate(b, [1.0, 0.0, 0.0]);
        assert!(close(r[0], 1.0f32.cos()) && close(r[1], 1.0f32.sin()));
        let m = mul(&IDENTITY, &view(QUAT_ID, [1.0, 2.0, 3.0]));
        assert_eq!(m[3][0], -1.0);
    }
}
