//! Floor-preserving transforms between play space and the host root.

use crate::math::{self, Quat};

/// Offset of the host's play space in its root (STAGE) space: a yaw about
/// +Y and a floor position (y stays at the root's floor). The arena is built
/// facing -Z of the play space, so recentring turns it to face the player.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaySpace {
    pub yaw: f32,
    pub pos: [f32; 3],
}

impl PlaySpace {
    /// Re-anchored on a head seen at `head` facing `yaw` in this play space:
    /// in the result, that head stands at x = z = 0 facing -Z.
    pub fn recentred(&self, head: [f32; 3], yaw: f32) -> PlaySpace {
        let (s, c) = self.yaw.sin_cos();
        let pos = [self.pos[0] + head[0] * c + head[2] * s, self.pos[1], self.pos[2] - head[0] * s + head[2] * c];
        let yaw = (self.yaw + yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        PlaySpace { yaw, pos }
    }

    /// Rotation of the play space in the root (x, y, z, w).
    pub fn orientation(&self) -> Quat {
        let (s, c) = (0.5 * self.yaw).sin_cos();
        [0.0, s, 0.0, c]
    }

    /// A play-space point in root coordinates.
    pub fn to_root(&self, p: [f32; 3]) -> [f32; 3] {
        let r = math::quat_rotate(self.orientation(), p);
        [r[0] + self.pos[0], r[1] + self.pos[1], r[2] + self.pos[2]]
    }
}

/// Yaw (radians, about +Y) of a head orientation, matching `PanelPose`.
pub fn yaw_of(q: Quat) -> f32 {
    let f = math::quat_rotate(q, [0.0, 0.0, -1.0]);
    (-f[0]).atan2(-f[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_space_recentre_puts_the_head_at_the_origin_facing_forward() {
        let close = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4);
        let p0 = PlaySpace::default();
        let head = [1.0, 1.6, 2.0];
        let p1 = p0.recentred(head, 0.5);
        assert!((p1.yaw - 0.5).abs() < 1e-6);
        assert!(close(p1.to_root([0.0, 1.6, 0.0]), head), "head now at the play-space origin");
        assert!((yaw_of(p1.orientation()) - 0.5).abs() < 1e-5, "play-space -Z is where the head faced");
        assert_eq!(p1.pos[1], 0.0, "floor height kept");
        // Again from the recentred space: head seen in play-space coordinates.
        let head2 = [0.5, 1.7, -1.0];
        let root2 = p1.to_root(head2);
        let p2 = p1.recentred(head2, -0.2);
        assert!((p2.yaw - 0.3).abs() < 1e-5);
        assert!(close(p2.to_root([0.0, 1.7, 0.0]), root2));
        // Forward in play space 2 = the head's forward in root.
        let fwd_root = math::quat_rotate(p1.orientation(), math::quat_rotate(math::quat_axis_angle([0.0, 1.0, 0.0], -0.2), [0.0, 0.0, -1.0]));
        assert!(close(math::quat_rotate(p2.orientation(), [0.0, 0.0, -1.0]), fwd_root));
        // Yaw wraps into [-pi, pi).
        let p3 = PlaySpace { yaw: 3.0, pos: [0.0; 3] }.recentred([0.0; 3], 1.0);
        assert!((p3.yaw - (4.0 - std::f32::consts::TAU)).abs() < 1e-5);
    }

    #[test]
    fn yaw_matches_panel_convention() {
        let q = math::quat_axis_angle([0.0, 1.0, 0.0], 0.5);
        assert!((yaw_of(q) - 0.5).abs() < 1e-5);
        assert!(yaw_of(math::QUAT_ID).abs() < 1e-6);
    }
}
