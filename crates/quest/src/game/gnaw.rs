//! A held hold eats its creature's body (GAME_DESIGN §2, Sustain beam: "a
//! creature with a long jointed body"). Before, the joints the cursor passed
//! simply stopped being drawn, so a held body shortened like a progress bar.
//! Now on each tick the player holds, the joint the cursor just swallowed
//! sheds a few voxel flakes in the holding hand's colour: back over the path
//! already traced and away, never onto the course still to trace
//! (`debris::flake`). The last tick keeps its own break (`unravel_hold`).
//! Feedback only: nothing is judged differently, and Reduce Motion sheds nothing.

use super::*;

/// The path is looked at this much further on to find which way it goes.
const AHEAD_U: f32 = 0.04;

impl Play {
    /// The held tick `o` (not the last) sheds the joint the cursor swallowed.
    pub(super) fn gnaw(&mut self, o: &Outcome, t: f64) {
        if self.view.reduce_motion {
            return;
        }
        let Some(h) = self.judge.holds().iter().find(|h| Some(h.id) == o.note_id) else { return };
        let u = ((o.target_frame - h.start) as f32 / (h.end - h.start).max(1) as f32).clamp(0.0, 1.0);
        let pos = a(self.judge.hold_point(h, u));
        let ahead = a(self.judge.hold_point(h, (u + AHEAD_U).min(1.0)));
        let colour = scale3(o.hand.map_or(ANY_COLOUR, |h| self.view.hands[h as usize]), self.view.brightness);
        let seed = o.note_id.unwrap_or(0).wrapping_mul(31) ^ o.target_frame as u32;
        let joint = debris::Joint { pos, ahead, along: self.away(pos), width: debris::beam_width(self.judge.radius, u), colour, seed };
        debris::flake(&mut self.particles, MAX_PARTICLES, &joint, t);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::HOLD_CHART;
    use super::*;
    use crate::harness::RATE;

    fn tick(p: &mut Play, k: u16) {
        let h = p.judge.holds()[0].clone();
        let frame = h.ticks[usize::from(k) - 1];
        let o = Outcome { note_id: Some(h.id), judgement: Judgement::Perfect, error: 0, hand: Some(Hand::Right), frame, target_frame: frame, pos: p.judge.hold_cursor(&h, frame), part: Part::Tick(k), bullseye: false };
        p.feedback(&o, 1.0, &mut Vec::new());
    }

    #[test]
    fn each_held_tick_sheds_the_swallowed_joint_behind_the_cursor() {
        let mut p = Play::new(&Chart::parse(HOLD_CHART).unwrap(), RATE, [0.0, 1.6, 0.0]);
        let h = p.judge.holds()[0].clone();
        let last = h.ticks.len() as u16;
        assert!(last >= 3, "the chart's hold has ticks to hold");
        for k in 1..last {
            let before = p.particles.len();
            tick(&mut p, k);
            assert_eq!(p.particles.len(), before + debris::FLAKES, "tick {k} sheds its joint");
            // Every flake starts on the cursor at the tick, in the holding hand's colour.
            let cursor = a(p.judge.hold_cursor(&h, h.ticks[usize::from(k) - 1]));
            let mut scene = Scene::default();
            for v in &p.particles[before..] {
                v.draw(1.0, &mut scene);
            }
            let cubes = &scene.lists[MeshId::Cube as usize];
            assert_eq!(cubes.len(), debris::FLAKES);
            let hand = scale3(p.view.hands[1], p.view.brightness);
            for c in cubes {
                assert_eq!([c.pos[0], c.pos[1], c.pos[2]], cursor);
                assert!(c.scale[0] < p.judge.radius * 0.3, "flakes, not a body");
                assert!((0..3).all(|i| c.color[i] <= hand[i] + 1e-6));
            }
            // A moment on, they have gone back over the traced path, not onward.
            let mut scene = Scene::default();
            for v in &p.particles[before..] {
                v.draw(1.12, &mut scene);
            }
            let next = a(p.judge.hold_cursor(&h, h.ticks[usize::from(k)]));
            let on = [0, 1, 2].map(|i| next[i] - cursor[i]);
            for c in &scene.lists[MeshId::Cube as usize] {
                let d: f32 = (0..3).map(|i| (c.pos[i] - cursor[i]) * on[i]).sum();
                assert!(d < 0.0, "tick {k}: a flake goes back, not over the path ahead ({d})");
            }
        }
        // The last tick keeps its own break: the beam unzips, no extra flakes.
        let before = p.particles.len();
        tick(&mut p, last);
        assert_eq!(p.particles.len(), before + debris::BEAM_VOXELS);
        // All of it is gone within a hit's debris life.
        assert!(p.particles.iter().all(|v| !v.live(1.0 + f64::from(debris::MAX_SECS))));
    }

    #[test]
    fn reduce_motion_and_dropped_ticks_shed_nothing() {
        let mut p = Play::new(&Chart::parse(HOLD_CHART).unwrap(), RATE, [0.0, 1.6, 0.0]);
        p.view.reduce_motion = true;
        tick(&mut p, 1);
        assert!(p.particles.is_empty(), "Reduce Motion sheds nothing");
        let mut p = Play::new(&Chart::parse(HOLD_CHART).unwrap(), RATE, [0.0, 1.6, 0.0]);
        let h = p.judge.holds()[0].clone();
        let frame = h.ticks[0];
        let o = Outcome { note_id: Some(h.id), judgement: Judgement::Miss, error: 0, hand: None, frame, target_frame: frame, pos: p.judge.hold_cursor(&h, frame), part: Part::Tick(1), bullseye: false };
        p.feedback(&o, 1.0, &mut Vec::new());
        assert!(p.particles.is_empty(), "a dropped tick sheds nothing");
    }
}
