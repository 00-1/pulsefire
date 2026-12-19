//! A splitter's two mites ride on it until its beat (GAME_DESIGN §2), and
//! the splitter draws them on its shoulders. Once it is decided early (a hit
//! inside the early window, or a pause rewind back before the beat) the
//! first mite is drawn on the splitter's own line for both of them, so they
//! never vanish and then pop out of thin air on the beat.

use super::*;

impl Play {
    /// Target `i` is drawn by an earlier part of its note: an armoured
    /// one's next hit, or a mite still riding on its splitter or with the
    /// other mite.
    pub(super) fn drawn_by_another(&self, i: usize, frame: i64) -> bool {
        let tg = self.judge.targets()[i];
        match tg.form {
            Form::Armour { .. } => self.before(i).is_some(),
            Form::Shard { .. } => frame < tg.arrive && self.before(i).is_some(),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::bodies;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    /// A splitter on beat 2 at 120 BPM (frame 48 000), mites an eighth apart.
    fn splitter() -> Play {
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nsplit 960 1 any d2 step=240 dir=+1,+0\n";
        Play::new(&Chart::parse(src).unwrap(), RATE, HEAD)
    }

    /// Bodies drawn within half a shell of where target `i` is at `frame`.
    fn near(p: &Play, i: usize, frame: i64) -> usize {
        let at = a(p.judge.position(&p.judge.targets()[i], frame));
        let r = p.judge.radius * 0.5;
        let mut sc = Scene::default();
        p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut sc);
        bodies(&sc).filter(|b| (0..3).map(|k| (b.pos[k] - at[k]).powi(2)).sum::<f32>().sqrt() < r).count()
    }

    fn hit_head(p: &mut Play, frame: i64) {
        let at = a(p.judge.position(&p.judge.targets()[0], frame));
        let aim = [at[0] - HEAD[0], at[1] - HEAD[1], at[2] - HEAD[2]];
        let mut cues = Vec::new();
        p.shoot(frame, Hand::Left, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, 10.0, &mut cues);
        p.update(frame, 10.0, &mut cues);
        assert_ne!(p.judge.state(0), TargetState::Pending, "head decided");
        assert!(matches!(p.outcomes()[0].judgement, Judgement::Perfect | Judgement::Great), "{:?}", p.outcomes()[0].judgement);
    }

    #[test]
    fn mites_ride_on_the_whole_splitter() {
        let p = splitter();
        let head = p.judge.targets()[0].frame;
        assert_eq!(p.judge.targets()[1].form, Form::Shard { first: true });
        for f in [head - 30_000, head - 1_000] {
            assert!(p.drawn_by_another(1, f) && p.drawn_by_another(2, f), "the splitter draws both");
        }
        assert!(!p.drawn_by_another(1, head + 1) && !p.drawn_by_another(2, head + 1), "parted on the beat");
    }

    #[test]
    fn an_early_hit_leaves_the_mites_in_sight_until_they_part() {
        let mut p = splitter();
        let head = p.judge.targets()[0].frame;
        // 25 ms early: inside the window, before the mites part.
        let shot = head - 1_200;
        hit_head(&mut p, shot);
        for f in [shot + 1, head - 400, head - 1] {
            assert!(!p.drawn_by_another(1, f) && p.drawn_by_another(2, f), "frame {f}");
            assert_eq!(near(&p, 1, f), 1, "one mite drawn for both at frame {f}");
        }
        // After the beat they cross to their own sides.
        let apart = head + 4_800;
        assert_eq!((near(&p, 1, apart), near(&p, 2, apart)), (1, 1));
    }

    #[test]
    fn after_a_rewind_the_mites_fly_in_on_the_splitters_line() {
        for calm in [false, true] {
            let mut p = splitter();
            p.view.reduce_motion = calm;
            let head = p.judge.targets()[0].frame;
            hit_head(&mut p, head);
            // A resume replays the beats before the pause as a count-in.
            let f = head - RATE as i64 / 2;
            let (lead, mite) = (p.judge.position(&p.judge.targets()[0], f), p.judge.position(&p.judge.targets()[1], f));
            assert!((lead - mite).len() < 1e-4, "the mite is on the splitter's path");
            assert!((mite - p.judge.arena.head).len() > p.judge.arena.strike + 1.0, "still on its way in");
            assert_eq!(near(&p, 1, f), 1, "reduce motion {calm}");
        }
    }

    #[test]
    fn armour_is_one_body_until_its_last_hit() {
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\narmour 960 1 any d2 n=2 step=240\n";
        let p = Play::new(&Chart::parse(src).unwrap(), RATE, HEAD);
        let head = p.judge.targets()[0].frame;
        assert!(!p.drawn_by_another(0, head));
        assert!(p.drawn_by_another(1, head) && p.drawn_by_another(2, head + 48_000), "after the beat too");
    }
}
