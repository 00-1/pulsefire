//! Stereo placement at cue onset, in the same play space as the targets.
//! The callback only sees the usual equal-power pan control.

use super::{math, v, Quat, Vec3};

pub(crate) struct Listener {
    head: Vec3,
    right: Vec3,
}

impl Listener {
    pub(crate) fn new(head: [f32; 3], rot: Quat) -> Self {
        let len = rot.iter().map(|x| x * x).sum::<f32>().sqrt();
        let axis = [1.0, 0.0, 0.0];
        let right = if len.is_finite() && len > 1e-3 {
            math::quat_rotate(rot.map(|x| x / len), axis)
        } else {
            axis
        };
        Self { head: v(head), right: v(right) }
    }

    pub(crate) fn pan(&self, target: Vec3) -> f32 {
        let side = (target - self.head).norm().dot(self.right);
        if !side.is_finite() {
            return 0.0;
        }
        // Match the old x / 4 slope near centre on the 7 m strike shell.
        // Ease out to the ear so wide targets stay distinct past 35 degrees.
        let s = side.clamp(-1.0, 1.0);
        1.75 * s / (1.0 + 0.75 * s * s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{quat_look, QUAT_ID};

    #[test]
    fn turn_through_a_target_and_lean_past_it() {
        let head = [2.0, 1.6, 1.0];
        let target = v([5.0, 1.6, -3.0]);
        let facing = Listener::new(head, quat_look([3.0, 0.0, -4.0]));
        assert!(facing.pan(target).abs() < 1e-6);
        let forward = Listener::new(head, QUAT_ID);
        assert!(forward.pan(target) > 0.8);
        assert!(Listener::new(head, quat_look([1.0, 0.0, 0.0])).pan(target) < -0.8);
        assert!(Listener::new([5.3, 1.6, 1.0], QUAT_ID).pan(target) < 0.0);
    }

    /// The mixer undoes the pan and follows `yaw_of` from there. It must end
    /// up where a pan worked out after the turn would.
    #[test]
    fn the_mixer_keeps_a_sound_where_the_game_put_it() {
        use pulsefire_audio::space::angle_of_pan;
        for at in [-50.0f32, -20.0, 0.0, 35.0] {
            let a = at.to_radians();
            let target = v([7.0 * a.sin(), 0.0, -7.0 * a.cos()]);
            for turn in [-30.0f32, 10.0, 30.0] {
                let rot = math::quat_axis_angle([0.0, 1.0, 0.0], turn.to_radians());
                let facing = -crate::app::yaw_of(rot);
                let before = angle_of_pan(Listener::new([0.0; 3], QUAT_ID).pan(target));
                let after = angle_of_pan(Listener::new([0.0; 3], rot).pan(target));
                assert!((before - facing - after).abs() < 0.01, "{at} {turn}: {before} {facing} {after}");
            }
        }
    }

    #[test]
    fn symmetric_at_any_depth_and_finite_without_tracking() {
        let ears = Listener::new([0.0; 3], [0.0; 4]);
        let mut last = 0.0;
        for i in 1..=20 {
            let x = i as f32;
            let p = ears.pan(v([x, 0.0, -7.0]));
            assert!(p > last && p <= 1.0);
            assert_eq!(p, -ears.pan(v([-2.0 * x, 0.0, -14.0])));
            last = p;
        }
        assert_eq!(ears.pan(Vec3::ZERO), 0.0);
        assert_eq!(Listener::new([f32::NAN; 3], QUAT_ID).pan(Vec3::ZERO), 0.0);
    }
}
