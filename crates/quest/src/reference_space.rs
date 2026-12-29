//! The play origin in its OpenXR reference space. No runtime calls here.
use crate::app::{yaw_of, PlaySpace};
use crate::lifecycle::RecentreGate;
use crate::math;
use openxr::{sys::Result as Code, ReferenceSpaceType as Space};

#[derive(Clone, Copy)]
pub(crate) struct Root {
    pub kind: Space,
    pub play: PlaySpace,
    // LOCAL only. None until we have a tracked sample in this reference space.
    fitted_seated: Option<bool>,
}

// LOCAL supplies displacement, not distance to the floor. Use the eye
// heights assumed by the standing and seated HUD layouts (GAME_DESIGN §2).
fn eye_height(seated: bool) -> f32 {
    if seated { 1.2 } else { 1.6 }
}

impl Root {
    /// Keep the first space that actually opens, including when an
    /// advertised floor extension cannot supply a space on this system.
    pub fn open<T>(local_floor: bool, seated: bool, mut create: impl FnMut(Space, &PlaySpace) -> Result<T, Code>) -> Result<(Self, T), Code> {
        let mut play = PlaySpace::default();
        for kind in [Space::STAGE, Space::LOCAL_FLOOR] {
            if kind == Space::LOCAL_FLOOR && !local_floor {
                continue;
            }
            match create(kind, &play) {
                Ok(space) => return Ok((Self { kind, play, fitted_seated: None }, space)),
                Err(e @ (Code::ERROR_SESSION_LOST | Code::ERROR_INSTANCE_LOST)) => return Err(e),
                Err(e) => log::warn!("reference space {kind:?} unavailable: {e}"),
            }
        }
        // Even an unfocused first frame must put the floor below the eyes.
        play.pos[1] = -eye_height(seated);
        let space = create(Space::LOCAL, &play)?;
        Ok((Self { kind: Space::LOCAL, play, fitted_seated: None }, space))
    }

    /// The runtime moved our root, even if the game cannot recentre.
    /// Express the same physical play space in the new coordinates.
    pub fn rebased(&self, change: openxr::Posef) -> Option<Self> {
        let p = change.position;
        let q = change.orientation;
        let rotation = [q.x, q.y, q.z, q.w];
        if !rotation.iter().all(|c| c.is_finite()) || rotation == [0.0; 4] {
            return None;
        }
        let [x, y, z] = self.play.pos;
        let mut pos = math::quat_rotate(math::quat_conj(rotation), [x - p.x, y - p.y, z - p.z]);
        if !pos.iter().all(|c| c.is_finite()) {
            return None;
        }
        // Floor spaces supply their own ground level. Only LOCAL carries
        // our estimate across a change, even if the wearer is ducking.
        if self.kind != Space::LOCAL {
            pos[1] = 0.0;
        }
        let play = PlaySpace { pos, yaw: self.play.yaw - yaw_of(rotation) };
        Some(Self { play, ..*self })
    }

    pub fn lost_origin(&mut self) {
        self.fitted_seated = None;
    }

    /// Draw valid startup views, but don't start a song on a guessed
    /// LOCAL pose. Runtimes without TRACKED still get the yaw fallback.
    pub fn waiting_for_floor(&self, gate: &RecentreGate) -> bool {
        self.kind == Space::LOCAL && self.fitted_seated.is_none() && gate.wanted() && gate.due(true).is_none()
    }

    /// Only install the result after xrCreateReferenceSpace succeeds.
    /// Ordinary yaw recentres and ducks must leave a fitted floor alone.
    pub fn next(&self, gate: &RecentreGate, can: bool, seated: bool) -> Option<Self> {
        let facing = gate.due(can);
        let mut next = *self;
        if let Some((head, yaw)) = facing {
            next.play = self.play.recentred(head, yaw);
        }
        if self.kind == Space::LOCAL && self.fitted_seated != Some(seated) {
            if let Some(y) = gate.tracked_height(can) {
                // y is relative to the old play origin, not raw LOCAL.
                next.play.pos[1] = self.play.pos[1] + y - eye_height(seated);
                next.fitted_seated = Some(seated);
                return Some(next);
            }
        }
        facing.map(|_| next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(seated: bool) -> Root {
        Root::open(false, seated, |kind, _| {
            (kind == Space::LOCAL).then_some(()).ok_or(Code::ERROR_REFERENCE_SPACE_UNSUPPORTED)
        }).unwrap().0
    }

    #[test]
    fn first_usable_root_wins() {
        for (ext, attempts) in [
            (true, vec![Space::STAGE]),
            (true, vec![Space::STAGE, Space::LOCAL_FLOOR]),
            (true, vec![Space::STAGE, Space::LOCAL_FLOOR, Space::LOCAL]),
            (false, vec![Space::STAGE, Space::LOCAL]),
        ] {
            let mut calls = Vec::new();
            let (root, pose) = Root::open(ext, true, |kind, play| {
                calls.push(kind);
                (calls == attempts).then_some(*play).ok_or(Code::ERROR_REFERENCE_SPACE_UNSUPPORTED)
            }).unwrap();
            assert_eq!(calls, attempts);
            assert_eq!(root.play, pose);
            if root.kind == Space::LOCAL {
                assert_eq!(pose.pos[1], -1.2);
            } else {
                let mut g = RecentreGate::default();
                g.views(Some(([0.1, 1.35, 0.0], 0.3)), true, 1);
                assert_eq!(root.next(&g, true, false).unwrap().play.pos[1], 0.0);
            }
        }
        assert!(Root::open(true, false, |_, _| Err::<(), _>(Code::ERROR_REFERENCE_SPACE_UNSUPPORTED)).is_err());
        assert!(Root::open(true, false, |kind, _| {
            assert_eq!(kind, Space::STAGE);
            Err::<(), _>(Code::ERROR_SESSION_LOST)
        }).is_err());
    }

    fn close(y: f32, expected: f32) {
        assert!((y - expected).abs() < 1e-5, "{y} vs {expected}");
    }

    #[test]
    fn local_height_is_relative_to_the_previous_origin_and_stays_put_through_ducks() {
        let mut g = RecentreGate::default();
        // Raw LOCAL eye y = +0.25. The provisional origin is at -1.6.
        g.views(Some(([0.2, 1.85, -0.4], 0.4)), true, 1);
        let standing = local(false).next(&g, true, false).unwrap();
        close(standing.play.pos[1], -1.35);
        close(standing.play.to_root([0.0, 1.6, 0.0])[1], 0.25);
        g.done();
        g.views(Some(([0.0, 1.1, 0.0], 0.2)), true, 2);
        assert!(standing.next(&g, true, false).is_none());
        g.request();
        let turned = standing.next(&g, true, false).unwrap();
        close(turned.play.pos[1], -1.35);
        close(turned.play.yaw, 0.6);
        let sitting = standing.next(&g, true, true).unwrap();
        close(sitting.play.pos[1], -1.45);
        g.done();
        // Switching back off must not turn the arena.
        g.views(Some(([0.3, 1.7, 0.0], 0.7)), true, 3);
        let back = sitting.next(&g, true, false).unwrap();
        close(back.play.pos[1], -1.35);
        close(back.play.yaw, sitting.play.yaw);
    }

    #[test]
    fn runtime_move_keeps_the_same_physical_floor_and_targets_during_a_duck() {
        let mut g = RecentreGate::default();
        g.views(Some(([0.3, 1.85, 0.4], 0.4)), true, 1);
        let old = local(false).next(&g, true, false).unwrap();
        g.done();
        let change = PlaySpace { pos: [0.5, -0.3, 0.2], yaw: 1.1 };
        let [x, y, z, w] = change.orientation();
        let mut pose = openxr::Posef {
            position: openxr::Vector3f { x: 0.5, y: -0.3, z: 0.2 },
            orientation: openxr::Quaternionf { x, y, z, w },
        };
        let new = old.rebased(pose).unwrap();
        for p in [[0.0; 3], [1.0, 1.2, -7.0]] {
            let world = change.to_root(new.play.to_root(p));
            for (a, b) in world.into_iter().zip(old.play.to_root(p)) {
                close(a, b);
            }
        }
        g.space_change_pending(2);
        g.views(Some(([0.1, 1.05, -0.1], 0.5)), true, 2);
        assert!(new.next(&g, false, false).is_none());
        close(new.next(&g, true, false).unwrap().play.pos[1], -1.05);
        for kind in [Space::STAGE, Space::LOCAL_FLOOR] {
            let floor = Root { kind, play: PlaySpace::default(), fitted_seated: None };
            close(floor.rebased(pose).unwrap().play.pos[1], 0.0);
        }
        pose.position.y = f32::NAN;
        assert!(new.rebased(pose).is_none());
    }

    #[test]
    fn new_local_origin_waits_for_a_fresh_tracked_pose_outside_play() {
        let mut g = RecentreGate::default();
        g.views(Some(([0.0, 1.4, 0.0], 0.0)), true, 10);
        let mut root = local(true).next(&g, true, true).unwrap();
        close(root.play.pos[1], -1.0);
        g.done();
        root.lost_origin();
        g.space_change_pending(30);
        g.views(Some(([0.0, 1.4, 0.0], 0.0)), true, 29);
        assert!(root.next(&g, true, true).is_none());
        g.views(Some(([0.0, 1.0, 0.0], 0.0)), true, 30);
        assert!(root.next(&g, false, true).is_none());
        g.interrupted();
        assert!(root.next(&g, true, true).is_none());
        g.views(Some(([0.0, f32::NAN, 0.0], 0.0)), true, 31);
        assert!(root.next(&g, true, true).is_none());
        g.views(Some(([0.0, 1.0, 0.0], 0.0)), true, 32);
        close(root.next(&g, true, true).unwrap().play.pos[1], -1.2);
        g.failed();
        assert!(root.next(&g, true, true).is_none());
        g.request();
        close(root.next(&g, true, true).unwrap().play.pos[1], -1.2);
    }

    #[test]
    fn yaw_fallback_does_not_fit_a_floor_from_an_untracked_head() {
        let mut g = RecentreGate::default();
        let t = crate::lifecycle::UNTRACKED_FALLBACK_NS;
        g.views(Some(([0.0, 0.3, 0.0], 0.1)), false, 0);
        assert!(local(false).waiting_for_floor(&g));
        assert!(local(false).next(&g, true, false).is_none());
        g.views(Some(([0.0, 0.3, 0.0], 0.1)), false, t);
        let root = local(false).next(&g, true, false).unwrap();
        close(root.play.pos[1], -1.6);
        g.done();
        assert!(!root.waiting_for_floor(&g));
        g.views(Some(([0.0, 1.8, 0.0], 0.0)), true, t + 1);
        assert!(root.next(&g, false, false).is_none(), "tracking returned during a song");
        close(root.next(&g, true, false).unwrap().play.pos[1], -1.4);
    }
}
