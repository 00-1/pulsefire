//! Poses, as far as locating spaces needs.

use openxr_sys::{Posef, Quaternionf, Vector3f};

fn mul(a: Quaternionf, b: Quaternionf) -> Quaternionf {
    Quaternionf {
        x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    }
}

fn conj(q: Quaternionf) -> Quaternionf {
    Quaternionf { x: -q.x, y: -q.y, z: -q.z, w: q.w }
}

fn rotate(q: Quaternionf, v: Vector3f) -> Vector3f {
    let r = mul(mul(q, Quaternionf { x: v.x, y: v.y, z: v.z, w: 0.0 }), conj(q));
    Vector3f { x: r.x, y: r.y, z: r.z }
}

/// `b`, given in `a`, in `a`'s parent.
pub fn compose(a: Posef, b: Posef) -> Posef {
    let p = rotate(a.orientation, b.position);
    Posef {
        orientation: mul(a.orientation, b.orientation),
        position: Vector3f { x: a.position.x + p.x, y: a.position.y + p.y, z: a.position.z + p.z },
    }
}

pub fn inverse(a: Posef) -> Posef {
    let o = conj(a.orientation);
    let p = rotate(o, a.position);
    Posef { orientation: o, position: Vector3f { x: -p.x, y: -p.y, z: -p.z } }
}

/// At `pos`, turned `yaw` degrees left, then tipped `pitch` degrees up.
pub fn pose(pos: [f32; 3], yaw: f32, pitch: f32) -> Posef {
    let (ys, yc) = (yaw.to_radians() / 2.0).sin_cos();
    let (ps, pc) = (pitch.to_radians() / 2.0).sin_cos();
    Posef {
        orientation: mul(Quaternionf { x: 0.0, y: ys, z: 0.0, w: yc }, Quaternionf { x: ps, y: 0.0, z: 0.0, w: pc }),
        position: Vector3f { x: pos[0], y: pos[1], z: pos[2] },
    }
}
