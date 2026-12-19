//! What a target leaves behind when nobody shot it (GAME_DESIGN §2): the rest
//! of a dropped hold falls apart along its path, and the X of a mine rightly
//! left alone folds up. No ring there: a closing ring means shoot. Feedback only: the judge and the
//! score do not change, and Reduce Motion shows neither.

use super::*;

/// The last joint of a dropped hold is gone this long after the break.
pub(super) const FALL_SECS: f32 = 0.35;
/// One joint falls for this long; those nearest the hand go first.
const JOINT_SECS: f32 = 0.2;
/// Joints left of a whole hold, half as many as it had.
const JOINTS: usize = 6;
/// One per hand.
pub(super) const MAX_DROPPED: usize = 2;
/// The grey of a missed target.
const GREY: [f32; 3] = [0.35, 0.35, 0.4];
pub(super) const FOLD_SECS: f32 = 0.22;

/// A hold that broke at display time `t0` with the path from `from` still to go.
#[derive(Clone, Copy, Debug)]
pub(super) struct Dropped {
    hold: usize,
    from: f32,
    t0: f64,
}

impl Dropped {
    pub(super) fn live(&self, t: f64) -> bool {
        t - self.t0 < f64::from(FALL_SECS)
    }
}

impl Play {
    pub(super) fn drop_rest(&mut self, o: &Outcome, t: f64) {
        if self.view.reduce_motion {
            return;
        }
        let Some(hold) = self.judge.holds().iter().position(|h| Some(h.id) == o.note_id) else { return };
        let h = &self.judge.holds()[hold];
        let from = ((o.frame - h.start) as f32 / (h.end - h.start).max(1) as f32).clamp(0.0, 1.0);
        if self.dropped.len() >= MAX_DROPPED {
            self.dropped.remove(0);
        }
        self.dropped.push(Dropped { hold, from, t0: t });
    }

    pub(super) fn dropped_scene(&self, t: f64, scene: &mut Scene) {
        for d in &self.dropped {
            let h = &self.judge.holds()[d.hold];
            // As many as the length that is left calls for.
            let n = (((1.0 - d.from) * JOINTS as f32).ceil() as usize).min(JOINTS);
            for k in 0..n {
                let x = (k as f32 + 0.5) / n as f32;
                let late = (FALL_SECS - JOINT_SECS) * x;
                let age = (((t - d.t0) as f32 - late) / JOINT_SECS).max(0.0);
                if age >= 1.0 {
                    continue;
                }
                let u = d.from + (1.0 - d.from) * x;
                let p = a(self.judge.hold_point(h, u));
                let w = self.judge.radius * (0.62 - 0.3 * u) * (1.0 - age * age);
                let dim = 0.4 * crate::fall_tone::joint(k, age);
                scene.push(MeshId::Cube, [p[0], p[1] - 0.3 * age * age, p[2]], [w; 3], self.face_head(p), [GREY[0], GREY[1], GREY[2], dim]);
            }
        }
    }
}

/// The thorns of a spared mine, `k` 0 to 1 through the fold: they draw in to
/// the middle and dim a quarter at a time (the shock ring's levels), never
/// brighter than the mine was (bright = shoot).
pub(super) fn fold_scene(scene: &mut Scene, p: [f32; 3], face: Quat, size: f32, c: [f32; 3], k: f32) {
    let reach = size * MINE_THORN * 2.0 * (1.0 - k * k);
    let w = size * MINE_THORN_W * (1.0 - 0.5 * k);
    for turn in [std::f32::consts::FRAC_PI_4, -std::f32::consts::FRAC_PI_4] {
        let q = math::quat_mul(face, math::quat_axis_angle([0.0, 0.0, 1.0], turn));
        scene.push(MeshId::Cube, p, [reach, w, w], q, [c[0], c[1], c[2], 0.35 * crate::shock_tone::level(k)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn chart(note: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\n{note}\n");
        Play::new(&Chart::parse(&src).unwrap(), RATE, [0.0, 1.6, 0.0])
    }

    fn outcome(p: &Play, part: Part, judgement: Judgement, frame: i64) -> Outcome {
        let tg = p.judge.targets()[0];
        Outcome { note_id: Some(tg.id), judgement, error: 0, hand: Some(Hand::Right), frame, target_frame: tg.frame, pos: p.judge.position(&tg, tg.frame), part, bullseye: false }
    }

    /// The grey joints drawn `secs` after the break.
    fn joints(p: &Play, secs: f64) -> Vec<Instance> {
        let mut s = Scene::default();
        p.dropped_scene(secs, &mut s);
        s.lists[MeshId::Cube as usize].clone()
    }

    #[test]
    fn the_rest_of_a_dropped_hold_falls_from_the_hand_outwards() {
        let mut p = chart("hold 960 1 R b2 dur=1920 path=b2>f2");
        let (start, end) = (p.judge.holds()[0].start, p.judge.holds()[0].end);
        let o = outcome(&p, Part::Break, Judgement::Miss, (start + end) / 2);
        p.feedback(&o, 0.0, &mut Vec::new());
        let first = joints(&p, 0.0);
        assert_eq!(first.len(), JOINTS / 2, "half the hold was left");
        let middle = a(p.judge.hold_point(&p.judge.holds()[0], 0.5))[0];
        assert!(first.iter().all(|g| g.pos[0] > middle), "only the part still to come");
        // The near joint is gone before the far one, and then all of them.
        let later = joints(&p, 0.28);
        assert!(!later.is_empty() && later.len() < first.len(), "{}", later.len());
        assert!(later.iter().all(|g| g.pos[0] >= first[first.len() - later.len()].pos[0] - 1e-3));
        assert!(joints(&p, f64::from(FALL_SECS) + 1e-3).is_empty());
        assert!(!p.dropped[0].live(f64::from(FALL_SECS) + 1e-3));

        let mut calm = chart("hold 960 1 R b2 dur=1920 path=b2>f2");
        calm.view.reduce_motion = true;
        calm.feedback(&o, 0.0, &mut Vec::new());
        assert!(calm.dropped.is_empty());
    }

    #[test]
    fn dropped_joints_fall_in_dithered_grey_steps() {
        let mut p = chart("hold 960 1 R b2 dur=1920 path=b2>f2");
        let (start, end) = (p.judge.holds()[0].start, p.judge.holds()[0].end);
        let o = outcome(&p, Part::Break, Judgement::Miss, start + (end - start) / 8);
        p.feedback(&o, 0.0, &mut Vec::new());
        let tones = crate::fall_tone::STEPS as usize;
        let mut shades = std::collections::BTreeSet::new();
        let mut checker = false;
        for ms in 0..=(FALL_SECS * 1000.0) as u32 {
            let drawn = joints(&p, f64::from(ms) / 1000.0);
            for g in &drawn {
                assert_eq!(&g.color[..3], &GREY, "grey only");
                let l = g.color[3] / 0.4;
                assert!(l <= 1.0 + 1e-6, "never brighter than before: {l}");
                let step = l * tones as f32;
                assert!((step - step.round()).abs() < 1e-4 && step >= 0.99, "a flat tone, not a blend: {l}");
                shades.insert(step.round() as u32);
            }
            // Neighbours are at most one tone apart; at some moments they differ.
            for w in drawn.windows(2) {
                let d = ((w[0].color[3] - w[1].color[3]) / 0.4 * tones as f32).round().abs();
                assert!(d <= 1.0, "{ms} ms: {d}");
                checker |= d == 1.0;
            }
        }
        assert_eq!(shades.len(), tones, "every tone is used: {shades:?}");
        assert!(checker, "neighbouring joints dither between two tones");
    }

    #[test]
    fn a_spared_mine_folds_up_silently_and_a_passed_wall_shows_nothing() {
        let mut p = chart("mine 960 1 - d3");
        let mut cues = Vec::new();
        let o = outcome(&p, Part::Note, Judgement::MinePassed, p.judge.targets()[0].frame);
        p.feedback(&o, 0.0, &mut cues);
        assert!(cues.is_empty(), "nothing to hear or feel: it counts for nothing");
        assert_eq!(p.fx.iter().filter(|f| matches!(f.kind, FxKind::Fold { .. })).count(), 1);
        let drawn = |k: f32| {
            let mut s = Scene::default();
            fold_scene(&mut s, [0.0; 3], QUAT_ID, 0.3, MINE_RIM, k);
            assert_eq!(s.len(), 2, "an X and nothing round");
            s.lists[MeshId::Cube as usize][0]
        };
        let mut levels = Vec::new();
        for k in 0..10 {
            let (a, b) = (drawn(k as f32 / 10.0), drawn((k + 1) as f32 / 10.0));
            assert!(b.scale[0] < a.scale[0] && b.color[3] <= a.color[3] && a.color[3] <= 0.35);
        }
        // It dims in flat steps, one a quarter, not smoothly.
        for s in 0..100 {
            let l = drawn(s as f32 / 100.0).color[3];
            if levels.last() != Some(&l) {
                levels.push(l);
            }
        }
        assert_eq!(levels, crate::shock_tone::LEVELS.map(|l| 0.35 * l));
        let mut wall = chart("mine 960 1 - d3");
        wall.feedback(&Outcome { part: Part::Obstacle, note_id: None, ..o }, 0.0, &mut cues);
        assert!(wall.fx.is_empty());
    }
}
