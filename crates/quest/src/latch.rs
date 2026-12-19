//! Late latching. The poses a frame is built from are read as it starts.
//! Usually its picture is recorded a fraction of a millisecond later (0.1 ms
//! in CI's 90 Hz session). But when the frame had to wait for the image or the
//! GPU, they are old by then, and the runtime can predict the same display
//! time from newer tracking. Past [`STALE`], `xr_app` asks once more just
//! before it records: the eyes take the new answer, and each blaster already
//! in the scene is moved to it here. Drawing only. Shots keep the pose of
//! their trigger edge and the judge never sees this one.

use crate::game::{HandPose, Scene};
use crate::math::{quat_conj, quat_mul, quat_rotate};
use crate::mesh::MESH_COUNT;

/// Poses older than this are read again. Below it three more calls into the
/// runtime cost about what they gain.
pub const STALE: std::time::Duration = std::time::Duration::from_millis(1);

/// Times a frame draws something in one hand: the gun, then its charge.
pub const PARTS: usize = 2;

/// What was drawn rigidly with a hand this frame, and the pose it was drawn at.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    pose: HandPose,
    from: [usize; MESH_COUNT],
    to: [usize; MESH_COUNT],
}

impl Scene {
    /// Draws with `draw`, noting that all of it moves with `hand` at `pose`.
    pub fn in_hand(&mut self, hand: usize, pose: &HandPose, draw: impl FnOnce(&mut Scene)) {
        let lens = |s: &Scene| s.lists.each_ref().map(Vec::len);
        let from = lens(self);
        draw(self);
        let held = Held { pose: *pose, from, to: lens(self) };
        match self.held[hand].iter_mut().find(|h| h.is_none()) {
            Some(free) => *free = Some(held),
            None => debug_assert!(false, "more than {PARTS} parts in hand {hand}"),
        }
    }

    /// Moves what `hand` holds from `old`, the pose this frame was built
    /// from, to `new`. A scene built from any other pose (a replay's hands, a
    /// frame that was not redrawn) stays as it is, and nothing moves twice.
    pub fn latch(&mut self, hand: usize, old: &HandPose, new: &HandPose) {
        let turn = quat_mul(new.rot, quat_conj(old.rot));
        for held in std::mem::take(&mut self.held[hand]).into_iter().flatten() {
            if !new.valid || (held.pose.pos, held.pose.rot) != (old.pos, old.rot) {
                continue;
            }
            for (list, (from, to)) in self.lists.iter_mut().zip(held.from.into_iter().zip(held.to)) {
                for i in &mut list[from..to] {
                    let o = quat_rotate(turn, [i.pos[0] - old.pos[0], i.pos[1] - old.pos[1], i.pos[2] - old.pos[2]]);
                    for k in 0..3 {
                        i.pos[k] = new.pos[k] + o[k];
                    }
                    i.rot = quat_mul(turn, i.rot);
                }
            }
        }
    }
}

/// Degrees between where two poses aim.
pub fn aim_change(a: &HandPose, b: &HandPose) -> f32 {
    let (p, q) = (a.forward(), b.forward());
    let [x, y, z] = crate::math::cross(p, q);
    let dot = p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    (x * x + y * y + z * z).sqrt().atan2(dot).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{menu_scene, View};
    use crate::math::{quat_axis_angle, QUAT_ID};

    fn pose(x: f32, deg: f32) -> HandPose {
        HandPose { pos: [x, 1.1, -0.3], rot: quat_axis_angle([0.2, 1.0, 0.1], deg.to_radians()), valid: true }
    }

    /// Both guns, freshly fired, with their sights. No head to face: the
    /// muzzle flash turns to it, which a move of the hand alone does not.
    fn drawn(hands: &[HandPose; 2]) -> Scene {
        let mut s = Scene::default();
        menu_scene(&mut s, [0.0; 3], 5.0, None, hands, &View::default(), true, [Some(4.99); 2]);
        s
    }

    #[test]
    fn a_latched_blaster_is_the_one_drawn_at_the_new_pose() {
        let old = [pose(-0.2, 4.0), pose(0.2, -7.0)];
        let new = [pose(-0.19, 6.5), pose(0.23, -5.0)];
        let (mut got, want) = (drawn(&old), drawn(&new));
        let before = drawn(&old);
        for h in 0..2 {
            got.latch(h, &old[h], &new[h]);
        }
        let mut moved = 0;
        for (m, ((g, w), b)) in got.lists.iter().zip(&want.lists).zip(&before.lists).enumerate() {
            assert_eq!(g.len(), w.len());
            for ((g, w), b) in g.iter().zip(w).zip(b) {
                for k in 0..3 {
                    assert!((g.pos[k] - w.pos[k]).abs() < 1e-5, "mesh {m}: {g:?} {w:?}");
                }
                assert_eq!((g.scale, g.color), (w.scale, w.color));
                if m != crate::mesh::MeshId::Glow as usize {
                    let same = g.rot.iter().zip(w.rot).map(|(a, b)| a * b).sum::<f32>().abs();
                    let own = w.rot.iter().map(|a| a * a).sum::<f32>();
                    assert!((same - own).abs() < 1e-4, "mesh {m}: {g:?} {w:?}");
                }
                moved += usize::from(g != b);
            }
        }
        assert!(moved > 2 * 40, "only {moved} pieces moved");
    }

    #[test]
    fn only_the_frame_drawn_at_this_pose_moves_and_only_once() {
        let (old, new) = ([pose(-0.2, 4.0), pose(0.2, -7.0)], pose(0.4, 20.0));
        let same = |a: &Scene, b: &Scene| a.lists == b.lists;
        let mut s = drawn(&old);
        // Built from another pose, or the runtime has lost the hand.
        s.latch(0, &pose(0.0, 0.0), &new);
        s.latch(1, &old[1], &HandPose { valid: false, ..new });
        assert!(same(&s, &drawn(&old)));
        let mut s = drawn(&old);
        s.latch(0, &old[0], &new);
        let once: Vec<_> = s.lists.to_vec();
        s.latch(0, &old[0], &new);
        assert!(s.lists[..] == once[..]);
        // A cleared scene holds nothing.
        let mut s = drawn(&old);
        s.clear();
        s.latch(0, &old[0], &new);
        assert!(s.is_empty());
    }

    #[test]
    fn aim_change_is_in_degrees() {
        let at = |deg: f32| HandPose { rot: quat_axis_angle([0.0, 1.0, 0.0], deg.to_radians()), ..pose(0.0, 0.0) };
        assert!((aim_change(&at(1.0), &at(1.25)) - 0.25).abs() < 1e-3);
        assert_eq!(aim_change(&HandPose { rot: QUAT_ID, ..at(0.0) }, &HandPose { rot: QUAT_ID, ..at(0.0) }), 0.0);
    }
}
